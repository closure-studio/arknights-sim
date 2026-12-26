use super::assembly::{AssembledMode, Assembly};
use super::collect;
use super::parameters::{
    Attributes, CharacterRow, Frame, HIT_RATE_RULE, HIT_RATES, KeyFrames, add, keyframes, write,
};
use super::prefab::{ATK_SCALE, Loaded};
use super::skill::Beside;
use super::talent::{ActiveTalent, Talents};
use super::{GameData, GridPosition, PrefabData, SkillCast, SkillConfig, Stage, no_attack};
use crate::engine::{
    Attribute, Blackboard, BlackboardValue, Fp, OptionsData, Panel, RangeOptions, RangeTable,
    UnitClass,
};
use crate::entity::{
    ATTRIBUTES, AbilityBuff, AbilityGroup, AbilityId, Attack, AttributeRow, BuffData, BuffTemplate,
    Casting, Combat, Grouping, Masks, Searches, Skill, Targeting, attack_time,
};
use crate::parts::NODES;
use crate::parts::node::Templates;
use crate::parts::target::options::PROFESSIONS;
use crate::parts::target::ranges;
use crate::read::Rule::{self, Abilities, Cards, Data, Levels, Skills};
use crate::read::{Field, LoadError, Log, Reported, Result, every};
use crate::sort::legacy_sort;
use serde_json::Value;
use std::collections::BTreeMap;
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

    pub(super) fn reject(&self, log: &Log, file: &Path, field: &str, rule: Rule) -> Reported {
        log.refuse(file, format!("squad[{}].{field}", self.card), rule)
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

#[derive(Clone)]
pub(crate) struct Operator {
    pub class: Arc<dyn UnitClass>,
    pub member: Member,
    pub panel: Panel,
    /// What it is immune to by its data.
    pub immunities: Masks,
    pub born: Fp,
    pub combat: Combat,
    /// As each deployment starts with it. An attack that it casts is among the abilities of `combat`.
    pub skill: Option<Skill>,
    /// What its talents do from each deployment on, in this order.
    pub talents: Vec<ActiveTalent>,
    /// What its common abilities put on it, once it is on the field, and then what its trait does.
    pub commons: Vec<AbilityBuff>,
    pub own_trait: Vec<AbilityBuff>,
    /// What its trait puts on it while it blocks anyone.
    pub blocking: Vec<AbilityBuff>,
    /// What share of the price it paid a withdrawal gives back.
    pub refund: f32,
    /// What a global aura asks for.
    pub tags: Vec<String>,
    /// CharacterData.profession, a ProfessionCategory.
    pub profession: i32,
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
    pub stamp: f32,
    pub index: usize,
    pub command: Command,
}

#[derive(Clone)]
pub struct Run {
    pub(crate) stage: Stage,
    pub(crate) highland: f32,
    pub(crate) initial: i32,
    pub(crate) cap: i32,
    pub(crate) period: Fp,
    pub(crate) limit: usize,
    pub(crate) enemies: Vec<EnemySpec>,
    pub(crate) squad: Vec<Operator>,
    /// The nodes of every buff template that a buff of the battle can name, by `templateKey`.
    pub(crate) templates: BTreeMap<String, BuffTemplate>,
    /// The entries of buff_table.json that the breaks of the elements bring, by key: those of every element that
    /// a node of the battle can hurt.
    pub(crate) breaks: BTreeMap<String, Arc<BuffData>>,
    /// Empty without a squad, when no one looks for a target.
    pub(crate) ranges: RangeTable,
    pub(crate) operations: Vec<Request>,
}

/// Attributes.Reset 26FC2E8.
fn panel(a: Attributes) -> Panel {
    let mut panel = Panel([0; Panel::LEN]);
    for &AttributeRow { attribute, .. } in ATTRIBUTES {
        let value = Fp::from_float(a[attribute as usize]);
        panel.set(attribute, attribute.clamp(value));
    }
    panel
}

/// The option `name` of a level.
fn option<'a>(log: &'a Log, file: &'a Path, options: &'a Value, name: &str) -> Field<'a> {
    Field {
        log,
        file,
        path: name.into(),
        value: &options[name],
    }
}
#[derive(Clone)]
pub(crate) struct EnemySpec {
    pub class: Arc<dyn UnitClass>,
    pub side: crate::entity::BattleSide,
    pub panel: Panel,
    /// `None` without a squad.
    pub combat: Option<Combat>,
    pub volume: i32,
    /// See [`PrefabData::die_time`]. No enemy dies without a squad.
    pub die: Option<f32>,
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

fn interpolate(frames: &KeyFrames<Frame>, level: i32) -> Attributes {
    let ((lo, _), (hi, _), t) = bracket(frames, level);
    std::array::from_fn(|slot| write(slot, lo[slot] + (hi[slot] - lo[slot]) * t))
}

/// The entries of the board of an attack that its selector (2AB6D48) and its ranges read.
const SEARCHED: [&str; 3] = ["max_target", "range_scale", "ability_range_radius"];

/// UnitMode.OnInit 2BCA688-748: the radius that a mode asks its ranges for, from that of its unit and the board of
/// its attack.
fn mode_radius(own: f32, board: &Blackboard) -> f32 {
    let scaled = board
        .number("range_scale")
        .map_or(own, |scale| if own < 0. { scale } else { own * scale });
    board.number("ability_range_radius").unwrap_or(scaled)
}

/// What the hits of the `_attack` of a mode multiply the attack with. A run executes only a mode whose
/// slots receive no more than that.
fn attack_scale(
    log: &Log,
    m: &Member,
    modes: &[AssembledMode<'_>],
    index: usize,
    file: &Path,
) -> Result<Fp> {
    let mode = &modes[index];
    // Of the classes that a slot may hold, the heals read another key.
    let scales = mode.definition.attack.as_ref().is_some_and(|own| {
        let same = |mode: &&AssembledMode<'_>| mode.definition.attack.as_ref() == Some(own);
        own.class.ends_with("Attack") && modes.iter().filter(same).count() == 1
    });
    let mut scale = Ok(Fp::from(1));
    for (slot, parameters) in [("_combat", &mode.combat), ("_attack", &mode.attack)] {
        for p in parameters.iter().flat_map(|p| &p.received) {
            let fail = |rule| {
                let (unit, key, source) = (&m.character, &p.key, &p.source);
                let field = format!("{unit}._modes[{index}].{slot}[{key}] from {source}");
                Err(m.reject(log, file, &field, rule))
            };
            // Its selector and its ranges have the whole board.
            let search = SEARCHED.iter().any(|key| p.key.eq_ignore_ascii_case(key));
            if search && slot == "_attack" {
                continue;
            }
            let known = scales && slot == "_attack" && p.key.eq_ignore_ascii_case(ATK_SCALE);
            scale = scale.and(match p.value {
                _ if !known => {
                    let rule = "require only atk_scale, for an attack that no other mode has";
                    fail(Abilities(rule))
                }
                BlackboardValue::Number(n) if (0. ..2147483648.).contains(&n) => {
                    Ok(Fp::from_float(n))
                }
                _ => fail(Data("require a nonnegative number within FP range")),
            });
        }
    }
    scale
}

// Both interpolations round integer attributes before the addition.
fn attributes_at(m: &Member, row: &CharacterRow<'_>, battle_phases: &KeyFrames<i32>) -> Attributes {
    let a = interpolate(&row.frames, m.level);
    let a = row.favor.as_ref().map_or(a, |favor| {
        let (&trust, _, _) = bracket(battle_phases, m.favor);
        let delta = interpolate(favor, trust);
        std::array::from_fn(|slot| write(slot, a[slot] + delta[slot]))
    });
    add(a, &row.additions)
}

/// Whether a run executes `mode`, which what is at `path` puts its member in.
fn executes(log: &Log, combat: &Combat, mode: usize, path: &str, file: &Path) -> Result<()> {
    let refuse = |rule| log.refuse(file, format!("{path} mode {mode}"), rule);
    match combat.modes.get(mode).map(|mode| &mode.slots) {
        Some(Ok(_)) => Ok(()),
        Some(Err(refusal)) => {
            let rule = Abilities("require a mode that a run executes");
            refuse(rule);
            Err(log.report_all(refusal.0.failures().iter().cloned()))
        }
        None => Err(refuse(Data("require a mode of the operator"))),
    }
}

/// `cast` as the member casts it in a battle, with what is `beside` it: its attack is added to `combat`.
/// `reach` is what it asks a range for: its own one, or that of the member.
fn casting(
    Loader { log, prefabs, .. }: &Loader<'_>,
    m: &Member,
    cast: SkillCast,
    beside: Beside,
    reach: impl Fn(Option<&str>, f32) -> Result<RangeOptions>,
    combat: &mut Combat,
) -> Result<Casting> {
    // 2A518FC.
    let radius = beside.board.number("ability_range_radius").unwrap_or(-1.);
    match cast {
        SkillCast::Buff(config) => {
            let given = |data| AbilityBuff {
                data,
                board: Arc::clone(&beside.board),
            };
            let after = beside.after.map(given);
            let add = |combat: &mut Combat, attack| {
                // One in a group has none.
                let after = after.iter().cloned().collect();
                combat.abilities.push(no_attack(attack, after));
                AbilityId(combat.abilities.len() - 1)
            };
            let buffs: Arc<[_]> = [given(config.buff)].into();
            let lasts = beside.lasts;
            let mut strike = add(combat, Attack::Buffs { buffs, lasts });
            if let Some(own) = beside.mark {
                let targeting = Targeting {
                    board: Arc::clone(&beside.board),
                    purpose: OptionsData::DAMAGE,
                    range: reach(beside.range_id.as_deref(), radius)?,
                };
                let marks = beside.hits.into_iter().map(|hit| hit.buff);
                let buffs = marks.collect();
                let mark = add(combat, Attack::Mark { buffs });
                let selector = own.set_up(Arc::make_mut(&mut combat.searches));
                combat.abilities[mark.0].selects = Some((selector, Arc::new(targeting)));
                let children = [strike, mark];
                strike = add(
                    combat,
                    Attack::Group(AbilityGroup {
                        children: children.into(),
                        kind: Grouping::Parallel,
                    }),
                );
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
            let reach = (beside.board, reach(range_id.as_deref(), radius)?);
            let skill = (&*prefab, scale);
            prefabs.skill_attack(log, &m.character, skill, beside.hits, reach, combat)
        }
    }
}

/// What every member of a squad is made with.
pub(super) struct Loader<'a> {
    pub log: &'a Log,
    /// Its place in a failure of the squad itself.
    pub file: &'a Path,
    pub prefabs: &'a PrefabData,
    pub templates: Templates<'a>,
    ranges: &'a RangeTable,
    battle_phases: KeyFrames<i32>,
}

impl Loader<'_> {
    /// `m` in a battle, with every buff that it can give there.
    fn operator(&mut self, m: &Member, row: CharacterRow<'_>) -> Result<Operator> {
        let Self {
            log,
            file,
            prefabs: p,
            ..
        } = *self;
        let fail = |field: &str, rule| m.reject(log, file, field, rule);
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
            let rule = "require centurion, charger, corecaster, dollkeeper, duelist, fastshot, fearless, guardian, physician, protector or siegesniper";
            fail("profession", Skills(rule));
        }
        let profession = PROFESSIONS.iter().find(|(name, _)| *name == row.profession);
        let profession = profession
            .map(|&(_, bit)| bit)
            .ok_or_else(|| fail("profession", Data("require a ProfessionCategory")));
        if m.favor < 0 {
            fail("favor", Data("require nonnegative trust points"));
        }
        let a = attributes_at(m, &row, &self.battle_phases);
        for rate in HIT_RATES {
            if a[rate as usize] != 1. {
                fail(rate.row().field, Abilities(HIT_RATE_RULE));
            }
        }
        // Only a sum of additions gets here. A point of recovery still fits above any other number.
        if a[Attribute::MaxHp as usize] >= 2147483648. {
            fail("maxHp", Data("require binary32 within FP range"));
        }
        let own = row.range_id;
        let own = own.ok_or_else(|| fail("rangeId", Data("require a range key")));
        let ranges = self.ranges;
        let reach = |range: Option<&str>, radius| -> Result<RangeOptions> {
            let id = range.map_or(own, Ok)?;
            let known = ranges.get(id).is_some();
            known
                .then(|| RangeOptions {
                    id: Some(id.into()),
                    radius,
                })
                .ok_or_else(|| fail("rangeId", Data("require nonempty grids")))
        };
        let parts = row.prefabs;
        let (mut unit, beside) = Assembly::member(
            p,
            self.templates.buffs,
            m,
            row.parameters,
            parts.talent.as_ref(),
        );
        let unresolved = std::mem::take(&mut unit.unresolved);
        let resolved = match unresolved.is_empty() {
            true => Ok(()),
            false => Err(log.report_all(unresolved.into_iter())),
        };
        // Nothing more can be said of one without a prefab.
        p.graph(log, &m.character)?;
        // An operator has no radius of its own (2BCA1DC).
        let reaches = every(unit.modes.iter().map(|m| {
            let received = m.attack.iter().flat_map(|slot| &slot.received);
            let board = received.map(|entry| (entry.key.clone(), entry.value.clone()));
            let board: Blackboard = board.collect();
            let options = reach(m.range_id.as_deref(), mode_radius(-1., &board))?;
            Ok((Arc::new(board), options))
        }));
        let combat = reaches.and_then(|reaches| {
            p.combat(
                log,
                &m.character,
                true,
                |mode| reaches[mode].clone(),
                |log, mode, _: &_| attack_scale(log, m, &unit.modes, mode, file),
            )
        });
        let attacks = combat.as_ref().map_or(0, |combat| combat.abilities.len());
        let known = |id: &str| reach(Some(id), -1.).map(|_| ());
        let with = (&unit, &beside, &parts);
        let mut searches = combat.as_ref().map_or_else(
            |_| Searches::default(),
            |combat| Searches::clone(&combat.searches),
        );
        let talents = Talents::read(self, m, with, attacks, (&mut searches, &known));
        let modes = std::mem::take(&mut self.templates.modes);
        let mut combat = combat?;
        combat.searches = Arc::new(searches);
        for (place, mode) in &modes {
            executes(log, &combat, *mode, place, file)?;
        }
        let talents = talents?;
        let place = format!("squad[{}].default", m.card);
        executes(log, &combat, talents.default_mode, &place, file)?;
        combat.default_mode = talents.default_mode;
        let first = combat.abilities.len();
        combat.abilities.extend(talents.abilities);
        combat.commons = (first..combat.abilities.len()).map(AbilityId).collect();
        // Lerp 434E990 takes them from the lower frame, and ApplyDelta 434E7C4 none from the trust.
        let ((_, immunities), ..) = bracket(&row.frames, m.level);
        let mut panel = panel(a);
        let skill = unit.skill.map(|SkillConfig { sp, cast }| {
            let rate = Attribute::SpRecovery;
            panel.set(rate, rate.clamp(sp.rate()));
            let cast = casting(self, m, cast, beside, reach, &mut combat)?;
            Ok(Skill { config: sp, cast })
        });
        let skill = skill.transpose()?;
        resolved?;
        let attached = talents.attached.into();
        let abilities = combat.abilities.iter_mut();
        abilities.for_each(|ability| ability.attack.attach(&attached));
        let (buildable, occupies) = p.deployment(&m.character);
        Ok(Operator {
            member: m.clone(),
            panel,
            immunities: *immunities,
            combat,
            // BornState normalizes clip length by its own speed.
            born: Fp::from(1),
            skill,
            talents: talents.active,
            commons: talents.commons,
            own_trait: talents.own_trait,
            blocking: talents.blocking,
            class: p.class(&m.character),
            refund: p.refund(&m.character),
            tags: row.tags,
            profession: profession?,
            occupies,
            buildable,
        })
    }
}

/// One operator for each member of a squad, the templates of every buff that they can give, the buffs of the
/// breaks that they can bring about, and the ranges.
type Squad = (
    Vec<Result<Operator>>,
    BTreeMap<String, BuffTemplate>,
    BTreeMap<String, Arc<BuffData>>,
    RangeTable,
);

/// Reads the rows of the `members`, collects what they name, and makes each of them.
fn squad(
    log: &Log,
    data: &GameData,
    prefabs: &PrefabData,
    members: &[Member],
    file: &Path,
) -> Result<Squad> {
    if members.is_empty() {
        return Ok(Default::default());
    }
    let rows = members.iter().enumerate().map(|(i, m)| {
        let same = |other: &Member| other.card == m.card || other.character == m.character;
        if m.card == 0 || i >= 12 || members[..i].iter().any(same) {
            let rule = "require at most 12 distinct operators with unique nonzero cards";
            return (m, Err(log.refuse(file, "squad", Data(rule))));
        }
        (m, data.members.member(log, m, file))
    });
    let rows: Vec<_> = rows.collect();
    let known = rows
        .iter()
        .filter_map(|(m, row)| Some((m, row.as_ref().ok()?)));
    let requests =
        known.flat_map(|(m, row)| prefabs.requests(&m.character, &row.parameters, &row.prefabs));
    let raw = collect::templates(log, data, requests);
    let table = log.json(&data.root.join("excel/range_table.json"));
    let favor_file = data.root.join("excel/favor_table.json");
    let favor = log.json(&favor_file);
    let phase = |data: Field<'_>| data.object()?.get("battlePhase")?.int();
    let battle_phases = favor.and_then(|favor| {
        let mut favor = Field::root(log, &favor_file, &favor).object()?;
        keyframes(&favor.get("favorFrames")?, phase)
    });
    let (raw, ranges) = (raw?, ranges(&table?));
    let mut loader = Loader {
        log,
        file,
        prefabs,
        templates: Templates::new(NODES, &raw, (&data.buffs, &data.breaks), &data.root),
        ranges: &ranges,
        battle_phases: battle_phases?,
    };
    let operators = rows.into_iter();
    let operators = operators.map(|(m, row)| loader.operator(m, row?));
    let operators = operators.collect();
    let Templates { read, breaks, .. } = loader.templates;
    Ok((operators, read, breaks, ranges))
}

/// The command of `op`. Without its operator or the stage, only what does not need them is judged.
fn request(
    log: &Log,
    op: &Operation,
    operator: Result<&Operator>,
    stage: Result<(&Stage, &Value)>,
    file: &Path,
) -> Result<Command> {
    let reject = |field: &str, rule| log.refuse(file, format!("operation.{field}"), rule);
    let tile = op.tile;
    let inside = |stage: &Stage| stage.map.contains(tile) && op.direction <= 3;
    let placed = stage.and_then(|(stage, map)| {
        let rule = Data("require a map tile and direction 0..3");
        let place = inside(stage).then_some((stage, map));
        place.ok_or_else(|| reject("tile/direction", rule))
    });
    match op.op {
        0 => {
            let (stage, map) = placed?;
            let cell = &map["map"][stage.map.height - 1 - tile.row as usize][tile.col as usize];
            let tiles = &map["tiles"][cell.as_u64().unwrap() as usize];
            let build = option(log, file, tiles, "buildableType").int();
            let height = option(log, file, tiles, "heightType");
            let ground = height.int().and_then(|value| match value {
                0 => Ok(true),
                1 => Ok(false),
                _ => Err(height.reject(Levels("require ground (0) or highland (1)"))),
            });
            if build? & operator?.buildable == 0 {
                let rule = Data("require a tile that the operator's buildableType allows");
                return Err(reject("tile", rule));
            }
            Ok(Command::Spawn {
                ground: ground?,
                tile,
                direction: op.direction,
            })
        }
        1 => placed.map(|_| Command::Withdraw),
        2 => {
            let manual = match &operator?.skill {
                Some(Skill { cast, .. }) => match cast {
                    Casting::Buff { automatic, .. } => !automatic,
                    Casting::Attack(_) => false,
                    Casting::Strike { .. } => true,
                },
                None => false,
            };
            if !manual {
                let rule = Data("require a member with a manual skill for SKILL (2)");
                return Err(reject("op", rule));
            }
            placed.map(|_| Command::Skill)
        }
        _ => Err(reject(
            "op",
            Data("require SPAWN (0), WITHDRAW (1) or SKILL (2)"),
        )),
    }
}

/// The height of the highland of a level, which only an operator there needs.
fn highland(log: &Log, data: &GameData, level_id: &str) -> Result<f32> {
    let path = data.root.join("map_camera_views/summary.json");
    let summary = log.json(&path)?;
    let highland = Field {
        path: format!("{level_id}._debug.highlandHeight"),
        ..Field::root(log, &path, &summary[level_id]["_debug"]["highlandHeight"])
    };
    let height = highland.float()?;
    highland.check(height >= 0., Data("require nonnegative highland height"));
    Ok(height)
}

/// The enemies of a `stage`. Without operators none of them has anyone to fight.
fn enemies(log: &Log, stage: &Stage, prefabs: &PrefabData, fight: bool) -> Result<Vec<EnemySpec>> {
    every(stage.enemies.iter().map(|(key, (enemy, prefab))| {
        let panel = panel(enemy.attributes);
        let combat = fight.then(|| {
            let time = attack_time(|own| panel.get(own));
            let admit = |log: &Log, _, mode: &Loaded| prefabs.check_end(log, key, mode, time);
            // 2B7F2F4. A radius of 0 is one. No layer has a board.
            let own = enemy.range_radius.unwrap_or(-1.);
            let board = Arc::new(Blackboard::default());
            let options = |_| {
                let radius = mode_radius(own, &board);
                (Arc::clone(&board), RangeOptions { id: None, radius })
            };
            prefabs.combat(log, key, false, options, admit)
        });
        let volume = enemy.block_volume.filter(|&v| v >= 0);
        let die = (fight && prefab.specific_dead).then(|| prefabs.die_time(log, key));
        Ok(EnemySpec {
            class: Arc::clone(&prefab.class),
            side: prefab.side,
            panel,
            volume: volume.unwrap_or(prefab.volume),
            combat: combat.transpose()?,
            die: die.transpose()?.flatten(),
        })
    }))
}

impl Run {
    pub fn load(
        data: &GameData,
        id: &str,
        prefabs: &PrefabData,
        input: &Input,
    ) -> std::result::Result<Self, LoadError> {
        Log::load(|log| Self::read(log, data, id, prefabs, input))
    }

    fn read(
        log: &Log,
        data: &GameData,
        id: &str,
        prefabs: &PrefabData,
        input: &Input,
    ) -> Result<Self> {
        let (file, value, level_id) = data.read_level(log, id)?;
        let stage = Stage::parse(log, data, id, prefabs, &file, &value);
        let options = |name| option(log, &file, &value["options"], name);
        let initial = options("initialCost").int();
        let cap = options("maxCost");
        let cap = cap.int().inspect(|&most| {
            let rule = Data("require nonnegative cost cap");
            if most < 0 {
                log.refuse(&file, "options.maxCost", rule);
            }
        });
        let limit = options("characterLimit").int();
        let period = options("costIncreaseTime").float();
        let squad = squad(log, data, prefabs, &input.squad, &file);
        let level = stage.as_ref().map_err(|&e| e);
        let enemies = level.and_then(|s| enemies(log, s, prefabs, !input.squad.is_empty()));
        let mut timed = Ok(());
        let operations = input.operations.iter().map(|op| {
            let refuse = |field, rule| log.refuse(&file, field, Data(rule));
            let index = input.squad.iter().position(|m| m.card == op.card);
            let index = index.ok_or_else(|| refuse("operation.card", "require a squad card"));
            let stamp = f32::from_bits(op.stamp);
            if !(0.0..2147483648.).contains(&stamp) {
                let rule = "require nonnegative FP-representable f32 times";
                timed = Err(refuse("operation.stamp", rule));
            }
            let operator = index.and_then(|index| {
                let (operators, ..) = squad.as_ref().map_err(|&e| e)?;
                operators[index].as_ref().map_err(|&e| e)
            });
            let level = level.map(|stage| (stage, &value["mapData"]));
            Ok(Request {
                stamp,
                command: request(log, op, operator, level, &file)?,
                index: index?,
            })
        });
        let operations: Vec<Result<Request>> = operations.collect();
        let used = |m: &Member| input.operations.iter().any(|op| op.card == m.card);
        if !input.squad.iter().all(used) {
            let rule = "unreferenced member: require at least one operation per supplied card";
            log.refuse(&file, "squad", Cards(rule));
        }
        let high = |r: &Request| matches!(r.command, Command::Spawn { ground: false, .. });
        let highland = match operations.iter().flatten().any(high) {
            true => highland(log, data, &level_id)?,
            false => 0.,
        };
        let (squad, templates, breaks, ranges) = squad?;
        let mut operations = operations.into_iter().collect::<Result<Vec<_>>>()?;
        timed?;
        // ReplayController..ctor 270B604, by the time alone (27D723C).
        legacy_sort(&mut operations, |a, b| {
            let order = a.stamp.partial_cmp(&b.stamp);
            order.expect("a request has a finite time")
        });
        Ok(Self {
            highland,
            stage: stage?,
            initial: initial?,
            cap: cap?,
            limit: limit?.clamp(0, 99) as usize,
            period: Fp::from_float(period?),
            enemies: enemies?,
            squad: squad.into_iter().collect::<Result<_>>()?,
            templates,
            breaks,
            ranges,
            operations,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2BCA688-748, for the radius 1.8 of enemy_1011_wizard and for a unit without one.
    #[test]
    fn the_board_of_an_attack_changes_the_radius_of_its_mode() {
        let radius = |own, entries: &[(&str, f32)]| {
            let entries = entries.iter();
            let entries = entries.map(|&(key, v)| (key.to_owned(), BlackboardValue::Number(v)));
            mode_radius(own, &entries.collect())
        };
        let (scale, whole) = (("range_scale", 2.), ("ability_range_radius", 4.));
        assert_eq!([1.8, 0., -1.].map(|own| radius(own, &[])), [1.8, 0., -1.]);
        assert_eq!(
            [1.8, 0., -1.].map(|own| radius(own, &[scale])),
            [3.6, 0., 2.]
        );
        assert_eq!(
            [1.8, 0., -1.].map(|own| radius(own, &[scale, whole])),
            [4.; 3]
        );
    }
}
