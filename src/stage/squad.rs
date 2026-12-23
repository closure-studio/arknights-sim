use super::assembly::{AssembledMode, Assembly};
use super::parameters::{
    Attributes, CharacterRow, HIT_RATE_RULE, HIT_RATES, KeyFrames, MemberTables, add, fp_value,
    keyframes, write,
};
use super::read::{Field, Result, json, unsupported};
use super::talent::{ActiveTalent, Passive, Talents, Templates};
use super::{BuffCast, GameData, GridPosition, PrefabData, SkillCast, SkillConfig, Stage};
use crate::engine::{Fp, Panel};
use crate::entity::{BuffCasting, Casting, Combat, Reach, Skill};
use serde_json::Value;
use std::path::Path;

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

/// A run executes only a mode whose slots receive nothing.
fn check_slots(m: &Member, modes: &[AssembledMode<'_>], index: usize, file: &Path) -> Result<()> {
    let mode = &modes[index];
    for (slot, parameters) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
        if let Some(p) = parameters.iter().flat_map(|p| &p.received).next() {
            let (unit, key, source) = (&m.character, &p.key, &p.source);
            let field = format!("{unit}._modes[{index}].{slot}[{key}] from {source}");
            return Err(m.reject(file, &field, "require an empty blackboard"));
        }
    }
    Ok(())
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

/// No buff of an aura may meet another one of its key on an operator that it enters.
fn check_auras(squad: &[Operator], file: &Path) -> Result<()> {
    let has =
        |op: &Operator, key: &str| {
            let skill = op.skill.as_ref();
            op.talents.iter().any(|t| t.keys().any(|other| other == key))
            || skill.is_some_and(|skill| {
                matches!(&skill.cast, Casting::Buff(cast) if cast.config.buff.key == key)
            })
        };
    for owner in squad {
        let auras = owner.talents.iter().filter_map(|t| t.aura.as_ref());
        for Passive { buff, .. } in auras.flat_map(|aura| &aura.buffs) {
            let mut others = squad
                .iter()
                .filter(|op| op.member.card != owner.member.card);
            if others.any(|other| has(other, &buff.key)) {
                let field = format!("{} buff {}", owner.member.character, buff.key);
                let rule = "require a key that no other member of the squad has";
                return Err(owner.member.reject(file, &field, rule));
            }
        }
    }
    Ok(())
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

/// `cast` as the member casts it in a battle: its mode is one of `combat`, to which its attack is
/// added.
fn casting(
    m: &Member,
    cast: SkillCast,
    p: &PrefabData,
    reach: impl Fn(&str) -> Result<Reach>,
    combat: &mut Combat,
    file: &Path,
) -> Result<Casting> {
    match cast {
        SkillCast::Buff(config) => {
            if let Some(mode) = config.mode {
                executes(m, combat, mode, "skill", file)?;
            }
            Ok(Casting::Buff(BuffCasting {
                config,
                effect: Fp::from(0),
                routine: None,
            }))
        }
        SkillCast::Attack {
            prefab,
            scale,
            range_id,
        } => {
            let reach = range_id.as_deref().map(reach).transpose()?;
            let attack = p.skill_attack(&m.character, &prefab, scale, reach, combat)?;
            Ok(Casting::Attack(attack))
        }
    }
}

fn operator(
    m: &Member,
    tables: &MemberTables,
    battle_phases: &KeyFrames<i32>,
    ranges: &Value,
    p: &PrefabData,
    templates: &mut Templates,
    file: &Path,
) -> Result<Operator> {
    let fail = |field: &str, rule| m.reject(file, field, rule);
    let row = tables.member(m, file)?;
    if !matches!(
        (row.profession, row.sub_profession),
        ("CASTER", "corecaster") | ("SNIPER", "fastshot") | ("TANK", "guardian" | "protector")
    ) {
        return Err(fail(
            "profession",
            "require corecaster, fastshot, guardian or protector",
        ));
    }
    let a = attributes_at(m, &row, battle_phases);
    for (slot, name) in HIT_RATES {
        if a[slot] != 1. {
            return Err(fail(name, HIT_RATE_RULE));
        }
    }
    let own = row
        .range_id
        .ok_or_else(|| fail("rangeId", "require a range key"))?;
    let mut unit = Assembly::member(p, m, row.parameters);
    unit.unresolved.drain(..).try_for_each(Err)?;
    if m.favor < 0 {
        return Err(fail("favor", "require nonnegative trust points"));
    }
    let reach = |range: &str| -> Result<Reach> {
        let tiles = ranges[range]["grids"].as_array().filter(|v| !v.is_empty());
        let tiles = tiles.ok_or_else(|| fail("rangeId", "require nonempty grids"))?;
        let tile = |g: &Value| {
            Ok((
                integer(&g["col"], file, "range.col")? as f32,
                integer(&g["row"], file, "range.row")? as f32,
            ))
        };
        Ok(Reach::Tiles(tiles.iter().map(tile).collect::<Result<_>>()?))
    };
    let ranges = unit.modes.iter().map(|m| m.range_id.as_deref());
    let reaches = ranges.map(|id| reach(id.unwrap_or(own)));
    let reaches = reaches.collect::<Result<Vec<_>>>()?;
    let mut combat = p.combat(
        &m.character,
        true,
        |mode| Some(reaches[mode].clone()),
        |mode, _: &_| check_slots(m, &unit.modes, mode, file),
    )?;
    let talents = Talents::read(p, m, &unit, reach, templates, file)?;
    executes(m, &combat, talents.default_mode, "default", file)?;
    combat.default_mode = talents.default_mode;
    let mut panel = panel(a);
    let skill = unit.skill.map(|SkillConfig { sp, cast }| {
        let slot = Panel::SP_RECOVERY_PER_SEC;
        panel.0[slot] = Panel::clamp(slot, sp.rate()).raw_value();
        let cast = casting(m, cast, p, reach, &mut combat, file)?;
        Ok(Skill::new(sp, cast, &panel))
    });
    let skill = skill.transpose()?;
    let (buildable, occupies) = p.deployment(&m.character);
    Ok(Operator {
        member: m.clone(),
        panel,
        combat,
        // BornState normalizes clip length by its own speed.
        born: Fp::from(1),
        skill,
        talents: talents.active,
        occupies,
        buildable,
    })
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
            Some(Skill {
                cast: Casting::Buff(BuffCasting {
                    config: BuffCast {
                        automatic: false,
                        ..
                    },
                    ..
                }),
                ..
            })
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
        if !input.squad.is_empty() {
            let favor_file = data.root.join("excel/favor_table.json");
            let favor = json(&favor_file)?;
            let frames = Field::root(&favor_file, &favor)
                .object()?
                .get("favorFrames")?;
            let battle_phases =
                keyframes(&frames, |data| data.object()?.get("battlePhase")?.int())?;
            let ranges = json(&data.root.join("excel/range_table.json"))?;
            let mut templates = Templates::new(data, prefabs, &input.squad);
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
                squad.push(operator(
                    m,
                    &data.members,
                    &battle_phases,
                    &ranges,
                    prefabs,
                    &mut templates,
                    &file,
                )?);
            }
            check_auras(&squad, &file)?;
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
            operations,
        })
    }
}
