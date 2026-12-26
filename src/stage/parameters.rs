use super::{GameData, Member};
use crate::engine::{Attribute, Blackboard, BlackboardValue, Fp, Panel};
use crate::entity::{ATTRIBUTES, AttributeRow, COMBOS, Change, FLAGS, IMMUNITIES, Masks};
use crate::math::round_int;
use crate::read::Fields;
use crate::read::Rule::{self, Data, Skills};
use crate::read::{Field, Log, Object, Reported, Result, Unused, every};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const CHARACTERS: &str = "excel/character_table.json";
const SKILLS: &str = "excel/skill_table.json";
const MODULES: &str = "excel/uniequip_table.json";
const MODULE_LEVELS: &str = "excel/battle_equip_table.json";

/// What a squad member does not bring into a battle (`_ConvertInternal` 2BD83AC), and its two names.
const CHARACTER_SHOWN: &[&str] = &[
    "name",
    "appellation",
    "description",
    "sortIndex",
    "spTargetType",
    "spTargetId",
    "canUseGeneralPotentialItem",
    "canUseActivityPotentialItem",
    "potentialItemId",
    "activityPotentialItemId",
    "classicPotentialItemId",
    // Those of `mainPower` count.
    "nationId",
    "groupId",
    "teamId",
    "displayNumber",
    "displayTokenDict",
    "tagList",
    "itemUsage",
    "itemDesc",
    "itemObtainApproach",
    "isNotObtainable",
    "isSpChar",
    "allSkillLvlup",
];
const MODULE_SHOWN: &[&str] = &[
    "uniEquipId",
    "uniEquipName",
    "uniEquipIcon",
    "uniEquipDesc",
    "typeIcon",
    "typeName1",
    "typeName2",
    "equipShiningColor",
    "showEvolvePhase",
    "showLevel",
    "missionList",
    "unlockFavors",
    "itemCost",
    "type",
    "uniEquipGetTime",
    "uniEquipShowEnd",
    "charEquipOrder",
    "hasUnlockMission",
    "isSpecialEquip",
    "charColor",
    "specialEquipDesc",
    "specialEquipColor",
    // Whose it is, if `tmplId` does not say it.
    "charId",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyLayer {
    /// The enemy database entry of this level.
    Database(i32),
    /// `overwrittenData` of the stage reference.
    Stage,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Master {
        id: String,
        level: i32,
    },
    Skill {
        id: String,
        level: i32,
    },
    /// Indices into `talents[]` and its `candidates[]`.
    Talent {
        character: String,
        talent: usize,
        candidate: usize,
    },
    Trait {
        character: String,
        candidate: usize,
    },
    /// Indices into `phases[]` of the module, its `parts[]` and the `candidates[]` of the part.
    Module {
        module: String,
        phase: usize,
        part: usize,
        /// Whether the candidate is one of the trait bundle and not of the talent bundle.
        of_trait: bool,
        candidate: usize,
    },
    /// `layers` assigned the entries, in order; a later layer wins per key.
    EnemyTalent {
        enemy: String,
        layers: Vec<EnemyLayer>,
    },
    EnemySkill {
        enemy: String,
        skill: String,
        layers: Vec<EnemyLayer>,
    },
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Master { id, level } => write!(f, "{id} level {level} talentData"),
            Self::Skill { id, level } => write!(f, "{id} level {level}"),
            Self::Talent {
                character,
                talent,
                candidate,
            } => write!(f, "{character}.talents[{talent}].candidates[{candidate}]"),
            Self::Trait {
                character,
                candidate,
            } => write!(f, "{character}.trait.candidates[{candidate}]"),
            Self::Module {
                module,
                phase,
                part,
                of_trait,
                candidate,
            } => {
                let bundle = match of_trait {
                    true => "overrideTraitDataBundle",
                    false => "addOrOverrideTalentDataBundle",
                };
                write!(
                    f,
                    "{module}.phases[{phase}].parts[{part}].{bundle}.candidates[{candidate}]"
                )
            }
            Self::EnemyTalent { enemy, layers } => {
                write!(f, "{enemy}.talentBlackboard {layers:?}")
            }
            Self::EnemySkill {
                enemy,
                skill,
                layers,
            } => write!(f, "{enemy}.skills[{skill}] {layers:?}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub source: Source,
    pub blackboard: Blackboard,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemberParameters {
    pub skill: Option<SkillParameters>,
    /// The selected candidate of each talent with one unlocked, in table order. Those of the module
    /// come last; each removes the character's own with the same prefab key.
    pub talents: Vec<CandidateParameters>,
    /// With a prefab key it is a talent. Without one its board only goes to the character's
    /// `_traitAbility`, and to nothing if that is null (2B6D520).
    pub trait_candidate: Option<CandidateParameters>,
}

impl MemberParameters {
    pub(super) fn boards(&self) -> impl Iterator<Item = &Blackboard> {
        let skill = self.skill.iter().map(|skill| &skill.board);
        let parts = self.talents.iter().chain(&self.trait_candidate);
        let boards = skill.chain(parts.map(|part| &part.board));
        boards.map(|board| &board.blackboard)
    }
}

/// The module parts of a member that bring a prefab.
#[derive(Default)]
pub(super) struct PartPrefabs {
    /// It stands in for the `_traitAbility` (2B6DD38).
    pub trait_ability: Option<PartPrefab>,
    /// It adds a talent (2FDBF7C).
    pub talents: Vec<PartPrefab>,
}

/// A module part that brings a prefab.
pub(super) struct PartPrefab {
    /// Where the level table has `key`.
    pub file: PathBuf,
    pub path: String,
    /// `resKey`.
    pub key: String,
    pub original: String,
    pub modes: Vec<i32>,
    candidate: usize,
}

/// What starts a skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillType {
    Passive,
    /// Cast by an operation: BasicSkill.IsTriggerable (2A541AC) requires it, while CastSkill
    /// (2A53534) and NextAttackOrCombatSkill (2A6F26C) cast themselves only under `Auto`.
    Manual,
    Auto,
}

/// SpData of a skill level.
#[derive(Clone, Debug, PartialEq)]
pub struct SpData {
    /// SpType: bits for time (1), attacks (2) and damage taken (4); 8 is never read.
    pub sp_type: i32,
    /// The number of charges that the skill can hold.
    pub max_charge_time: i32,
    pub cost: i32,
    pub initial: i32,
    pub increment: f32,
}

impl SpData {
    fn read(field: Field<'_>) -> Result<Self> {
        let mut o = field.object()?;
        let (sp_type, max_charge_time) = (o.int("spType"), o.int("maxChargeTime"));
        let (cost, initial) = (o.int("spCost"), o.int("initSp"));
        let increment = o.get("increment").and_then(|f| fp_value(&f));
        o.ignore(Unused::Battle, &["levelUpCost"]);
        o.close();
        Ok(Self {
            sp_type: sp_type?,
            max_charge_time: max_charge_time?,
            cost: cost?,
            initial: initial?,
            increment: increment?,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillParameters {
    /// Position in the character's skills.
    pub index: i32,
    pub skill_type: SkillType,
    /// The skill's own prefab: `overridePrefabKey`, else the level's `prefabId` (452CCE8).
    pub prefab_key: Option<String>,
    pub duration: f32,
    /// SkillDurationType: 1 counts ammunition.
    pub duration_type: i32,
    pub sp: SpData,
    /// `None` keeps the owner's range.
    pub range_id: Option<String>,
    pub board: Board,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CandidateParameters {
    pub prefab_key: Option<String>,
    pub range_id: Option<String>,
    pub board: Board,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnemyParameters {
    /// The last defined `prefabKey`, else the enemy id.
    pub prefab_key: String,
    /// Its layers are empty when no layer has entries.
    pub talent: Board,
    pub skills: Vec<EnemySkill>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnemySkill {
    pub prefab_key: String,
    /// The last layer that lists the skill sets every field except the merged board.
    pub layer: EnemyLayer,
    pub priority: i32,
    pub cooldown: f32,
    pub init_cooldown: f32,
    pub sp_cost: i32,
    pub board: Option<Board>,
}

/// AttributesData, by the number of the AttributeType.
pub(super) type Attributes = [f32; Panel::LEN];

/// The attributes that data have. Entity.Init 27BCC18 replaces that of the recovery of SP with the increment
/// of the SpData, which is 1 without a skill.
fn attribute_fields() -> impl Iterator<Item = (usize, &'static AttributeRow)> {
    let rows = ATTRIBUTES.iter();
    let rows = rows.filter(|row| row.attribute != Attribute::SpRecovery);
    rows.map(|row| (row.attribute as usize, row))
}

/// Those of them that every row of a character or an enemy lists. That of a character also has its
/// MaxDeckStackCnt. The constructor of AttributesData gives the others.
const LISTED: [Attribute; 15] = [
    Attribute::MaxHp,
    Attribute::Atk,
    Attribute::Def,
    Attribute::Res,
    Attribute::Cost,
    Attribute::BlockCnt,
    Attribute::MoveSpeed,
    Attribute::AttackSpeed,
    Attribute::BaseAttackTime,
    Attribute::HpRecovery,
    Attribute::MaxDeployCount,
    Attribute::RespawnTime,
    Attribute::MassLevel,
    Attribute::BaseForceLevel,
    Attribute::TauntLevel,
];
/// Those that every entry of the enemy database lists beside them.
const LISTED_OF_ENEMIES: [Attribute; 5] = [
    Attribute::EpDamageResistance,
    Attribute::EpResistance,
    Attribute::HitratePhysical,
    Attribute::HitrateMagical,
    Attribute::EpBreakRecoverSpeed,
];

/// AttributesData constructor (434EC74).
fn constructed() -> Attributes {
    let mut a = [0.; Panel::LEN];
    for (attribute, value) in [
        (Attribute::MaxHp, 100.),
        (Attribute::Cost, 1.),
        (Attribute::BlockCnt, 1.),
        (Attribute::MoveSpeed, 1.),
        (Attribute::AttackSpeed, 100.),
        (Attribute::BaseAttackTime, 1.),
        (Attribute::SpRecovery, 1.),
        (Attribute::MaxDeployCount, 1.),
        (Attribute::RespawnTime, 60.),
        (Attribute::OneMinusStatusResistance, 1.),
        (Attribute::MaxEp, 1000.),
        (Attribute::SpRecoverRatio, 1.),
        (Attribute::HitratePhysical, 1.),
        (Attribute::HitrateMagical, 1.),
        (Attribute::EpBreakRecoverSpeed, 1.),
        (Attribute::SlowDown, 1.),
        (Attribute::BlockRadiusScale, 1.),
    ] {
        a[attribute as usize] = value;
    }
    a
}

#[derive(Default)]
pub(super) struct Additions {
    ranks: Vec<Change>,
    module: Vec<(Attribute, Fp)>,
    immunities: Masks,
}

/// AttributesCalculator 3B34D30, 3B35F10: equipment comes after the four potential terms.
pub(super) fn add(mut a: Attributes, additions: &Additions) -> Attributes {
    let mut terms = BTreeMap::new();
    for change in &additions.ranks {
        change.load(&mut terms, &Blackboard::default(), 1, None);
    }
    let mut values = a.map(Fp::from_float);
    for (attr, t) in terms {
        let n = &mut values[attr as usize];
        let factor = (Fp::from(1) + t.multiplier).max(Fp::from(0));
        *n = ((*n + t.addition) * factor + t.final_addition) * t.final_scaler;
    }
    for &(attr, delta) in &additions.module {
        let n = &mut values[attr as usize];
        *n = *n + delta;
    }
    for (i, n) in values.into_iter().enumerate() {
        a[i] = write(i, n.as_float());
    }
    a
}

/// The value an attribute stores; integer attributes round.
pub(super) fn write(slot: usize, v: f32) -> f32 {
    let row = ATTRIBUTES.iter().find(|row| row.attribute as usize == slot);
    match row {
        Some(row) if row.whole => round_int(v) as f32,
        _ => v,
    }
}

pub(super) fn fp_value(f: &Field<'_>) -> Result<f32> {
    let n = f.float()?;
    let rule = Data("require binary32 within FP range");
    f.require(n.abs() < 2147483648., rule)?;
    Ok(n)
}

/// Keyframes by level: nonempty, levels strictly increasing.
pub(super) type KeyFrames<T> = Vec<(i32, T)>;

pub(super) fn keyframes<'a, T>(
    f: &Field<'a>,
    read: impl Fn(Field<'a>) -> Result<T>,
) -> Result<KeyFrames<T>> {
    let mut last = None;
    let frames = f.indexed()?.map(|row| {
        let mut row = row.object()?;
        let level = row.get("level").and_then(|level| {
            let n = level.int()?;
            let rule = Data("require strictly increasing keyframe levels");
            level.check(last.is_none_or(|last| last < n), rule);
            last = Some(n);
            Ok(n)
        });
        let data = row.get("data").and_then(&read);
        row.close();
        Ok((level?, data?))
    });
    let frames = every(frames)?;
    f.require(!frames.is_empty(), Data("require nonempty keyframes"))?;
    Ok(frames)
}

/// What the fields of [`IMMUNITIES`] that are true make a unit immune to for good.
fn immune(has: impl Fn(usize) -> bool) -> Masks {
    let mut own = Masks::default();
    for (at, (_, masks)) in IMMUNITIES.iter().enumerate() {
        if has(at) {
            own.immunes |= masks.immunes;
            own.combo_immunes |= masks.combo_immunes;
        }
    }
    own
}

/// What a character has at a level.
pub(super) type Frame = (Attributes, Masks);

/// `absent` stands for the members from epDamageResistance on, which no character row lists.
fn frame(data: Field<'_>, absent: Attributes) -> Result<Frame> {
    let mut data = data.object()?;
    let mut a = absent;
    let values = every(attribute_fields().map(|(slot, row)| {
        let own = row.attribute;
        let listed = LISTED.contains(&own) || own == Attribute::MaxDeckStackCnt;
        let value = data.member(row.field, listed)?;
        Ok((slot, value.map(|value| fp_value(&value)).transpose()?))
    }));
    let immunities = every(IMMUNITIES.iter().map(|(name, _)| data.bool(name)));
    // Entity.Init replaces the first (27BCC18), and only an enemy reads the other (2B86924).
    data.ignore(Unused::Native, &["spRecoveryPerSec", "blockVolume"]);
    data.close();
    for (slot, value) in values? {
        a[slot] = value.unwrap_or(a[slot]);
    }
    let immunities = immunities?;
    Ok((a, immune(|at| immunities[at])))
}

/// The row of a member's character at the member's phase.
pub(super) struct CharacterRow<'a> {
    pub token_key: Option<String>,
    pub sub_profession: &'a str,
    pub(super) profession: &'a str,
    pub(super) range_id: Option<&'a str>,
    pub(super) frames: KeyFrames<Frame>,
    pub(super) favor: Option<KeyFrames<Frame>>,
    /// Of the potential ranks and the module.
    pub(super) additions: Additions,
    pub(super) parameters: MemberParameters,
    pub(super) prefabs: PartPrefabs,
    /// What BattleCharacterData.CheckGroupTag 2BEC93C compares with: the nation, group and team, also
    /// those of `subPower`.
    pub(super) tags: Vec<String>,
}

/// What a module gives its member at one level.
#[derive(Default)]
struct ModuleLevel {
    additions: Vec<(Attribute, Fp)>,
    talents: Vec<Selection>,
    trait_candidate: Option<CandidateParameters>,
    prefabs: PartPrefabs,
}

/// Supplied by slot conversion, not inferred from a character or stage name.
#[derive(Clone, Copy, Default)]
pub(super) struct Conversion<'a> {
    pub masters: &'a [(&'a str, i32)],
    pub skill: Option<&'a Blackboard>,
    pub talents: &'a [(&'a str, Blackboard)],
    pub game_tag: Option<&'a str>,
    pub map_tags: &'a [&'a str],
    pub token: bool,
}
impl Conversion<'_> {
    pub(super) fn accepts(&self, token: bool, game: Option<&str>, map: Option<&str>) -> bool {
        token == self.token
            && game.is_none_or(|s| s.is_empty() || Some(s) == self.game_tag)
            && map.is_none_or(|s| s.is_empty() || self.map_tags.contains(&s))
    }
    fn override_boards(&self, parameters: &mut MemberParameters) {
        if let (Some(row), Some(board)) = (&mut parameters.skill, self.skill) {
            row.board.blackboard.assign(board);
        }
        for row in &mut parameters.talents {
            for (key, board) in self.talents {
                if row.prefab_key.as_deref() == Some(*key) {
                    row.board.blackboard.assign(board);
                }
            }
        }
    }
}

/// The tables that describe squad members.
pub(super) struct MemberTables {
    pub(super) character_file: PathBuf,
    characters: Value,
    skill_file: PathBuf,
    skills: Value,
    module_file: PathBuf,
    modules: Value,
    module_level_file: PathBuf,
    module_levels: Value,
}

impl MemberTables {
    pub(super) fn open(log: &Log, data_root: &Path) -> Result<Self> {
        let character_file = data_root.join(CHARACTERS);
        let skill_file = data_root.join(SKILLS);
        let module_file = data_root.join(MODULES);
        let module_level_file = data_root.join(MODULE_LEVELS);
        let characters = log.json(&character_file);
        let skills = log.json(&skill_file);
        let modules = log.json(&module_file);
        let module_levels = log.json(&module_level_file);
        Ok(Self {
            characters: characters?,
            skills: skills?,
            modules: modules?,
            module_levels: module_levels?,
            character_file,
            skill_file,
            module_file,
            module_level_file,
        })
    }

    /// `file` names the input that lists the member.
    pub(super) fn convert<'a>(
        &'a self,
        log: &'a Log,
        m: &Member,
        file: &Path,
        options: Conversion<'_>,
    ) -> Result<CharacterRow<'a>> {
        let fail = |field, rule| m.reject(log, file, field, Data(rule));
        let value = self.characters.get(&m.character);
        let value = value.ok_or_else(|| fail("character", "require a character_table id"))?;
        let mut row = Field {
            path: m.character.clone(),
            ..Field::root(log, &self.character_file, value)
        }
        .object()?;
        if row
            .int("maxPotentialLevel")
            .is_ok_and(|max| i64::from(m.potential) > i64::from(max))
        {
            fail("potential", "require 0 through maxPotentialLevel");
        }
        let phase = row.get("phases").and_then(|phases| {
            let phase = phases.indexed()?.nth(m.phase);
            phase
                .ok_or_else(|| fail("phase", "require an existing evolution phase"))?
                .object()
        });
        let phase = phase.map(|mut phase| {
            let level = phase.int("maxLevel").and_then(|max| {
                let known = (1..=max).contains(&m.level).then_some(());
                known.ok_or_else(|| fail("level", "require 1 through phase maxLevel"))
            });
            (phase, level)
        });
        // Without a phase and a level nothing says what the member has unlocked.
        let placed = phase.as_ref().map_err(|&e| e).and_then(|(_, level)| *level);
        let skill = self.select(log, m, &mut row, placed, file);
        let additions = row
            .get("potentialRanks")
            .and_then(|ranks| rank_additions(&ranks, m));
        let module = self.module(log, m, placed, file, &options);
        let bundle = |bundle: Field<'_>, source: &dyn Fn(usize) -> Source| {
            placed?;
            selected(bundle.object()?, m, source)
        };
        let talents = row.get("talents").and_then(|list| {
            if list.value.is_null() {
                return Ok(Vec::new());
            }
            every(list.indexed()?.enumerate().map(|(talent, row)| {
                bundle(row, &|candidate| Source::Talent {
                    character: m.character.clone(),
                    talent,
                    candidate,
                })
            }))
        });
        let own_trait = row.get("trait").and_then(|row| {
            // 2BD95B0.
            let replaced = matches!(&module, Ok(module) if module.trait_candidate.is_some());
            if replaced || row.value.is_null() {
                return Ok(None);
            }
            bundle(row, &|candidate| Source::Trait {
                character: m.character.clone(),
                candidate,
            })
        });
        let mut tags = Vec::new();
        let mut add = |power: &mut Object<'_>| {
            for name in ["nationId", "groupId", "teamId"] {
                let tag = power.get(name).and_then(|tag| tag.nullable_string());
                let tag = tag.ok().flatten().filter(|tag| !tag.is_empty());
                tags.extend(tag.map(str::to_owned));
            }
        };
        let main = row.get("mainPower").and_then(Field::object);
        let others = row.optional("subPower");
        let others = others.filter(|others| !others.value.is_null());
        let others = others.and_then(|others| others.indexed().ok());
        let others = others.into_iter().flatten().map(Field::object);
        let powers = main.into_iter().map(Ok).chain(others);
        for mut power in powers.flatten() {
            add(&mut power);
            power.close();
        }
        let profession = row.string("profession");
        let sub_profession = row.string("subProfessionId")?;
        let favor = row.get("favorKeyFrames").and_then(|favor| {
            if favor.value.is_null() {
                return Ok(None);
            }
            let read = |data| frame(data, [0.; Panel::LEN]);
            keyframes(&favor, read).map(Some)
        });
        row.leave(&["skills"]); // Read with the skill that the member brings.
        row.ignore(Unused::Battle, CHARACTER_SHOWN);
        // The validators and card filters that ask for them (2B4B988, 2B4BA34, 31CFAF4, 31CBDC0).
        row.ignore(Unused::P6, &["position", "rarity"]);
        row.close();
        let own = phase.map(|(mut phase, _)| {
            let range = phase.get("rangeId").and_then(|id| id.nullable_string());
            let frames = phase
                .get("attributesKeyFrames")
                .and_then(|frames| keyframes(&frames, |data| frame(data, constructed())));
            // 2BD9068.
            let own =
                |key: Option<&str>| key.is_none_or(|key| key.is_empty() || key == m.character);
            let rule = Skills("require the prefab with the ID of the character");
            phase.verify("characterPrefabKey", Field::nullable_string, own, rule);
            phase.ignore(Unused::Battle, &["evolveCost"]);
            phase.close();
            (range, frames)
        });
        placed?;
        let (range_id, frames) = own?;
        let (mut additions, mut module) = (additions?, module?);
        additions.module = module.additions;
        let mut frames = frames?;
        for (_, (_, masks)) in &mut frames {
            masks.immunes |= additions.immunities.immunes;
            masks.combo_immunes |= additions.immunities.combo_immunes;
        }
        let mut talents: Vec<_> = talents?.into_iter().flatten().collect();
        // 2BD96D8-9720; a new key only adds a talent, whatever its `talentIndex`.
        let replaced = |own: &Selection| {
            module
                .talents
                .iter()
                .any(|c| c.data.prefab_key == own.data.prefab_key)
        };
        let overridden: Vec<_> = module
            .prefabs
            .talents
            .iter()
            .filter(|part| {
                talents
                    .iter()
                    .any(|c| c.data.prefab_key.as_ref() == Some(&part.original))
            })
            .map(|part| part.candidate)
            .collect();
        talents.retain(|own| !replaced(own));
        for i in overridden {
            if let Some(key) = &mut module.talents[i].data.prefab_key {
                key.push_str("_override");
            }
        }
        if !options.masters.is_empty() {
            let path = self.character_file.with_file_name("char_master_table.json");
            let table = log.json(&path)?;
            for &(id, level) in options.masters {
                // TryGetCharMaster failure branches to the same exception as an empty id (2BD9BCC).
                let missing = || {
                    fail(
                        "masterInfos",
                        "require a nonempty masterId and an exact candidate level in char_master_table",
                    )
                };
                let data = table
                    .get(id)
                    .filter(|_| !id.is_empty())
                    .ok_or_else(missing)?;
                let mut found = false;
                let mut master = Field {
                    path: id.to_owned(),
                    ..Field::root(log, &path, data)
                }
                .object()?;
                for candidate in master.get("candidates")?.indexed()? {
                    let mut row = candidate.object()?;
                    if row.string("masterId")? == id && row.int("level")? == level {
                        found = true;
                        talents.push(Selection::read(
                            row.get("talentData")?,
                            Source::Master {
                                id: id.to_owned(),
                                level,
                            },
                        )?);
                        row.close();
                        break;
                    }
                }
                master.close();
                if !found {
                    return Err(missing());
                }
            }
        }
        talents.extend(module.talents);
        let (skill, override_key) = skill?;
        // 2BD9B54–94: the last nonempty key survives, unless the skill slot specifies one.
        let token_key =
            override_key.or_else(|| talents.iter_mut().rev().find_map(|t| t.token.take()));
        let mut parameters = MemberParameters {
            skill,
            talents: talents.into_iter().map(|t| t.data).collect(),
            trait_candidate: module.trait_candidate.or(own_trait?.map(|t| t.data)),
        };
        options.override_boards(&mut parameters);
        Ok(CharacterRow {
            token_key,
            sub_profession,
            profession: profession?,
            range_id: range_id?,
            frames,
            favor: favor?,
            additions,
            parameters,
            prefabs: module.prefabs,
            tags,
        })
    }

    /// A replay with a module that the player does not have is refused before it starts (4635A28).
    /// The conversion of the squad itself refuses nothing: it takes the module of any character, and
    /// before the unlock it gives the attributes and logs an error (2BD8920, 2BD8CB0). None of that
    /// is a squad that a player can have, so all of it is an error here.
    fn module(
        &self,
        log: &Log,
        m: &Member,
        placed: Result<()>,
        file: &Path,
        options: &Conversion<'_>,
    ) -> Result<ModuleLevel> {
        let Some(module) = &m.module else {
            return Ok(ModuleLevel::default());
        };
        let fail = |field, rule| m.reject(log, file, field, Data(rule));
        let value = self.modules["equipDict"].get(&module.id);
        let value = value.ok_or_else(|| fail("module.id", "require a uniequip_table id"))?;
        let mut row = Field {
            path: module.id.clone(),
            ..Field::root(log, &self.module_file, value)
        }
        .object()?;
        let owner = row.get("tmplId").and_then(|id| id.nullable_string());
        let owner = owner.and_then(|id| id.map_or_else(|| row.string("charId"), Ok));
        if !options.token && owner.is_ok_and(|owner| owner != m.character) {
            return Err(fail("module.id", "require a module of the member"));
        }
        let mut unlock = |name| row.get(name).and_then(|f| nonnegative(&f));
        let unlocks = (unlock("unlockEvolvePhase"), unlock("unlockLevel"));
        if let (Ok(phase), Ok(level), Ok(())) = (unlocks.0, unlocks.1, placed) {
            if m.position() < (phase, level) {
                let rule = "require a module that the phase and level of the member unlock";
                fail("module.id", rule);
            }
        }
        row.ignore(Unused::Battle, MODULE_SHOWN);
        row.close();
        // The badge that every operator has is in no level table and gives nothing (2FD8D88).
        let Some(value) = self.module_levels.get(&module.id) else {
            if module.level == 1 {
                return Ok(ModuleLevel::default());
            }
            let rule = "require 1 for a module without levels";
            return Err(fail("module.level", rule));
        };
        let mut row = Field {
            path: module.id.clone(),
            ..Field::root(log, &self.module_level_file, value)
        }
        .object()?;
        let levels = row.get("phases");
        row.close();
        let levels = levels?;
        for (phase, row) in levels.indexed()?.enumerate() {
            let mut row = row.object()?;
            if row.int("equipLevel")? == module.level {
                return ModuleLevel::read(row, m, placed, (&module.id, phase), options);
            }
        }
        Err(fail("module.level", "require a level of the module"))
    }

    fn select(
        &self,
        log: &Log,
        m: &Member,
        c: &mut Object<'_>,
        placed: Result<()>,
        file: &Path,
    ) -> Result<(Option<SkillParameters>, Option<String>)> {
        let fail = |field, rule| m.reject(log, file, field, Data(rule));
        if m.skill == -1 {
            if !m.pairs_skill_level() {
                fail("skill_level", "require 0 when skill is -1");
            }
            return Ok((None, None));
        }
        let slot = usize::try_from(m.skill).ok().map(|i| {
            let slots = c.get("skills")?;
            Ok(slots.indexed()?.nth(i))
        });
        let slot = slot.transpose()?.flatten();
        let slot = slot.ok_or_else(|| fail("skill", "require -1 or a valid skill index"))?;
        let mut slot = slot.object()?;
        let id = slot.get("skillId").and_then(|id| {
            let id = id.nullable_string()?;
            id.ok_or_else(|| fail("skill", "require a skill slot with a skillId"))
        });
        // TryGetUnlockCondition (4429974): a level above 7 has its own condition.
        let rank = usize::try_from(m.skill_level)
            .unwrap_or(0)
            .saturating_sub(7);
        let unlock = slot.get("levelUpCostCond").and_then(|mastery| {
            let mut mastery = mastery.indexed()?.collect::<Vec<_>>();
            let condition = if rank == 0 || mastery.is_empty() {
                slot.get("unlockCond")?
            } else {
                let last = rank.min(mastery.len()) - 1;
                slot.leave(&["unlockCond"]);
                let mut mastery = mastery.swap_remove(last).object()?;
                let condition = mastery.get("unlockCond");
                mastery.ignore(Unused::Battle, &["lvlUpTime", "levelUpCost"]);
                mastery.close();
                condition?
            };
            threshold(&condition)
        });
        // Converting the squad throws for a locked skill (2BD89CC-9C40).
        if placed.is_ok() && unlock.is_ok_and(|unlock| m.position() < unlock) {
            let rule = "require a skill that the phase and level of the member unlock";
            fail("skill", rule);
        }
        let prefab = slot
            .get("overridePrefabKey")
            .and_then(|key| key.nullable_string());
        let token = slot
            .get("overrideTokenKey")?
            .nullable_string()?
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        slot.close();
        Ok((Some(self.skill(log, m, id?, prefab, file)?), token))
    }

    // The client adds specializeLevel to mainSkillLvl (4238150) and reads levels[sum - 1]
    // (452CC1C). It clamps a larger sum; that input is an error here.
    fn skill(
        &self,
        log: &Log,
        m: &Member,
        id: &str,
        prefab: Result<Option<&str>>,
        file: &Path,
    ) -> Result<SkillParameters> {
        let levels = Field {
            path: format!("{id}.levels"),
            ..Field::root(log, &self.skill_file, &self.skills[id]["levels"])
        };
        let index = usize::try_from(m.skill_level).ok();
        let row = index
            .and_then(|n| n.checked_sub(1))
            .map(|i| Ok(levels.indexed()?.nth(i)));
        let row = row.transpose()?.flatten().ok_or_else(|| {
            let rule = "require 1 through the skill's level count";
            m.reject(log, file, "skill_level", Data(rule))
        })?;
        let mut row = row.object()?;
        let skill_type = row.get("skillType").and_then(|ty| match ty.int()? {
            0 => Ok(SkillType::Passive),
            1 => Ok(SkillType::Manual),
            2 => Ok(SkillType::Auto),
            _ => Err(ty.shape("PASSIVE (0), MANUAL (1) or AUTO (2)")),
        });
        let own = row.get("prefabId").and_then(|id| id.nullable_string());
        let duration = row.float("duration");
        let blackboard = row
            .get("blackboard")
            .and_then(|board| Blackboard::read(&board));
        let duration_type = row.int("durationType");
        let sp = row.get("spData").and_then(SpData::read);
        let range_id = row.get("rangeId").and_then(|id| id.nullable_string());
        row.ignore(Unused::Battle, &["name", "description"]);
        row.close();
        let (duration, mut blackboard) = (duration?, blackboard?);
        // SkillData.InitIfNot (452C530) with the tolerance of MathUtil.GE (99EA770); a negative
        // duration keeps the table's own entry.
        if duration >= -1e-5 {
            blackboard.put("duration", BlackboardValue::Number(duration));
        }
        Ok(SkillParameters {
            index: m.skill,
            skill_type: skill_type?,
            prefab_key: prefab?.filter(|k| !k.is_empty()).or(own?).map(Into::into),
            duration,
            duration_type: duration_type?,
            sp: sp?,
            range_id: range_id?.map(Into::into),
            board: Board {
                source: Source::Skill {
                    id: id.into(),
                    level: m.skill_level,
                },
                blackboard,
            },
        })
    }
}

fn module_attributes(board: Field<'_>) -> Result<Vec<(Attribute, Fp)>> {
    let entries = Blackboard::read(&board)?;
    every(entries.entries().iter().map(|(key, value)| {
        let fail = |rule| {
            board
                .log
                .refuse(board.file, format!("{}[{key}]", board.path), rule)
        };
        let row = ATTRIBUTES.iter().find(|r| r.name.eq_ignore_ascii_case(key));
        match (row, value) {
            (Some(row), &BlackboardValue::Number(n)) if n.abs() < 2147483648. => {
                if let Some(rule) = row.missing {
                    return Err(fail(rule));
                }
                Ok((row.attribute, Fp::from_float(n)))
            }
            _ => Err(fail(Data("require an AttributeType and a finite FP value"))),
        }
    }))
}

impl ModuleLevel {
    /// `row` is `phases[phase]` of `module`.
    fn read(
        mut row: Object<'_>,
        m: &Member,
        placed: Result<()>,
        (module, phase): (&str, usize),
        options: &Conversion<'_>,
    ) -> Result<Self> {
        let mut level = Self::default();
        let base = row.get("attributeBlackboard");
        let tokens = row.get("tokenAttributeBlackboard");
        let additions = if options.token {
            let tokens = tokens?;
            if tokens.value.is_null() {
                Ok(vec![])
            } else {
                let mut entries = tokens.object()?;
                match entries.optional(&m.character) {
                    Some(board) => module_attributes(board),
                    None => Ok(vec![]),
                }
            }
        } else {
            base.and_then(module_attributes)
        };
        let parts = row.get("parts").and_then(|parts| {
            every(parts.indexed()?.enumerate().map(|(index, part)| {
                let source = |of_trait, candidate| Source::Module {
                    module: module.into(),
                    phase,
                    part: index,
                    of_trait,
                    candidate,
                };
                level.part(part.object()?, m, placed, source, options)
            }))
        });
        row.close();
        parts?;
        level.additions = additions?;
        Ok(level)
    }

    /// `source` is that of a candidate, by whether its bundle is that of the trait.
    fn part(
        &mut self,
        mut part: Object<'_>,
        m: &Member,
        placed: Result<()>,
        source: impl Fn(bool, usize) -> Source,
        options: &Conversion<'_>,
    ) -> Result<()> {
        let nonempty = |f: &Field<'_>| Ok(f.nullable_string()?.is_some_and(|s| !s.is_empty()));
        // 2BD9318-9420. Ignore the payload of an inapplicable part.
        if !options.accepts(
            part.bool("isToken")?,
            part.get("validInGameTag")?.nullable_string()?,
            part.get("validInMapTag")?.nullable_string()?,
        ) {
            return Ok(());
        }
        let resource = part.get("resKey");
        let talent = part.get("addOrOverrideTalentDataBundle");
        let trait_data = part.get("overrideTraitDataBundle");
        let target = part.get("target");
        part.close();
        let (resource, target) = (resource?, target?);
        let name = target.string()?;
        let brings = ["TRAIT", "TALENT"].contains(&name);
        let rule = "require a prefab for the target TRAIT or TALENT, and none for another one";
        resource.require(nonempty(&resource)? == brings, Data(rule))?;
        placed?;
        let candidate = |bundle: Field<'_>, of_trait| {
            let data = selected(bundle.clone().object()?, m, |candidate| {
                source(of_trait, candidate)
            })?;
            let modes = data.as_ref().and_then(|c| match c.data.board.source {
                Source::Module { candidate, .. } => {
                    bundle.value["candidates"][candidate]["validModeIndices"].as_array()
                }
                _ => None,
            });
            let modes = modes
                .into_iter()
                .flatten()
                .map(|n| {
                    n.as_i64()
                        .and_then(|v| i32::try_from(v).ok())
                        .ok_or_else(|| bundle.reject(Data("require integer mode indices")))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((data, modes))
        };
        let prefab = |selection: &Selection, modes| -> Result<_> {
            let data = &selection.data;
            Ok(PartPrefab {
                file: resource.file.into(),
                path: resource.path.clone(),
                key: resource.string()?.into(),
                original: data.prefab_key.clone().unwrap_or_default(),
                candidate: self.talents.len(),
                modes,
            })
        };
        match name {
            "DISPLAY" => {}
            // 2FDA514: a later part wins, and so does its prefab, which native adds only with its data
            // (2FDA6B4).
            "TRAIT" | "TRAIT_DATA_ONLY" => {
                let (data, modes) = candidate(trait_data?, true)?;
                if let Some(data) = data.as_ref().filter(|_| brings) {
                    self.prefabs.trait_ability = Some(prefab(data, modes)?);
                }
                self.trait_candidate = data.map(|t| t.data).or(self.trait_candidate.take());
            }
            // 2FDAB48.
            "TALENT_DATA_ONLY" | "TALENT" => {
                let (data, modes) = candidate(talent?, false)?;
                if let Some(data) = data.as_ref().filter(|_| brings) {
                    self.prefabs.talents.push(prefab(data, modes)?);
                }
                self.talents.extend(data);
            }
            "OVERWRITE_BATTLE_DATA" => {} // RoguelikeGameMode._ProcessExtraProfession 2DBB85C.
            _ => {
                let rule = "require DISPLAY, TRAIT, TRAIT_DATA_ONLY, TALENT or TALENT_DATA_ONLY";
                return Err(target.reject(Data(rule)));
            }
        }
        Ok(())
    }
}

#[test]
fn rank_immunity_only_projects_a_represented_field() {
    let m = Member {
        card: 1,
        character: "actor".into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 1,
        skill: -1,
        skill_level: 0,
        module: None,
    };
    for (flag, mask) in [(9, 0), (0, 1)] {
        let log = Log::default();
        let data = serde_json::json!([{"type":0,"buff":{"attributes":{"abnormalImmunes":[flag],"abnormalComboImmunes":[],"abnormalFlags":[],"abnormalAntis":[],"abnormalCombos":[],"attributeModifiers":[]}}}]);
        let ranks = Field::root(&log, Path::new("character"), &data);
        let projected = rank_additions(&ranks, &m).unwrap();
        assert_eq!(projected.immunities.immunes, mask);
        assert!(log.failures().is_empty());
    }
}

/// What the first `potential` ranks add (3B35428).
fn rank_additions(ranks: &Field<'_>, m: &Member) -> Result<Additions> {
    let ranks = ranks.indexed()?.take(m.potential as usize);
    let mut extra = Masks::default();
    let additions = every(ranks.map(|rank| {
        let mut rank = rank.object()?;
        let ty = rank.get("type")?;
        match ty.int()? {
            0 => {}
            // It only counts for `requiredPotentialRank`.
            1 => return Ok(Vec::new()),
            _ => return Err(ty.reject(Data("require BUFF (0) or CUSTOM (1)"))),
        }
        let buff = rank.get("buff").and_then(Field::object);
        rank.ignore(Unused::Battle, &["description", "equivalentCost"]);
        rank.close();
        let mut buff = buff?;
        let attributes = buff.get("attributes").and_then(Field::object);
        buff.close();
        let mut attributes = attributes?;
        // 3B35254: only fields represented in AttributesData survive the projection.
        let flags = FLAGS.each_ref().map(|row| (row.name, row.flag as i32));
        let combos = COMBOS.each_ref().map(|&(name, _)| name);
        let combos = std::array::from_fn::<_, 4, _>(|i| (combos[i], i as i32));
        let mut bits = |key, names: &[(&str, i32)]| -> Result<u64> {
            let ids = Fields::members(
                &mut attributes,
                key,
                names,
                Data("require members of the enum"),
            )?;
            Ok(ids.into_iter().fold(0, |mask, i| mask | (1 << i)))
        };
        extra.immunes |= bits("abnormalImmunes", &flags)?;
        extra.combo_immunes |= bits("abnormalComboImmunes", &combos)?;
        for name in ["abnormalFlags", "abnormalAntis", "abnormalCombos"] {
            attributes.verify(name, is_empty, |empty| empty, Skills("require no flags"));
        }
        let modifiers = attributes.get("attributeModifiers");
        attributes.close();
        every(modifiers?.indexed()?.map(addition))
    }));
    let immunities = immune(|i| {
        let m = IMMUNITIES[i].1;
        extra.immunes & m.immunes != 0 || extra.combo_immunes & m.combo_immunes != 0
    });
    Ok(Additions {
        ranks: additions?.into_iter().flatten().collect(),
        immunities,
        module: Vec::new(),
    })
}

/// An AttributeModifier of a potential rank.
fn addition(modifier: Field<'_>) -> Result<Change> {
    let mut modifier = modifier.object()?;
    let slot = modifier.get("attributeType").and_then(|ty| {
        let n = ty.int()?;
        let row = ATTRIBUTES
            .iter()
            .find(|r| r.attribute as i32 == n)
            .ok_or_else(|| ty.reject(Data("require an AttributeType")))?;
        if let Some(rule) = row.missing {
            return Err(ty.reject(rule));
        }
        Ok(row.attribute)
    });
    let operation = modifier.get("formulaItem").and_then(|f| {
        crate::parts::buff::OPERATIONS
            .get(f.int()? as usize)
            .map(|p| p.1)
            .ok_or_else(|| f.reject(Data("require a FormulaItemType (0..3)")))
    });
    for name in ["loadFromBlackboard", "fetchBaseValueFromSourceEntity"] {
        modifier.verify(name, Field::bool, |value| !value, Skills("require false"));
    }
    let value = modifier.get("value").and_then(|value| fp_value(&value));
    modifier.close();
    Ok(Change {
        attribute: slot?,
        operation: operation?,
        from_board: false,
        value: Fp::from_float(value?),
        fetches: false,
    })
}

/// The phase and level of an UnlockCondition, which compare in this order (44289D4).
fn threshold(condition: &Field<'_>) -> Result<(i64, i64)> {
    let field = |name: &str| {
        nonnegative(&Field {
            path: format!("{}.{name}", condition.path),
            value: &condition.value[name],
            ..condition.clone()
        })
    };
    let (phase, level) = (field("phase"), field("level"));
    Ok((phase?, level?))
}

fn nonnegative(field: &Field<'_>) -> Result<i64> {
    let n = field.i64()?;
    field.require(n >= 0, Data("require a nonnegative integer"))?;
    Ok(n)
}

/// The candidate of `bundle` that a member uses, for talents (4428AB4) and traits (4642704).
/// `source` names the one with an index.
/// Phase and level compare in order, and the potential rank is an independent minimum. The client
/// sorts by descending (phase, level, rank) and takes the first unlocked candidate. Its sort is
/// unstable, so equal conditions have no defined winner.
fn selected(
    mut bundle: Object<'_>,
    m: &Member,
    source: impl FnOnce(usize) -> Source,
) -> Result<Option<Selection>> {
    let list = bundle.get("candidates");
    bundle.close();
    let list = list?;
    if list.value.is_null() {
        return Ok(None);
    }
    let conditions = every(list.indexed()?.enumerate().map(|(index, row)| {
        let member = |name: &str| Field {
            path: format!("{}.{name}", row.path),
            value: &row.value[name],
            ..row.clone()
        };
        let unlock = threshold(&member("unlockCondition"));
        let rank = nonnegative(&member("requiredPotentialRank"));
        Ok(((unlock?, rank?), index, row))
    }));
    let mut unlocked = conditions?;
    unlocked
        .retain(|((unlock, rank), ..)| m.position() >= *unlock && i64::from(m.potential) >= *rank);
    unlocked.sort_by_key(|(order, ..)| Reverse(*order));
    if let [(first, ..), (second, _, row), ..] = &unlocked[..] {
        let rule = Skills("require distinct unlock conditions");
        row.require(first != second, rule)?;
    }
    let first = unlocked.into_iter().next();
    first
        .map(|(_, index, row)| Selection::read(row, source(index)))
        .transpose()
}

struct Selection {
    data: CandidateParameters,
    token: Option<String>,
}
impl Selection {
    fn read(row: Field<'_>, source: Source) -> Result<Self> {
        let mut row = row.object()?;
        if let Some(modes) = row
            .optional("validModeIndices")
            .filter(|m| !m.value.is_null())
        {
            every(modes.indexed()?.map(|n| n.int()))?;
        }
        let prefab_key = row.get("prefabKey").and_then(|key| key.nullable_string());
        let range_id = row.get("rangeId").and_then(|id| id.nullable_string());
        let blackboard = row
            .get("blackboard")
            .and_then(|board| Blackboard::read(&board));
        row.leave(&["unlockCondition", "requiredPotentialRank"]);
        let token = row
            .optional("tokenKey")
            .map(|v| v.nullable_string())
            .transpose()?
            .flatten()
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        row.ignore(
            Unused::Battle,
            &[
                "name",
                "description",
                "overrideDescripton",
                "isHideTalent",
                "additionalDescription",
                "displayRangeId",
                "upgradeDescription",
                "talentIndex",
            ],
        );
        row.close();
        Ok(Self {
            token,
            data: CandidateParameters {
                prefab_key: prefab_key?.map(Into::into),
                range_id: range_id?.map(Into::into),
                board: Board {
                    source,
                    blackboard: blackboard?,
                },
            },
        })
    }
}

type Merged = (Vec<EnemyLayer>, Blackboard);

fn overlay(board: &mut Merged, delta: &Field<'_>, layer: EnemyLayer) -> Result<()> {
    let (layers, blackboard) = board;
    blackboard.overlay(delta)?;
    layers.push(layer);
    Ok(())
}

fn is_empty(list: &Field<'_>) -> Result<bool> {
    Ok(list.value.is_null() || list.array()?.is_empty())
}

/// One database entry or `overwrittenData`. A member that is present but undefined is `None`.
pub(super) struct EnemyRow<'a> {
    data: Field<'a>,
    pub(super) layer: EnemyLayer,
    pub(super) prefab_key: Option<&'a str>,
    pub(super) motion: Option<i32>,
    /// Whether `applyWay` has RANGED.
    pub(super) way: Option<u8>,
    pub(super) tags: Option<Arc<[String]>>,
    pub(super) life_reduction: Option<i32>,
    pub(super) level_type: Option<i32>,
    pub(super) not_count_in_total: Option<bool>,
    pub(super) range_radius: Option<f32>,
    pub(super) block_volume: Option<i32>,
    /// Whether it has each of [`IMMUNITIES`].
    pub(super) immunities: [Option<bool>; IMMUNITIES.len()],
    pub(super) attributes: [Option<f32>; Panel::LEN],
    // These have no `m_defined`: an empty one leaves the earlier layer as it is.
    pub(super) talent: Field<'a>,
    pub(super) skills: Field<'a>,
    pub(super) sp_data: Field<'a>,
}

impl<'a> EnemyRow<'a> {
    /// Every database entry lists every member. Some `overwrittenData` omit motion,
    /// notCountInTotal, blockVolume, tauntLevel and the members from epDamageResistance on;
    /// those stay undefined, as in a default Undefinable.
    fn read(data: Field<'a>, layer: EnemyLayer) -> Result<Self> {
        let database = layer != EnemyLayer::Stage;
        let mut o = data.clone().object()?;
        let listed = o
            .get("attributes")
            .and_then(Field::object)
            .and_then(|mut a| {
                let values = every(attribute_fields().map(|(slot, row)| {
                    let own = row.attribute;
                    let listed = LISTED.contains(&own) && own != Attribute::TauntLevel;
                    let listed = listed || database && LISTED.contains(&own);
                    let listed = listed || database && LISTED_OF_ENEMIES.contains(&own);
                    let value = defined(a.member(row.field, listed)?, fp_value)?;
                    Ok((slot, value.map(|v| write(slot, v))))
                }));
                let block_volume = a.member("blockVolume", database);
                let block_volume = block_volume.and_then(|f| defined(f, |f| f.int()));
                let immunities = every(IMMUNITIES.iter().enumerate().map(|(at, (name, _))| {
                    let own = a.member(name, *name == "stunImmune")?;
                    Ok((at, defined(own, |f| f.bool())?))
                }));
                a.ignore(Unused::Native, &["spRecoveryPerSec"]);
                a.close_enemy();
                let mut attributes = [None; Panel::LEN];
                for (slot, value) in values? {
                    attributes[slot] = value;
                }
                let mut own = [None; IMMUNITIES.len()];
                for (at, value) in immunities? {
                    own[at] = value;
                }
                Ok((attributes, block_volume?, own))
            });
        let prefab_key = o
            .get("prefabKey")
            .and_then(|f| defined(Some(f), |f| f.string()));
        let motion = o
            .member("motion", database)
            .and_then(|f| defined(f, |f| f.int()));
        let way = o
            .member("applyWay", database)
            .and_then(|f| defined(f, apply_way));
        let tags = o
            .member("enemyTags", database)
            .and_then(|f| defined(f, tags));
        let life_reduction = o.get("lifePointReduce");
        let life_reduction = life_reduction.and_then(|f| defined(Some(f), |f| f.int()));
        let level_type = o
            .member("levelType", database)
            .and_then(|f| defined(f, |f| f.int()));
        let not_count = o.member("notCountInTotal", database);
        let not_count = not_count.and_then(|f| defined(f, |f| f.bool()));
        let range_radius = o
            .get("rangeRadius")
            .and_then(|f| defined(Some(f), fp_value));
        let (talent, skills) = (o.get("talentBlackboard"), o.get("skills"));
        let sp_data = o.get("spData");
        o.ignore(Unused::Battle, &["name", "description", "numOfExtraDrops"]);
        o.ignore(Unused::T12, &["viewRadius"]);
        o.close_enemy();
        let (attributes, block_volume, immunities) = listed?;
        Ok(Self {
            data,
            layer,
            prefab_key: prefab_key?,
            motion: motion?,
            way: way?,
            tags: tags?,
            life_reduction: life_reduction?,
            level_type: level_type?,
            not_count_in_total: not_count?,
            range_radius: range_radius?,
            block_volume,
            immunities,
            attributes,
            talent: talent?,
            skills: skills?,
            sp_data: sp_data?,
        })
    }

    pub(super) fn reject(&self, member: &str, rule: Rule) -> Reported {
        let path = format!("{}.{member}", self.data.path);
        self.data.log.refuse(self.data.file, path, rule)
    }
}

/// SourceApplyWay, by bits.
fn apply_way(way: &Field<'_>) -> Result<u8> {
    match way.int()? {
        known @ 0..=3 => Ok(known as u8),
        _ => Err(way.shape("NONE (0), MELEE (1), RANGED (2) or ALL (3)")),
    }
}

/// A defined null has no tag (2B7FA5C).
fn tags(list: &Field<'_>) -> Result<Arc<[String]>> {
    if list.value.is_null() {
        return Ok(Arc::default());
    }
    let tag = |tag: Field<'_>| Ok(tag.string()?.to_owned());
    Ok(every(list.indexed()?.map(tag))?.into())
}

fn defined<'a, T>(f: Option<Field<'a>>, read: fn(&Field<'a>) -> Result<T>) -> Result<Option<T>> {
    let Some(f) = f else { return Ok(None) };
    let mut o = f.object()?;
    let value = match o.bool("m_defined") {
        Ok(true) => o.get("m_value").and_then(|f| read(&f)).map(Some),
        Ok(false) => {
            o.ignore(Unused::Native, &["m_value"]); // Serialized storage is inactive.
            Ok(None)
        }
        Err(reported) => {
            o.leave(&["m_value"]);
            Err(reported)
        }
    };
    o.close();
    value
}

/// EnemyDatabase.GetComputedEnemyData (442F718): the database entries up to a level, then the
/// `overwrittenData` of a stage reference.
pub(super) struct EnemyLayers<'a>(pub(super) Vec<EnemyRow<'a>>);

impl<'a> EnemyLayers<'a> {
    pub(super) fn overwrite(&mut self, data: Field<'a>) -> Result<()> {
        if !data.value.is_null() {
            self.0.push(EnemyRow::read(data, EnemyLayer::Stage)?);
        }
        Ok(())
    }

    pub(super) fn database(&self, level: i32) -> Option<&EnemyRow<'a>> {
        let layer = EnemyLayer::Database(level);
        self.0.iter().find(|row| row.layer == layer)
    }

    /// EnemyDatabase.ApplyDefinedData (442FA2C): the last layer that defines a member sets it.
    pub(super) fn last<T>(&self, read: impl Fn(&EnemyRow<'a>) -> Option<T>) -> Option<T> {
        self.0.iter().rev().find_map(read)
    }

    pub(super) fn prefab_key(&self, enemy: &str) -> String {
        self.last(|row| row.prefab_key).unwrap_or(enemy).into()
    }

    pub(super) fn attributes(&self) -> Attributes {
        let mut a = constructed();
        for (slot, value) in a.iter_mut().enumerate() {
            *value = self.last(|row| row.attributes[slot]).unwrap_or(*value);
        }
        a
    }

    /// What it is immune to for good.
    pub(super) fn immunities(&self) -> Masks {
        immune(|at| self.last(|row| row.immunities[at]) == Some(true))
    }

    fn parameters(&self, enemy: &str) -> Result<EnemyParameters> {
        let mut talent = Merged::default();
        let mut skills = Vec::new();
        for row in &self.0 {
            if is_empty(&row.talent).is_ok_and(|empty| !empty) {
                overlay(&mut talent, &row.talent, row.layer).ok();
            }
            let listed = Some(&row.skills).filter(|skills| !skills.value.is_null());
            let listed = listed.and_then(|skills| skills.indexed().ok());
            for skill in listed.into_iter().flatten() {
                apply_skill(&mut skills, skill, row.layer).ok();
            }
        }
        let (layers, blackboard) = talent;
        Ok(EnemyParameters {
            prefab_key: self.prefab_key(enemy),
            talent: Board {
                source: Source::EnemyTalent {
                    enemy: enemy.into(),
                    layers,
                },
                blackboard,
            },
            skills: skills
                .into_iter()
                .map(|(skill, board)| EnemySkill {
                    board: board.map(|(layers, blackboard)| Board {
                        source: Source::EnemySkill {
                            enemy: enemy.into(),
                            skill: skill.prefab_key.clone(),
                            layers,
                        },
                        blackboard,
                    }),
                    ..skill
                })
                .collect(),
        })
    }
}

// _ApplySkillData (4430BD8): a listed skill replaces the one with its exact key and moves to
// the end; two nonempty boards merge. A key repeated inside one list follows the same rule.
fn apply_skill(
    skills: &mut Vec<(EnemySkill, Option<Merged>)>,
    row: Field<'_>,
    layer: EnemyLayer,
) -> Result<()> {
    let mut row = row.object()?;
    let key = row
        .get("prefabKey")
        .and_then(|key| Ok((key.string()?, key)));
    let (priority, sp_cost) = (row.int("priority"), row.int("spCost"));
    let (cooldown, init_cooldown) = (row.float("cooldown"), row.float("initCooldown"));
    let delta = row.get("blackboard");
    row.close();
    let ((name, key), delta) = (key?, delta?);
    let skill = EnemySkill {
        prefab_key: name.into(),
        layer,
        priority: priority?,
        cooldown: cooldown?,
        init_cooldown: init_cooldown?,
        sp_cost: sp_cost?,
        board: None,
    };
    let earlier = skills
        .iter()
        .position(|(s, _)| s.prefab_key == skill.prefab_key)
        .map(|i| skills.remove(i).1);
    let board = match earlier {
        Some(board) if !is_empty(&delta)? => {
            let mut board = board
                .filter(|(_, b)| !b.entries().is_empty())
                .unwrap_or_default();
            overlay(&mut board, &delta, layer)?;
            Some(board)
        }
        _ if delta.value.is_null() => None,
        _ => Some((vec![layer], Blackboard::read(&delta)?)),
    };
    // Enemy._AssignSkill (2B8B54C) lowers keys; its result for case variants is not decoded.
    key.require(
        !skills
            .iter()
            .any(|(s, _)| s.prefab_key.eq_ignore_ascii_case(&skill.prefab_key)),
        Data("require skill keys that differ in more than case"),
    )?;
    skills.push((skill, board));
    Ok(())
}

impl GameData {
    /// The parameters of an enemy database entry.
    pub(super) fn enemy_parameters(
        &self,
        log: &Log,
        enemy: &str,
        level: i32,
    ) -> Result<EnemyParameters> {
        self.existing_layers(log, enemy, level)?.parameters(enemy)
    }

    /// The parameters of `enemyDbRefs[]` entry `id`, including its `overwrittenData`.
    pub(super) fn stage_enemy_parameters(
        &self,
        log: &Log,
        stage_id: &str,
        id: &str,
    ) -> Result<EnemyParameters> {
        let (file, value, _) = self.read_level(log, stage_id)?;
        let refs = Field {
            path: "enemyDbRefs".into(),
            ..Field::root(log, &file, &value["enemyDbRefs"])
        };
        let mut matches = refs.indexed()?.filter(|r| r.value["id"] == id);
        let (Some(reference), None) = (matches.next(), matches.next()) else {
            let rule = "require exactly one reference with the enemy id";
            return Err(refs.reject(Data(rule)));
        };
        let mut reference = reference.object()?;
        let overrides = reference.get("overwrittenData")?;
        let mut layers = if reference.bool("useDb")? {
            self.existing_layers(log, id, reference.int("level")?)?
        } else {
            let rule = "require overwrittenData when useDb is false";
            overrides.require(!overrides.value.is_null(), Data(rule))?;
            EnemyLayers(Vec::new())
        };
        layers.overwrite(overrides)?;
        layers.parameters(id)
    }

    fn existing_layers<'a>(
        &'a self,
        log: &'a Log,
        enemy: &str,
        level: i32,
    ) -> Result<EnemyLayers<'a>> {
        let layers = self.enemy_layers(log, enemy, level)?;
        if layers.database(level).is_none() {
            let rule = "require an enemy database id with an entry at the requested level";
            return Err(log.refuse(&self.enemy_file, enemy, Data(rule)));
        }
        Ok(layers)
    }

    /// The database entries of `enemy` up to `level`; none for an unknown id.
    pub(super) fn enemy_layers<'a>(
        &'a self,
        log: &'a Log,
        enemy: &str,
        level: i32,
    ) -> Result<EnemyLayers<'a>> {
        let mut layers = EnemyLayers(Vec::new());
        let Some(value) = self.enemies.get(enemy) else {
            return Ok(layers);
        };
        let rows = Field {
            path: format!("{enemy}.value"),
            ..Field::root(log, &self.enemy_file, value)
        };
        for row in rows.indexed()? {
            let mut row = row.object()?;
            let n = row.int("level")?;
            if n > level {
                break;
            }
            let data = row.get("enemyData");
            row.close();
            layers
                .0
                .push(EnemyRow::read(data?, EnemyLayer::Database(n))?);
        }
        Ok(layers)
    }
}

/// Every immunity that an enemy has by its data counts for the flag or the combination that its field names,
/// and the last layer that defines it decides. All but `stunImmune` were read and dropped.
#[test]
fn each_immunity_of_an_enemy_is_that_of_the_last_layer() {
    let data = GameData::open(Path::new("data")).unwrap();
    let log = Log::default();
    let file = Path::new("enemies");
    let plain = &data.enemies["enemy_1007_slime"][0]["enemyData"];
    let with = |name: &str, value: bool| {
        let mut row = plain.clone();
        row["attributes"][name] = serde_json::json!({ "m_defined": true, "m_value": value });
        row
    };
    for (name, masks) in IMMUNITIES {
        let [off, on] = [with(name, false), with(name, true)];
        for (rows, expected) in [([&off, &on], masks), ([&on, &off], Masks::default())] {
            let read = |row| EnemyRow::read(Field::root(&log, file, row), EnemyLayer::Stage);
            let layers = EnemyLayers(rows.map(|row| read(row).unwrap()).into());
            assert_eq!(layers.immunities(), expected, "{name}");
        }
    }
}
