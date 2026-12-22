use super::assembly::{Assembly, Parameters, Unresolved};
use super::level::{ENEMIES, defined};
use super::parameters::{Source, Tables};
use super::read::{Field, Result, json, shape, unsupported};
use super::{GameData, GridPosition, PrefabData, Stage};
use crate::engine::{Fp, Panel};
use crate::math::round_int;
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
    pub range: Vec<(f32, f32)>,
    pub panel: Panel,
    pub born: Fp,
    pub combat: crate::entity::Combat,
    placement: i32,
}

#[derive(Clone, Copy)]
pub(crate) enum Command {
    Spawn {
        tile: GridPosition,
        direction: u8,
        can_block: bool,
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

// AttributesData constructor (434EC74), before database leaves or character keyframes.
const FIELDS: &[(usize, &str)] = &[
    (Panel::HP, "maxHp"),
    (Panel::ATK, "atk"),
    (Panel::DEF, "def"),
    (Panel::RES, "magicResistance"),
    (Panel::COST, "cost"),
    (Panel::BLOCK, "blockCnt"),
    (Panel::MOVE_SPEED, "moveSpeed"),
    (Panel::ATTACK_SPEED, "attackSpeed"),
    (Panel::BASE_ATTACK_TIME, "baseAttackTime"),
    (Panel::HP_RECOVERY_PER_SEC, "hpRecoveryPerSec"),
    // Entity.Init (27BCC18) replaces SP_RECOVERY_PER_SEC with the default SpData increment.
    (Panel::MAX_DEPLOY_COUNT, "maxDeployCount"),
    (Panel::TAUNT, "tauntLevel"),
    (Panel::RESPAWN, "respawnTime"),
    (Panel::MASS_LEVEL, "massLevel"),
    (Panel::BASE_FORCE_LEVEL, "baseForceLevel"),
    (Panel::EP_DAMAGE_RESISTANCE, "epDamageResistance"),
    (Panel::EP_RESISTANCE, "epResistance"),
    (Panel::DAMAGE_HITRATE_PHYSICAL, "damageHitratePhysical"),
    (Panel::DAMAGE_HITRATE_MAGICAL, "damageHitrateMagical"),
    (Panel::EP_BREAK_RECOVER_SPEED, "epBreakRecoverSpeed"),
];

fn attributes() -> [f32; Panel::LEN] {
    let mut a = [0.; Panel::LEN];
    for i in [
        Panel::COST,
        Panel::BLOCK,
        Panel::MOVE_SPEED,
        Panel::BASE_ATTACK_TIME,
        Panel::SP_RECOVERY_PER_SEC,
        Panel::MAX_DEPLOY_COUNT,
        Panel::ONE_MINUS_STATUS_RESISTANCE,
        Panel::SP_RECOVER_RATIO,
        Panel::DAMAGE_HITRATE_PHYSICAL,
        Panel::DAMAGE_HITRATE_MAGICAL,
        Panel::EP_BREAK_RECOVER_SPEED,
        Panel::SLOW_DOWN,
        Panel::BLOCK_RADIUS_SCALE,
    ] {
        a[i] = 1.;
    }
    a[Panel::HP] = 100.;
    a[Panel::ATTACK_SPEED] = 100.;
    a[Panel::RESPAWN] = 60.;
    a[Panel::MAX_EP] = 1000.;
    a
}

fn panel(a: [f32; Panel::LEN]) -> Panel {
    Panel(a.map(|v| Fp::from_float(v).raw_value()))
}

fn number(v: &Value, file: &Path, name: &str) -> Result<f32> {
    fp_value(&Field {
        file,
        path: name.into(),
        value: v,
    })
}
fn fp_value(f: &Field<'_>) -> Result<f32> {
    let n = f.float()?;
    f.require(n.abs() < 2147483648., "require binary32 within FP range")?;
    Ok(n)
}
fn integer(v: &Value, file: &Path, name: &str) -> Result<i32> {
    Field {
        file,
        path: name,
        value: v,
    }
    .int()
}
fn write(slot: usize, v: f32) -> f32 {
    match slot {
        Panel::HP
        | Panel::ATK
        | Panel::DEF
        | Panel::COST
        | Panel::BLOCK
        | Panel::MAX_DEPLOY_COUNT
        | Panel::TAUNT
        | Panel::RESPAWN
        | Panel::MASS_LEVEL
        | Panel::BASE_FORCE_LEVEL => round_int(v) as f32,
        _ => v,
    }
}

pub(crate) struct EnemySpec {
    pub side: crate::entity::BattleSide,
    pub panel: Panel,
    /// `None` without a squad.
    pub combat: Option<crate::entity::Combat>,
    pub volume: i32,
    /// Search radius from MOVE.
    pub radius: Option<f32>,
}
fn enemy_spec(
    data: &GameData,
    level: &Value,
    key: &str,
    file: &Path,
    prefab: &super::prefab::Prefab,
    combat: Option<crate::entity::Combat>,
) -> Result<EnemySpec> {
    // Stage admission establishes an exact key and level zero for every used template.
    let base = &data.enemies[key]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["level"] == 0)
        .unwrap()["enemyData"];
    let local = &level["enemyDbRefs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == key)
        .unwrap()["overwrittenData"];
    let mut a = attributes();
    let mut block = None;
    let mut radius = None;
    let db = data.root.join(ENEMIES);
    for (file, source) in [(db.as_path(), base), (file, local)] {
        if let Some(value) = source.get("rangeRadius") {
            radius = defined(
                Field {
                    file,
                    path: format!("{key}.rangeRadius"),
                    value,
                },
                fp_value,
            )?
            .or(radius);
        }
        if let Some(value) = source["attributes"].get("blockVolume") {
            block = defined(
                Field {
                    file,
                    path: format!("{key}.attributes.blockVolume"),
                    value,
                },
                Field::int,
            )?
            .or(block);
        }
        for &(i, name) in FIELDS {
            let Some(value) = source["attributes"].get(name) else {
                continue;
            };
            let field = Field {
                file,
                path: format!("{key}.attributes.{name}"),
                value,
            };
            if let Some(v) = defined(field, fp_value)? {
                a[i] = write(i, v);
            }
        }
    }
    Ok(EnemySpec {
        side: prefab.side,
        panel: panel(a),
        combat,
        radius: radius.filter(|&v| v > 0. && combat.is_some_and(|c| c.searches)),
        volume: block.filter(|&v| v >= 0).unwrap_or(prefab.volume),
    })
}

// FavorDB uses a step lookup. Both attribute interpolations round integer writes before addition.
fn bracket<'a>(
    frames: &'a Value,
    level: i32,
    file: &Path,
    name: &str,
) -> Result<(&'a Value, &'a Value, f32)> {
    let rows = frames
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| shape(file, name.into(), "nonempty keyframes"))?;
    let mut lo = 0;
    let mut previous = None;
    for (i, row) in rows.iter().enumerate() {
        let n = integer(&row["level"], file, name)?;
        if previous.is_some_and(|p| p >= n) {
            return Err(unsupported(
                file,
                name,
                "require strictly increasing keyframe levels",
            ));
        }
        if n <= level {
            lo = i;
        }
        previous = Some(n);
    }
    let hi = (lo + 1).min(rows.len() - 1);
    let l = rows[lo]["level"].as_i64().unwrap();
    let h = rows[hi]["level"].as_i64().unwrap();
    let t = if l == h {
        0.
    } else {
        ((i64::from(level) - l) as f32 / (h - l) as f32).clamp(0., 1.)
    };
    Ok((&rows[lo]["data"], &rows[hi]["data"], t))
}

/// A run executes mode 0, whose slots must receive nothing.
///
/// The missing prefab of a selected skill is accepted unless the skill has attack entries: a run
/// has no operation that casts, so only the attack board could carry the skill into the battle.
/// The duration it may copy there changes nothing. The attack classes and what they start read
/// `duration` only as `_cooldownKey` under `_timeMode` 3 (306B25C), and `Slots` requires 0.
fn check_slots(m: &Member, unit: Assembly<'_>, file: &Path) -> Result<()> {
    if let Some(mode) = unit.modes.first() {
        for (slot, parameters) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
            let mut entries = parameters
                .iter()
                .flat_map(|p| p.received.iter().chain(&p.undecided))
                .filter(|p| !matches!(p.source, Source::SkillDuration { .. }));
            if let Some(p) = entries.next() {
                let field = format!(
                    "{}._modes[0].{slot}[{}] from {}",
                    m.character, p.key, p.source
                );
                return Err(m.reject(file, &field, "require an empty blackboard"));
            }
        }
    }
    let attacks = matches!(&unit.parameters, Parameters::Member(p)
        if p.skill.iter().any(|s| !s.board.blackboard.attack().entries().is_empty()));
    for unresolved in unit.unresolved {
        match unresolved {
            Unresolved::SkillPrefab(_) if !attacks => {}
            Unresolved::SkillPrefab(error) | Unresolved::Component(error) => return Err(error),
        }
    }
    Ok(())
}

fn attributes_at(
    m: &Member,
    c: &Value,
    phase: &Value,
    favor: &Value,
    file: &Path,
) -> Result<[f32; Panel::LEN]> {
    let (step, _, _) = bracket(&favor["favorFrames"], m.favor, file, "favorFrames")?;
    let trust = integer(&step["battlePhase"], file, "battlePhase")?;
    let mut a = attributes();
    for (frames, level, delta) in [
        (&phase["attributesKeyFrames"], m.level, false),
        (&c["favorKeyFrames"], trust, true),
    ] {
        if delta && frames.is_null() {
            continue;
        }
        let (lo, hi, t) = bracket(frames, level, file, "attributesKeyFrames")?;
        for &(i, name) in FIELDS {
            if i >= Panel::EP_DAMAGE_RESISTANCE && lo.get(name).is_none() {
                continue;
            }
            let x = number(&lo[name], file, name)?;
            let y = number(&hi[name], file, name)?;
            let v = write(i, x + (y - x) * t);
            a[i] = if delta { write(i, a[i] + v) } else { v };
        }
    }
    Ok(a)
}

fn operator(
    m: &Member,
    tables: &Tables,
    favor: &Value,
    ranges: &Value,
    p: &PrefabData,
    file: &Path,
) -> Result<Operator> {
    let fail = |field: &str, rule| m.reject(file, field, rule);
    if m.potential != 0 {
        return Err(fail("potential", "require rank 0"));
    }
    let c = &tables.characters[&m.character];
    let placement = match (c["profession"].as_str(), c["subProfessionId"].as_str()) {
        (Some("CASTER"), Some("corecaster")) | (Some("SNIPER"), Some("fastshot")) => 2,
        (Some("TANK"), Some("guardian" | "protector")) => 1,
        _ => {
            return Err(fail(
                "profession",
                "require corecaster, fastshot, guardian or protector",
            ));
        }
    };
    let parameters = tables.member(m, file)?;
    let phase = &c["phases"][m.phase];
    if let Some(talent) = parameters.talents.first() {
        return Err(fail(
            &talent.board.source.to_string(),
            "unlocked talent unsupported; require phase/level below unlockCondition or potential below requiredPotentialRank",
        ));
    }
    check_slots(m, Assembly::member(p, m, parameters), file)?;
    if m.favor < 0 {
        return Err(fail("favor", "require nonnegative trust points"));
    }
    let a = attributes_at(m, c, phase, favor, file)?;
    let combat = p.combat(&m.character, 0, true)?;
    Ok(Operator {
        member: m.clone(),
        range: ranges[phase["rangeId"]
            .as_str()
            .ok_or_else(|| fail("rangeId", "require a range key"))?]["grids"]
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
            .collect::<Result<_>>()?,
        panel: panel(a),
        combat,
        // BornState normalizes clip length by its own speed.
        born: Fp::from(1),
        placement,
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
            if build & squad[index].placement == 0 {
                return Err(unsupported(
                    file,
                    "operation.tile",
                    "require a buildable tile matching operator placement",
                ));
            }
            let can_block =
                match integer(&map["tiles"][t as usize]["heightType"], file, "heightType")? {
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
                can_block,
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
    if !operations.iter().any(|r| {
        matches!(
            r.command,
            Command::Spawn {
                can_block: false,
                ..
            }
        )
    }) {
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
            let tables = Tables::open(data, &input.squad)?;
            let favor = json(&data.root.join("excel/favor_table.json"))?;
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
                squad.push(operator(m, &tables, &favor, &ranges, prefabs, &file)?);
            }
        }
        let enemies = stage
            .enemies
            .iter()
            .map(|(key, (_, prefab))| {
                let combat = (!squad.is_empty())
                    .then(|| prefabs.combat(key, 0, false))
                    .transpose()?;
                enemy_spec(data, &value, key, &file, prefab, combat)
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
