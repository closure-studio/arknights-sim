use super::assembly::{AssembledMode, Assembly};
use super::parameters::{
    Attributes, CharacterRow, HIT_RATE_RULE, HIT_RATES, KeyFrames, MemberTables, SkillType, Source,
    fp_value, keyframes, write,
};
use super::read::{Field, Result, json, unsupported};
use super::{GameData, GridPosition, PrefabData, Stage};
use crate::engine::{Fp, Panel};
use crate::entity::Reach;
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
    pub potential: u32,
    /// Index into the character's skills, or -1 for none.
    pub skill: i32,
    /// mainSkillLvl + specializeLevel, counted from 1; 0 when `skill` is -1.
    pub skill_level: i32,
}

impl Member {
    /// Whether `skill_level` is 0 without a skill and positive with one.
    pub(crate) fn pairs_skill_level(&self) -> bool {
        match self.skill {
            -1 => self.skill_level == 0,
            skill => skill >= 0 && self.skill_level > 0,
        }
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
    pub combat: crate::entity::Combat,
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
    pub combat: Option<crate::entity::Combat>,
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
///
/// The duration that a skill may copy to its attack entries changes nothing: the attack classes and
/// what they start read `duration` only as `_cooldownKey` under `_timeMode` 3 (306B25C), and `Slots`
/// requires 0.
fn check_slots(m: &Member, modes: &[AssembledMode<'_>], index: usize, file: &Path) -> Result<()> {
    let mode = &modes[index];
    for (slot, parameters) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
        let mut entries = parameters
            .iter()
            .flat_map(|p| p.received.iter().chain(&p.undecided))
            .filter(|p| !matches!(p.source, Source::SkillDuration { .. }));
        if let Some(p) = entries.next() {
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
    let Some(favor) = &row.favor else { return a };
    let (&trust, _, _) = bracket(battle_phases, m.favor);
    let delta = interpolate(favor, trust);
    std::array::from_fn(|slot| write(slot, a[slot] + delta[slot]))
}

fn operator(
    m: &Member,
    tables: &MemberTables,
    battle_phases: &KeyFrames<i32>,
    ranges: &Value,
    p: &PrefabData,
    file: &Path,
) -> Result<Operator> {
    let fail = |field: &str, rule| m.reject(file, field, rule);
    if m.potential != 0 {
        return Err(fail("potential", "require rank 0"));
    }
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
    if let Some(talent) = row.parameters.talents.first() {
        return Err(fail(
            &talent.board.source.to_string(),
            "unlocked talent unsupported; require phase/level below unlockCondition or potential below requiredPotentialRank",
        ));
    }
    let a = attributes_at(m, &row, battle_phases);
    for (slot, name) in HIT_RATES {
        if a[slot] != 1. {
            return Err(fail(name, HIT_RATE_RULE));
        }
    }
    let range = row
        .range_id
        .ok_or_else(|| fail("rangeId", "require a range key"))?;
    // A run has no operation that casts, so without its prefab a manual skill can only act through
    // its attack entries.
    let gap = row.parameters.skill.as_ref().filter(|s| {
        s.skill_type != SkillType::Manual || !s.board.blackboard.attack().entries().is_empty()
    });
    let gap = gap.map(|s| s.missing_prefab(p, &m.character));
    let skill_range = row.parameters.skill.as_ref().and_then(|s| {
        let range = s.range_id.as_deref().filter(|range| !range.is_empty())?;
        Some(format!("{} rangeId {range}", s.board.source))
    });
    let unit = Assembly::member(p, m, row.parameters);
    // Without a usable prefab there is no mode, and `unresolved` says why.
    if !unit.modes.is_empty() {
        check_slots(m, &unit.modes, 0, file)?;
    }
    unit.unresolved.into_iter().chain(gap).try_for_each(Err)?;
    if m.favor < 0 {
        return Err(fail("favor", "require nonnegative trust points"));
    }
    let slots = |mode, _: &_| match mode {
        // Checked above, before what is unresolved.
        0 => Ok(()),
        _ => {
            check_slots(m, &unit.modes, mode, file)?;
            // Character.GetModeRangeId (2B61D00) gives it to the modes that the skill prefab lists
            // (2A53FA4), whether the skill is active or not.
            skill_range.as_ref().map_or(Ok(()), |range| {
                let field = format!("{}._modes[{mode}] range from {range}", m.character);
                Err(m.reject(
                    file,
                    &field,
                    "require a skill level without a range of its own",
                ))
            })
        }
    };
    let tiles = ranges[range]["grids"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| fail("rangeId", "require nonempty grids"))?
        .iter()
        .map(|g| {
            Ok((
                integer(&g["col"], file, "range.col")? as f32,
                integer(&g["row"], file, "range.row")? as f32,
            ))
        })
        .collect::<Result<_>>()?;
    let combat = p.combat(&m.character, true, Some(Reach::Tiles(tiles)), slots)?;
    let (buildable, occupies) = p.deployment(&m.character);
    Ok(Operator {
        member: m.clone(),
        panel: panel(a),
        combat,
        // BornState normalizes clip length by its own speed.
        born: Fp::from(1),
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
        _ => {
            return Err(unsupported(
                file,
                "operation.op",
                "require SPAWN (0) or WITHDRAW (1); SKILL is unsupported",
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
                    &file,
                )?);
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
                        prefabs.combat(key, false, radius.map(Reach::Circle), admit)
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
