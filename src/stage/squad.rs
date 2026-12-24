use super::assembly::{AssembledMode, Assembly};
use super::blackboard::BlackboardValue;
use super::grant::{Grant, Grants};
use super::parameters::{
    Attributes, CharacterRow, HIT_RATE_RULE, HIT_RATES, KeyFrames, MemberTables, add, fp_value,
    keyframes, write,
};
use super::prefab::ATK_SCALE;
use super::read::{Field, Result, json, unsupported};
use super::skill::Beside;
use super::talent::{ActiveTalent, Passive, Talents, Templates};
use super::{GameData, GridPosition, PrefabData, SkillCast, SkillConfig, Stage};
use crate::engine::{Fp, Panel};
use crate::entity::{
    AbilityData, AbilityGroup, AbilityId, Attack, Buff, Casting, Combat, Grouping, Lists, Reach,
    Selector, Skill, lasting,
};
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    pub squad: Vec<Member>,
    pub operations: Vec<Operation>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub card: u32,
    pub character: String,
    pub phase: usize,
    pub level: i32,
    pub favor: i32,
    /// The potential ranks that count, from 0 through maxPotentialLevel.
    pub potential: u32,
    /// Index into the character's skills, or -1 for none.
    pub skill: i32,
    /// mainSkillLvl + specializeLevel, counted from 1; 0 when `skill` is -1.
    pub skill_level: i32,
    pub module: Option<Module>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    /// uniEquipId.
    pub id: String,
    /// Counted from 1.
    pub level: i32,
}

impl Member {
    /// Whether `skill_level` is 0 without a skill and positive with one.
    pub(crate) fn pairs_skill_level(&self) -> bool {
        match self.skill {
            -1 => self.skill_level == 0,
            skill => skill >= 0 && self.skill_level > 0,
        }
    }

    /// What an unlock condition compares with.
    pub(super) fn position(&self) -> (i64, i64) {
        (self.phase as i64, i64::from(self.level))
    }

    pub(super) fn reject(&self, file: &Path, field: &str, rule: &'static str) -> super::LoadError {
        unsupported(file, &format!("squad[{}].{field}", self.card), rule)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Operation {
    pub stamp: u32,
    pub op: u8,
    pub card: u32,
    pub tile: GridPosition,
    pub direction: u8,
}

pub(crate) struct Operator {
    pub member: Member,
    pub panel: Panel,
    pub born: Fp,
    pub combat: Combat,
    /// As each deployment starts with it. An attack that it casts is among the abilities of `combat`.
    pub skill: Option<Skill>,
    /// What its talents do from each deployment on, in this order.
    pub talents: Vec<ActiveTalent>,
    /// What its common abilities and then its trait put on it, once it is on the field.
    pub passives: Vec<Passive>,
    /// What its trait puts on it while it blocks anyone.
    pub blocking: Vec<Passive>,
    /// What share of the price it paid a withdrawal gives back.
    pub refund: f32,
    /// What a global aura asks for.
    pub tags: Vec<String>,
    /// Whether it takes one of the `characterLimit` places and needs a free one.
    pub occupies: bool,
    /// The mask of tiles it can be deployed on.
    buildable: i32,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Spawn {
        tile: GridPosition,
        direction: u8,
        /// Whether the tile is ground, the only height where an operator blocks.
        ground: bool,
    },
    Withdraw,
    Skill,
}

#[derive(Clone, Copy)]
pub(crate) struct Request {
    pub stamp: Fp,
    pub index: usize,
    pub command: Command,
}

pub struct Run {
    pub(crate) stage: Stage,
    pub(crate) highland: f32,
    pub(crate) initial: i32,
    pub(crate) cap: i32,
    pub(crate) period: Fp,
    pub(crate) limit: usize,
    pub(crate) enemies: Vec<EnemySpec>,
    pub(crate) squad: Vec<Operator>,
    grants: Grants,
    pub(crate) operations: Vec<Request>,
}

/// Attributes.Reset 26FC2E8.
fn panel(a: Attributes) -> Panel {
    Panel(std::array::from_fn(|slot| {
        Panel::clamp(slot, Fp::from_float(a[slot])).raw_value()
    }))
}

fn number(v: &Value, file: &Path, name: &str) -> Result<f32> {
    fp_value(&Field {
        file,
        path: name.into(),
        value: v,
    })
}
fn integer(v: &Value, file: &Path, name: &str) -> Result<i32> {
    Field {
        file,
        path: name,
        value: v,
    }
    .int()
}

pub(crate) struct EnemySpec {
    pub side: crate::entity::BattleSide,
    pub panel: Panel,
    /// `None` without a squad.
    pub combat: Option<Combat>,
    pub volume: i32,
}
// FavorDB uses a step lookup.
fn bracket<T>(frames: &KeyFrames<T>, level: i32) -> (&T, &T, f32) {
    let i = frames
        .partition_point(|&(n, _)| n <= level)
        .saturating_sub(1);
    let (l, lo) = &frames[i];
    let (h, hi) = &frames[(i + 1).min(frames.len() - 1)];
    let t = if l == h {
        0.
    } else {
        let [level, l, h] = [level, *l, *h].map(i64::from);
        ((level - l) as f32 / (h - l) as f32).clamp(0., 1.)
    };
    (lo, hi, t)
}

fn interpolate(frames: &KeyFrames<Attributes>, level: i32) -> Attributes {
    let (lo, hi, t) = bracket(frames, level);
    std::array::from_fn(|slot| write(slot, lo[slot] + (hi[slot] - lo[slot]) * t))
}

/// What the hits of the `_attack` of a mode multiply the attack with. A run executes only a mode whose
/// slots receive no more than that.
fn attack_scale(m: &Member, modes: &[AssembledMode<'_>], index: usize, file: &Path) -> Result<Fp> {
    let mode = &modes[index];
    // Of the classes that a slot may hold, the heals read another key.
    let scales = mode.definition.attack.as_ref().is_some_and(|own| {
        let same = |mode: &&AssembledMode<'_>| mode.definition.attack.as_ref() == Some(own);
        own.class.ends_with("Attack") && modes.iter().filter(same).count() == 1
    });
    let mut scale = Fp::from(1);
    for (slot, parameters) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
        for p in parameters.iter().flat_map(|p| &p.received) {
            let fail = |rule| {
                let (unit, key, source) = (&m.character, &p.key, &p.source);
                let field = format!("{unit}._modes[{index}].{slot}[{key}] from {source}");
                Err(m.reject(file, &field, rule))
            };
            if !(scales && slot == "_attack" && p.key.eq_ignore_ascii_case(ATK_SCALE)) {
                return fail("require only atk_scale, for an attack that no other mode has");
            }
            scale = match p.value {
                BlackboardValue::Number(n) if (0. ..2147483648.).contains(&n) => Fp::from_float(n),
                _ => return fail("require a nonnegative number within FP range"),
            };
        }
    }
    Ok(scale)
}

// Both interpolations round integer attributes before the addition.
fn attributes_at(m: &Member, row: &CharacterRow<'_>, battle_phases: &KeyFrames<i32>) -> Attributes {
    let a = interpolate(&row.attributes, m.level);
    let a = row.favor.as_ref().map_or(a, |favor| {
        let (&trust, _, _) = bracket(battle_phases, m.favor);
        let delta = interpolate(favor, trust);
        std::array::from_fn(|slot| write(slot, a[slot] + delta[slot]))
    });
    add(a, &row.additions)
}

/// Whether a run executes `mode`, which `user` puts the member in.
fn executes(m: &Member, combat: &Combat, mode: usize, user: &str, file: &Path) -> Result<()> {
    let refusal = match combat.modes.get(mode).map(|mode| &mode.slots) {
        Some(Ok(_)) => return Ok(()),
        Some(Err(refusal)) => refusal.0.to_string(),
        None => "no such mode".into(),
    };
    let field = format!("{user} mode {mode}: {refusal}");
    Err(m.reject(file, &field, "require a mode that a run executes"))
}

/// `cast` as the member casts it in a battle, with the nodes of its own buff and what is `beside` it:
/// its mode is one of `combat`, to which its attack is added. `reach` finds the range of the member
/// without a range of its own.
fn casting(
    m: &Member,
    cast: SkillCast,
    (lists, beside): (Lists, Beside),
    p: &PrefabData,
    reach: impl Fn(Option<&str>) -> Result<Reach>,
    combat: &mut Combat,
    file: &Path,
) -> Result<Casting> {
    match cast {
        SkillCast::Buff(config) => {
            if let Some(mode) = config.mode {
                executes(m, combat, mode, "skill", file)?;
            }
            let passive = |buff: Buff, lists| Passive {
                group: Some(buff.group()),
                buff,
                lists,
            };
            let after = beside.after.map(|buff| passive(buff, Lists::default()));
            let mut add = |attack| {
                combat.abilities.push(AbilityData {
                    attack,
                    interrupt_on_detach: false,
                    end_anim: false,
                    escape: Fp::from(0),
                    at_event: false,
                    // One in a group has none.
                    after: after.iter().cloned().collect(),
                });
                AbilityId(combat.abilities.len() - 1)
            };
            let buffs: Arc<[_]> = [passive(config.buff, lists)].into();
            let period = lasting(&buffs);
            let lasts = beside.lasts;
            let mut strike = add(Attack::Buffs { buffs, lasts });
            if let Some(rules) = beside.mark {
                let reach = reach(None)?;
                let marks = beside.hits.into_iter().map(|(hit, ..)| hit.passive);
                let mark = add(Attack::Mark {
                    selector: Selector { rules, reach },
                    buffs: marks.collect(),
                });
                let children = [strike, mark];
                // The mark has no cooldown.
                strike = add(Attack::Group(AbilityGroup {
                    children: children.into(),
                    kind: Grouping::Parallel,
                    period,
                }));
                combat.commons.extend(children);
            }
            combat.strike = Some(strike);
            Ok(Casting::Buff {
                automatic: config.automatic,
                enters: config.enters_state,
            })
        }
        SkillCast::Attack {
            prefab,
            scale,
            range_id,
        } => {
            let reach = reach(range_id.as_deref())?;
            p.skill_attack(&m.character, &prefab, scale, beside.hits, reach, combat)
        }
    }
}

/// The range `id` of the table `ranges`, if it has one with grids.
pub(super) fn tiles(ranges: &Value, id: &str) -> Option<Reach> {
    let grids = ranges[id]["grids"].as_array();
    let grids = grids.filter(|grids| !grids.is_empty())?.iter();
    let tile = |g: &Value| Some((g["col"].as_i64()? as f32, g["row"].as_i64()? as f32));
    Some(Reach::Tiles(grids.map(tile).collect::<Option<_>>()?))
}

/// `m` in a battle, with every buff that it can give there.
fn operator(
    m: &Member,
    tables: &MemberTables,
    battle_phases: &KeyFrames<i32>,
    ranges: &Value,
    p: &PrefabData,
    templates: &mut Templates<'_>,
    file: &Path,
) -> Result<(Operator, Vec<Grant>)> {
    let fail = |field: &str, rule| m.reject(file, field, rule);
    let row = tables.member(m, file)?;
    if !matches!(
        (row.profession, row.sub_profession),
        ("CASTER", "corecaster")
            | ("MEDIC", "physician")
            | ("PIONEER", "charger")
            | ("SNIPER", "fastshot" | "siegesniper")
            | ("SPECIAL", "dollkeeper")
            | ("TANK", "duelist" | "guardian" | "protector")
            | ("WARRIOR", "centurion" | "fearless")
    ) {
        return Err(fail(
            "profession",
            "require centurion, charger, corecaster, dollkeeper, duelist, fastshot, fearless, guardian, physician, protector or siegesniper",
        ));
    }
    let a = attributes_at(m, &row, battle_phases);
    for (slot, name) in HIT_RATES {
        if a[slot] != 1. {
            return Err(fail(name, HIT_RATE_RULE));
        }
    }
    // Only a sum of additions gets here. A point of recovery still fits above any other number.
    if a[Panel::HP] >= 2147483648. {
        return Err(fail("maxHp", "require binary32 within FP range"));
    }
    let own = row
        .range_id
        .ok_or_else(|| fail("rangeId", "require a range key"))?;
    let prefabs = row.prefabs;
    let (mut unit, mut beside) = Assembly::member(p, m, row.parameters, prefabs.talent.as_ref());
    unit.unresolved.drain(..).try_for_each(Err)?;
    if m.favor < 0 {
        return Err(fail("favor", "require nonnegative trust points"));
    }
    let reach = |range: Option<&str>| -> Result<Reach> {
        let reach = tiles(ranges, range.unwrap_or(own));
        reach.ok_or_else(|| fail("rangeId", "require nonempty grids"))
    };
    let ranges = unit.modes.iter().map(|m| m.range_id.as_deref());
    let reaches = ranges.map(reach);
    let reaches = reaches.collect::<Result<Vec<_>>>()?;
    let mut combat = p.combat(
        &m.character,
        true,
        |mode| Some(reaches[mode].clone()),
        |mode, _: &_| attack_scale(m, &unit.modes, mode, file),
    )?;
    let reached = |id: &str| reach(Some(id));
    let talents = Talents::read(
        p,
        m,
        (&unit, &mut beside, &prefabs),
        combat.abilities.len(),
        reached,
        templates,
        file,
    )?;
    executes(m, &combat, talents.default_mode, "default", file)?;
    combat.default_mode = talents.default_mode;
    for (place, mode) in templates.modes.drain(..) {
        executes(m, &combat, mode, &place, file)?;
    }
    let first = combat.abilities.len();
    combat.abilities.extend(talents.abilities);
    combat.commons = (first..combat.abilities.len()).map(AbilityId).collect();
    let mut panel = panel(a);
    let skill = unit.skill.map(|SkillConfig { sp, cast }| {
        let slot = Panel::SP_RECOVERY_PER_SEC;
        panel.0[slot] = Panel::clamp(slot, sp.rate()).raw_value();
        let beside = (talents.cast, beside);
        let cast = casting(m, cast, beside, p, reach, &mut combat, file)?;
        Ok(Skill::new(sp, cast, &panel))
    });
    let skill = skill.transpose()?;
    let attached = talents.attached.into();
    let abilities = combat.abilities.iter_mut();
    abilities.for_each(|ability| ability.attack.attach(&attached));
    let (buildable, occupies) = p.deployment(&m.character);
    let operator = Operator {
        member: m.clone(),
        panel,
        combat,
        // BornState normalizes clip length by its own speed.
        born: Fp::from(1),
        skill,
        talents: talents.active,
        passives: talents.passives,
        blocking: talents.blocking,
        refund: p.refund(&m.character),
        tags: row.tags,
        occupies,
        buildable,
    };
    Ok((operator, talents.grants))
}

fn request(
    op: &Operation,
    squad: &[Operator],
    stage: &Stage,
    map: &Value,
    file: &Path,
    previous: Fp,
) -> Result<Request> {
    let index = squad
        .iter()
        .position(|o| o.member.card == op.card)
        .ok_or_else(|| unsupported(file, "operation.card", "require a squad card"))?;
    let seconds = f32::from_bits(op.stamp);
    let stamp = Fp::from_float(seconds);
    if !(0.0..2147483648.).contains(&seconds) || stamp <= previous {
        return Err(unsupported(
            file,
            "operation.stamp",
            "require strictly increasing positive FP-representable f32 times",
        ));
    }

    let tile = op.tile;
    if !stage.map.contains(tile) || op.direction > 3 {
        return Err(unsupported(
            file,
            "operation.tile/direction",
            "require a map tile and direction 0..3",
        ));
    }
    let command = match op.op {
        0 => {
            let t = map["map"][stage.map.height - 1 - tile.row as usize][tile.col as usize]
                .as_u64()
                .unwrap();
            let build = integer(
                &map["tiles"][t as usize]["buildableType"],
                file,
                "buildableType",
            )?;
            if build & squad[index].buildable == 0 {
                return Err(unsupported(
                    file,
                    "operation.tile",
                    "require a tile that the operator's buildableType allows",
                ));
            }
            let ground = match integer(&map["tiles"][t as usize]["heightType"], file, "heightType")?
            {
                0 => true,
                1 => false,
                _ => {
                    return Err(unsupported(
                        file,
                        "heightType",
                        "require ground (0) or highland (1)",
                    ));
                }
            };
            Command::Spawn {
                ground,
                tile,
                direction: op.direction,
            }
        }
        1 => Command::Withdraw,
        2 if matches!(
            &squad[index].skill,
            Some(Skill { cast, .. }) if match cast {
                Casting::Buff { automatic, .. } => !automatic,
                Casting::Attack(_) => false,
                Casting::Strike { .. } => true,
            }
        ) =>
        {
            Command::Skill
        }
        2 => {
            return Err(unsupported(
                file,
                "operation.op",
                "require a member with a manual skill for SKILL (2)",
            ));
        }
        _ => {
            return Err(unsupported(
                file,
                "operation.op",
                "require SPAWN (0), WITHDRAW (1) or SKILL (2)",
            ));
        }
    };
    Ok(Request {
        stamp,
        index,
        command,
    })
}

fn highland(data: &GameData, level_id: &str, operations: &[Request]) -> Result<f32> {
    if !operations
        .iter()
        .any(|r| matches!(r.command, Command::Spawn { ground: false, .. }))
    {
        return Ok(0.);
    }
    let path = data.root.join("map_camera_views/summary.json");
    let highland = Field {
        file: &path,
        path: format!("{level_id}._debug.highlandHeight"),
        value: &json(&path)?[level_id]["_debug"]["highlandHeight"],
    };
    let height = highland.float()?;
    highland.require(height >= 0., "require nonnegative highland height")?;
    Ok(height)
}

impl Run {
    pub fn load(data: &GameData, id: &str, prefabs: &PrefabData, input: &Input) -> Result<Self> {
        let (file, value, level_id) = data.read_level(id)?;
        let stage = Stage::parse(data, id, prefabs, &file, &value)?;
        let options = &value["options"];
        let int = |name: &str| integer(&options[name], &file, name);
        let initial = int("initialCost")?;
        let cap = int("maxCost")?;
        let limit = int("characterLimit")?;
        let period = Fp::from_float(number(
            &options["costIncreaseTime"],
            &file,
            "costIncreaseTime",
        )?);
        if cap < 0 {
            return Err(unsupported(
                &file,
                "options.maxCost",
                "require nonnegative cost cap",
            ));
        }
        let mut squad: Vec<Operator> = Vec::new();
        let mut grants = Grants::default();
        if !input.squad.is_empty() {
            let favor_file = data.root.join("excel/favor_table.json");
            let favor = json(&favor_file)?;
            let frames = Field::root(&favor_file, &favor)
                .object()?
                .get("favorFrames")?;
            let battle_phases =
                keyframes(&frames, |data| data.object()?.get("battlePhase")?.int())?;
            let ranges = json(&data.root.join("excel/range_table.json"))?;
            let mut templates = Templates::new(data, prefabs, &input.squad, &ranges);
            for m in &input.squad {
                if m.card == 0
                    || squad.len() >= 12
                    || squad
                        .iter()
                        .any(|o| o.member.card == m.card || o.member.character == m.character)
                {
                    return Err(unsupported(
                        &file,
                        "squad",
                        "require at most 12 distinct operators with unique nonzero cards",
                    ));
                }
                let (operator, given) = operator(
                    m,
                    &data.members,
                    &battle_phases,
                    &ranges,
                    prefabs,
                    &mut templates,
                    &file,
                )?;
                grants.add(m, given, &file)?;
                squad.push(operator);
            }
        }
        let enemies = stage
            .enemies
            .iter()
            .map(|(key, (enemy, prefab))| {
                let panel = panel(enemy.attributes);
                let combat = (!squad.is_empty())
                    .then(|| {
                        let admit = |_, mode: &_| prefabs.check_end(key, mode, panel);
                        let radius = enemy.range_radius.filter(|&v| v > 0.);
                        prefabs.combat(key, false, |_| radius.map(Reach::Circle), admit)
                    })
                    .transpose()?;
                Ok(EnemySpec {
                    side: prefab.side,
                    panel,
                    volume: enemy
                        .block_volume
                        .filter(|&v| v >= 0)
                        .unwrap_or(prefab.volume),
                    combat,
                })
            })
            .collect::<Result<_>>()?;
        let mut operations = Vec::new();
        let mut previous = Fp::from(0);
        let map = &value["mapData"];
        for op in &input.operations {
            let req = request(op, &squad, &stage, map, &file, previous)?;
            previous = req.stamp;
            operations.push(req);
        }
        if squad
            .iter()
            .any(|o| !input.operations.iter().any(|r| r.card == o.member.card))
        {
            return Err(unsupported(
                &file,
                "squad",
                "unreferenced member: require at least one operation per supplied card",
            ));
        }
        let highland = highland(data, &level_id, &operations)?;
        Ok(Self {
            highland,
            stage,
            initial,
            cap,
            limit: limit.clamp(0, 99) as usize,
            period,
            enemies,
            squad,
            grants,
            operations,
        })
    }

    /// [`Grants::gives`] for this squad.
    pub(crate) fn gives(&self, card: Option<u32>, key: &str) -> bool {
        self.grants.gives(card, key)
    }
}
