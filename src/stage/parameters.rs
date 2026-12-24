use super::blackboard::{Blackboard, BlackboardValue};
use super::read::{Field, Object, Result, json, unsupported};
use super::{GameData, LoadError, Member};
use crate::engine::{Fp, Panel};
use crate::math::round_int;
use serde_json::Value;
use std::cmp::Reverse;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const CHARACTERS: &str = "excel/character_table.json";
const SKILLS: &str = "excel/skill_table.json";
const MODULES: &str = "excel/uniequip_table.json";
const MODULE_LEVELS: &str = "excel/battle_equip_table.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyLayer {
    /// The enemy database entry of this level.
    Database(i32),
    /// `overwrittenData` of the stage reference.
    Stage,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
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

/// The module parts of a member that bring a prefab.
#[derive(Default)]
pub(super) struct PartPrefabs {
    /// It stands in for the `_traitAbility` (2B6DD38).
    pub trait_ability: Option<PartPrefab>,
    /// It adds a talent (2FDBF7C).
    pub talent: Option<PartPrefab>,
}

/// A module part that brings a prefab.
pub(super) struct PartPrefab {
    /// Where the level table has `key`.
    pub file: PathBuf,
    pub path: String,
    /// `resKey`.
    pub key: String,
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
        let data = Self {
            sp_type: o.get("spType")?.int()?,
            max_charge_time: o.get("maxChargeTime")?.int()?,
            cost: o.get("spCost")?.int()?,
            initial: o.get("initSp")?.int()?,
            increment: fp_value(&o.get("increment")?)?,
        };
        o.ignore(&["levelUpCost"]);
        o.close()?;
        Ok(data)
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

/// AttributesData by Panel slot.
pub(super) type Attributes = [f32; Panel::LEN];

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
    // Entity.Init (27BCC18) replaces SP_RECOVERY_PER_SEC with the increment of the SpData, which is
    // 1 without a skill.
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

/// An attack that can miss draws from `randomImp` (3019670), which no run models.
pub(super) const HIT_RATES: [(usize, &str); 2] = [
    (Panel::DAMAGE_HITRATE_PHYSICAL, "damageHitratePhysical"),
    (Panel::DAMAGE_HITRATE_MAGICAL, "damageHitrateMagical"),
];
pub(super) const HIT_RATE_RULE: &str = "require a hit rate of 1";

/// AttributesData constructor (434EC74).
fn constructed() -> Attributes {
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

/// The attributes that a potential rank or a module adds to, with their module keys.
const ADDITIONS: [(usize, &str); 8] = [
    (Panel::HP, "max_hp"),
    (Panel::ATK, "atk"),
    (Panel::DEF, "def"),
    (Panel::RES, "magic_resistance"),
    (Panel::COST, "cost"),
    (Panel::BLOCK, "block_cnt"),
    (Panel::ATTACK_SPEED, "attack_speed"),
    (Panel::RESPAWN, "respawn_time"),
];
const ADDITION_RULE: &str = "require an addition to max HP, ATK, DEF, resistance, cost, block count, attack speed or redeploy time";

/// Slots with what is added to them.
type Additions = Vec<(usize, f32)>;

/// `a` after its additions (3B34D30). Native adds the ranks before their multiplier and the module
/// after it (3B35F10); without a multiplier that is one sum, written to each changed attribute once.
/// Its clamp to the range of the attribute is the one that every panel gets.
pub(super) fn add(mut a: Attributes, additions: &Additions) -> Attributes {
    let mut sums = a.map(Fp::from_float);
    for &(slot, value) in additions {
        sums[slot] = sums[slot] + Fp::from_float(value);
    }
    for &(slot, _) in additions {
        a[slot] = write(slot, sums[slot].as_float());
    }
    a
}

/// The value an attribute stores; integer attributes round.
pub(super) fn write(slot: usize, v: f32) -> f32 {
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

pub(super) fn fp_value(f: &Field<'_>) -> Result<f32> {
    let n = f.float()?;
    f.require(n.abs() < 2147483648., "require binary32 within FP range")?;
    Ok(n)
}

/// Keyframes by level: nonempty, levels strictly increasing.
pub(super) type KeyFrames<T> = Vec<(i32, T)>;

pub(super) fn keyframes<'a, T>(
    f: &Field<'a>,
    read: impl Fn(Field<'a>) -> Result<T>,
) -> Result<KeyFrames<T>> {
    let mut frames = KeyFrames::new();
    for row in f.indexed()? {
        let mut row = row.object()?;
        let level = row.get("level")?;
        let n = level.int()?;
        level.require(
            frames.last().is_none_or(|&(previous, _)| previous < n),
            "require strictly increasing keyframe levels",
        )?;
        frames.push((n, read(row.get("data")?)?));
    }
    f.require(!frames.is_empty(), "require nonempty keyframes")?;
    Ok(frames)
}

/// `absent` stands for the members from epDamageResistance on, which no character row lists.
fn frame_attributes(data: Field<'_>, absent: Attributes) -> Result<Attributes> {
    let mut data = data.object()?;
    let mut a = absent;
    for &(slot, name) in FIELDS {
        if let Some(value) = data.member(name, slot < Panel::EP_DAMAGE_RESISTANCE)? {
            a[slot] = fp_value(&value)?;
        }
    }
    let immune = data.get("stunImmune")?;
    immune.require(!immune.bool()?, "require false on a character")?;
    Ok(a)
}

/// The row of a member's character at the member's phase.
pub(super) struct CharacterRow<'a> {
    pub(super) profession: &'a str,
    pub(super) sub_profession: &'a str,
    pub(super) range_id: Option<&'a str>,
    pub(super) attributes: KeyFrames<Attributes>,
    pub(super) favor: Option<KeyFrames<Attributes>>,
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
    additions: Additions,
    talents: Vec<CandidateParameters>,
    trait_candidate: Option<CandidateParameters>,
    prefabs: PartPrefabs,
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
    pub(super) fn open(data_root: &Path) -> Result<Self> {
        let character_file = data_root.join(CHARACTERS);
        let skill_file = data_root.join(SKILLS);
        let module_file = data_root.join(MODULES);
        let module_level_file = data_root.join(MODULE_LEVELS);
        Ok(Self {
            characters: json(&character_file)?,
            skills: json(&skill_file)?,
            modules: json(&module_file)?,
            module_levels: json(&module_level_file)?,
            character_file,
            skill_file,
            module_file,
            module_level_file,
        })
    }

    /// `file` names the input that lists the member.
    pub(super) fn member(&self, m: &Member, file: &Path) -> Result<CharacterRow<'_>> {
        let mut row = self.characters.get(&m.character).map_or_else(
            || Err(m.reject(file, "character", "require a character_table id")),
            |value| {
                let file = &self.character_file;
                let path = m.character.clone();
                Field { file, path, value }.object()
            },
        )?;
        let max = row.get("maxPotentialLevel")?.int()?;
        if i64::from(m.potential) > i64::from(max) {
            return Err(m.reject(file, "potential", "require 0 through maxPotentialLevel"));
        }
        let mut phase = row
            .get("phases")?
            .indexed()?
            .nth(m.phase)
            .ok_or_else(|| m.reject(file, "phase", "require an existing evolution phase"))?
            .object()?;
        let max = phase.get("maxLevel")?.int()?;
        if !(1..=max).contains(&m.level) {
            return Err(m.reject(file, "level", "require 1 through phase maxLevel"));
        }
        let skill = self.select(m, &mut row, file)?;
        let mut additions = rank_additions(&row.get("potentialRanks")?, m)?;
        let module = self.module(m, file)?;
        additions.extend(module.additions);
        let mut talents = Vec::new();
        let list = row.get("talents")?;
        if !list.value.is_null() {
            for (talent, bundle) in list.indexed()?.enumerate() {
                let source = |candidate| Source::Talent {
                    character: m.character.clone(),
                    talent,
                    candidate,
                };
                talents.extend(selected(&mut bundle.object()?, m, source)?);
            }
        }
        // 2BD96D8-9720; a new key only adds a talent, whatever its `talentIndex`.
        let replaced = |own: &CandidateParameters| {
            let mut new = module.talents.iter();
            new.any(|c| c.prefab_key == own.prefab_key)
        };
        talents.retain(|own| !replaced(own));
        talents.extend(module.talents);
        let bundle = row.get("trait")?;
        // 2BD95B0.
        let trait_candidate = if module.trait_candidate.is_some() || bundle.value.is_null() {
            module.trait_candidate
        } else {
            selected(&mut bundle.object()?, m, |candidate| Source::Trait {
                character: m.character.clone(),
                candidate,
            })?
        };
        let mut tags = Vec::new();
        let mut add = |power: &mut Object<'_>| -> Result<()> {
            for name in ["nationId", "groupId", "teamId"] {
                let tag = power.get(name)?;
                tags.extend(
                    tag.nullable_string()?
                        .filter(|tag| !tag.is_empty())
                        .map(Into::into),
                );
            }
            Ok(())
        };
        add(&mut row)?;
        if let Some(others) = row.optional("subPower") {
            for power in others.indexed()? {
                add(&mut power.object()?)?;
            }
        }
        let favor = row.get("favorKeyFrames")?;
        Ok(CharacterRow {
            profession: row.get("profession")?.string()?,
            sub_profession: row.get("subProfessionId")?.string()?,
            range_id: phase.get("rangeId")?.nullable_string()?,
            attributes: keyframes(&phase.get("attributesKeyFrames")?, |data| {
                frame_attributes(data, constructed())
            })?,
            favor: if favor.value.is_null() {
                None
            } else {
                Some(keyframes(&favor, |data| {
                    frame_attributes(data, [0.; Panel::LEN])
                })?)
            },
            additions,
            parameters: MemberParameters {
                skill,
                talents,
                trait_candidate,
            },
            prefabs: module.prefabs,
            tags,
        })
    }

    /// A replay with a module that the player does not have is refused before it starts (4635A28).
    /// The conversion of the squad itself refuses nothing: it takes the module of any character, and
    /// before the unlock it gives the attributes and logs an error (2BD8920, 2BD8CB0). None of that
    /// is a squad that a player can have, so all of it is an error here.
    fn module(&self, m: &Member, file: &Path) -> Result<ModuleLevel> {
        let Some(module) = &m.module else {
            return Ok(ModuleLevel::default());
        };
        let fail = |field, rule| m.reject(file, field, rule);
        let Some(value) = self.modules["equipDict"].get(&module.id) else {
            return Err(fail("module.id", "require a uniequip_table id"));
        };
        let (path, file) = (module.id.clone(), &*self.module_file);
        let row = Field { file, path, value };
        let mut row = row.object()?;
        let owner = row.get("tmplId")?.nullable_string()?;
        if owner.map_or_else(|| row.get("charId")?.string(), Ok)? != m.character {
            return Err(fail("module.id", "require a module of the member"));
        }
        let mut unlock = |name| nonnegative(&row.get(name)?);
        if m.position() < (unlock("unlockEvolvePhase")?, unlock("unlockLevel")?) {
            let rule = "require a module that the phase and level of the member unlock";
            return Err(fail("module.id", rule));
        }
        // The badge that every operator has is in no level table and gives nothing (2FD8D88).
        let Some(value) = self.module_levels.get(&module.id) else {
            if module.level == 1 {
                return Ok(ModuleLevel::default());
            }
            return Err(fail(
                "module.level",
                "require 1 for a module without levels",
            ));
        };
        let (path, file) = (module.id.clone(), &*self.module_level_file);
        let levels = Field { file, path, value }.object()?.get("phases")?;
        for (phase, row) in levels.indexed()?.enumerate() {
            let mut row = row.object()?;
            if row.get("equipLevel")?.int()? == module.level {
                return ModuleLevel::read(row, m, (&module.id, phase));
            }
        }
        Err(fail("module.level", "require a level of the module"))
    }

    fn select(
        &self,
        m: &Member,
        c: &mut Object<'_>,
        file: &Path,
    ) -> Result<Option<SkillParameters>> {
        if m.skill == -1 {
            if !m.pairs_skill_level() {
                return Err(m.reject(file, "skill_level", "require 0 when skill is -1"));
            }
            return Ok(None);
        }
        let slot = usize::try_from(m.skill)
            .ok()
            .and_then(|i| {
                c.get("skills")
                    .and_then(|s| Ok(s.indexed()?.nth(i)))
                    .transpose()
            })
            .ok_or_else(|| m.reject(file, "skill", "require -1 or a valid skill index"))??;
        let mut slot = slot.object()?;
        let id = slot.get("skillId")?.nullable_string()?;
        let id =
            id.ok_or_else(|| m.reject(file, "skill", "require a skill slot with a skillId"))?;
        let mastery = slot.get("levelUpCostCond")?;
        let mut mastery = mastery.indexed()?.collect::<Vec<_>>();
        // TryGetUnlockCondition (4429974): a level above 7 has its own condition.
        let rank = usize::try_from(m.skill_level)
            .unwrap_or(0)
            .saturating_sub(7);
        let unlock = if rank == 0 || mastery.is_empty() {
            slot.get("unlockCond")?
        } else {
            let last = rank.min(mastery.len()) - 1;
            mastery.swap_remove(last).object()?.get("unlockCond")?
        };
        // Converting the squad throws for a locked skill (2BD89CC-9C40).
        if m.position() < threshold(&unlock)? {
            let rule = "require a skill that the phase and level of the member unlock";
            return Err(m.reject(file, "skill", rule));
        }
        let prefab = slot.get("overridePrefabKey")?.nullable_string()?;
        self.skill(m, id, prefab, file).map(Some)
    }

    // The client adds specializeLevel to mainSkillLvl (4238150) and reads levels[sum - 1]
    // (452CC1C). It clamps a larger sum; that input is an error here.
    fn skill(
        &self,
        m: &Member,
        id: &str,
        prefab: Option<&str>,
        file: &Path,
    ) -> Result<SkillParameters> {
        let levels = Field {
            file: &self.skill_file,
            path: format!("{id}.levels"),
            value: &self.skills[id]["levels"],
        };
        let row = usize::try_from(m.skill_level)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| levels.indexed().map(|mut rows| rows.nth(i)).transpose())
            .ok_or_else(|| {
                m.reject(
                    file,
                    "skill_level",
                    "require 1 through the skill's level count",
                )
            })??;
        let mut row = row.object()?;
        let ty = row.get("skillType")?;
        let own = row.get("prefabId")?.nullable_string()?;
        let duration = row.get("duration")?.float()?;
        let mut blackboard = Blackboard::read(&row.get("blackboard")?)?;
        // SkillData.InitIfNot (452C530) with the tolerance of MathUtil.GE (99EA770); a negative
        // duration keeps the table's own entry.
        if duration >= -1e-5 {
            blackboard.put("duration".into(), BlackboardValue::Number(duration));
        }
        let parameters = SkillParameters {
            index: m.skill,
            skill_type: match ty.int()? {
                0 => SkillType::Passive,
                1 => SkillType::Manual,
                2 => SkillType::Auto,
                _ => return Err(ty.shape("PASSIVE (0), MANUAL (1) or AUTO (2)")),
            },
            prefab_key: prefab.filter(|k| !k.is_empty()).or(own).map(Into::into),
            duration,
            duration_type: row.get("durationType")?.int()?,
            sp: SpData::read(row.get("spData")?)?,
            range_id: row.get("rangeId")?.nullable_string()?.map(Into::into),
            board: Board {
                source: Source::Skill {
                    id: id.into(),
                    level: m.skill_level,
                },
                blackboard,
            },
        };
        row.ignore(&["name", "description"]);
        row.close()?;
        Ok(parameters)
    }
}

impl ModuleLevel {
    /// `row` is `phases[phase]` of `module`.
    fn read(mut row: Object<'_>, m: &Member, (module, phase): (&str, usize)) -> Result<Self> {
        let mut level = Self::default();
        let board = row.get("attributeBlackboard")?;
        for (key, value) in Blackboard::read(&board)?.entries() {
            let slot = ADDITIONS.iter().find(|(_, name)| name == key);
            match (slot, value) {
                (Some(&(slot, _)), &BlackboardValue::Number(n)) if n.abs() < 2147483648. => {
                    level.additions.push((slot, n));
                }
                _ => {
                    let path = format!("{}[{key}]", board.path);
                    return Err(unsupported(board.file, &path, ADDITION_RULE));
                }
            }
        }
        for (index, part) in row.get("parts")?.indexed()?.enumerate() {
            level.part(part.object()?, m, |of_trait, candidate| Source::Module {
                module: module.into(),
                phase,
                part: index,
                of_trait,
                candidate,
            })?;
        }
        row.ignore(&["tokenAttributeBlackboard"]);
        row.close()?;
        Ok(level)
    }

    /// `source` is that of a candidate, by whether its bundle is that of the trait.
    fn part(
        &mut self,
        mut part: Object<'_>,
        m: &Member,
        source: impl Fn(bool, usize) -> Source,
    ) -> Result<()> {
        let nonempty = |f: Field<'_>| Ok(f.nullable_string()?.is_some_and(|s| !s.is_empty()));
        // Native skips the part of a token and one for a game mode or a map tag that the battle does
        // not have (2BD9318-9420). An admitted stage has neither.
        if part.get("isToken")?.bool()?
            || nonempty(part.get("validInGameTag")?)?
            || nonempty(part.get("validInMapTag")?)?
        {
            return Ok(());
        }
        let resource = part.get("resKey")?;
        let candidates = |bundle: Field<'_>, of_trait| {
            selected(&mut bundle.object()?, m, |candidate| {
                source(of_trait, candidate)
            })
        };
        let talent = part.get("addOrOverrideTalentDataBundle")?;
        let trait_data = part.get("overrideTraitDataBundle")?;
        let target = part.get("target")?;
        let own = nonempty(resource.clone())?;
        let brings = ["TRAIT", "TALENT"].contains(&target.string()?);
        let rule = "require a prefab for the target TRAIT or TALENT, and none for another one";
        resource.require(own == brings, rule)?;
        let prefab = || -> Result<_> {
            Ok(PartPrefab {
                file: resource.file.into(),
                path: resource.path.clone(),
                key: resource.string()?.into(),
            })
        };
        let locked = "require a candidate that the member unlocks for a prefab";
        match target.string()? {
            "DISPLAY" => {}
            // 2FDA514: a later part wins, and so does its prefab, which native adds only with its data
            // (2FDA6B4).
            "TRAIT" | "TRAIT_DATA_ONLY" => {
                let data = candidates(trait_data.clone(), true)?;
                if brings {
                    trait_data.require(data.is_some(), locked)?;
                    self.prefabs.trait_ability = Some(prefab()?);
                }
                self.trait_candidate = data.or(self.trait_candidate.take());
            }
            // 2FDAB48.
            "TALENT_DATA_ONLY" => self.talents.extend(candidates(talent, false)?),
            "TALENT" => {
                let data = candidates(talent.clone(), false)?;
                talent.require(data.is_some(), locked)?;
                let rule = "require one part with the target TALENT";
                target.require(self.prefabs.talent.is_none(), rule)?;
                self.prefabs.talent = Some(prefab()?);
                self.talents.extend(data);
            }
            _ => {
                let rule = "require DISPLAY, TRAIT, TRAIT_DATA_ONLY, TALENT or TALENT_DATA_ONLY";
                return Err(target.reject(rule));
            }
        }
        part.close()
    }
}

/// What the first `potential` ranks add (3B35428).
fn rank_additions(ranks: &Field<'_>, m: &Member) -> Result<Additions> {
    let mut additions = Additions::new();
    for rank in ranks.indexed()?.take(m.potential as usize) {
        let mut rank = rank.object()?;
        let ty = rank.get("type")?;
        match ty.int()? {
            0 => {}
            // It only counts for `requiredPotentialRank`.
            1 => continue,
            _ => return Err(ty.reject("require BUFF (0) or CUSTOM (1)")),
        }
        let mut buff = rank.get("buff")?.object()?;
        rank.ignore(&["description", "equivalentCost"]);
        rank.close()?;
        let mut attributes = buff.get("attributes")?.object()?;
        buff.close()?;
        for name in [
            "abnormalFlags",
            "abnormalImmunes",
            "abnormalAntis",
            "abnormalCombos",
            "abnormalComboImmunes",
        ] {
            let flags = attributes.get(name)?;
            flags.require(is_empty(&flags)?, "require no flags")?;
        }
        for modifier in attributes.get("attributeModifiers")?.indexed()? {
            let mut modifier = modifier.object()?;
            let ty = modifier.get("attributeType")?;
            let n = ty.int()?;
            let slot = ADDITIONS.iter().find(|&&(slot, _)| slot as i32 == n);
            let &(slot, _) = slot.ok_or_else(|| ty.reject(ADDITION_RULE))?;
            let formula = modifier.get("formulaItem")?;
            formula.require(formula.int()? == 0, "require ADDITION (0)")?;
            for name in ["loadFromBlackboard", "fetchBaseValueFromSourceEntity"] {
                let flag = modifier.get(name)?;
                flag.require(!flag.bool()?, "require false")?;
            }
            additions.push((slot, fp_value(&modifier.get("value")?)?));
            modifier.close()?;
        }
        attributes.close()?;
    }
    Ok(additions)
}

/// The phase and level of an UnlockCondition, which compare in this order (44289D4).
fn threshold(condition: &Field<'_>) -> Result<(i64, i64)> {
    let field = |name: &str| {
        let field = Field {
            path: format!("{}.{name}", condition.path),
            value: &condition.value[name],
            file: condition.file,
        };
        nonnegative(&field)
    };
    Ok((field("phase")?, field("level")?))
}

fn nonnegative(field: &Field<'_>) -> Result<i64> {
    let n = field.i64()?;
    field.require(n >= 0, "require a nonnegative integer")?;
    Ok(n)
}

/// The candidate of `bundle` that a member uses, for talents (4428AB4) and traits (4642704).
/// `source` names the one with an index.
/// Phase and level compare in order, and the potential rank is an independent minimum. The client
/// sorts by descending (phase, level, rank) and takes the first unlocked candidate. Its sort is
/// unstable, so equal conditions have no defined winner.
fn selected(
    bundle: &mut Object<'_>,
    m: &Member,
    source: impl FnOnce(usize) -> Source,
) -> Result<Option<CandidateParameters>> {
    let list = bundle.get("candidates")?;
    if list.value.is_null() {
        return Ok(None);
    }
    let mut unlocked = Vec::new();
    for (index, row) in list.indexed()?.enumerate() {
        let member = |name: &str| Field {
            path: format!("{}.{name}", row.path),
            value: &row.value[name],
            file: row.file,
        };
        let unlock = threshold(&member("unlockCondition"))?;
        let rank = nonnegative(&member("requiredPotentialRank"))?;
        if m.position() >= unlock && i64::from(m.potential) >= rank {
            unlocked.push(((unlock, rank), index, row));
        }
    }
    unlocked.sort_by_key(|(order, ..)| Reverse(*order));
    if let [(first, ..), (second, _, row), ..] = &unlocked[..] {
        row.require(first != second, "require distinct unlock conditions")?;
    }
    let first = unlocked.into_iter().next();
    first
        .map(|(_, index, row)| CandidateParameters::read(row, source(index)))
        .transpose()
}

impl CandidateParameters {
    fn read(row: Field<'_>, source: Source) -> Result<Self> {
        let mut row = row.object()?;
        if let Some(modes) = row.optional("validModeIndices") {
            modes.require(modes.value.is_null(), "require null, which is every mode")?;
        }
        let parameters = Self {
            prefab_key: row.get("prefabKey")?.nullable_string()?.map(Into::into),
            range_id: row.get("rangeId")?.nullable_string()?.map(Into::into),
            board: Board {
                source,
                blackboard: Blackboard::read(&row.get("blackboard")?)?,
            },
        };
        row.ignore(&[
            "unlockCondition",
            "requiredPotentialRank",
            "name",
            "description",
            "overrideDescripton",
            "isHideTalent",
            "tokenKey",
            "additionalDescription",
            "displayRangeId",
            "upgradeDescription",
            "talentIndex",
        ]);
        row.close()?;
        Ok(parameters)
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
    pub(super) ranged: Option<bool>,
    pub(super) tags: Option<Arc<[String]>>,
    pub(super) life_reduction: Option<i32>,
    pub(super) not_count_in_total: Option<bool>,
    pub(super) range_radius: Option<f32>,
    pub(super) block_volume: Option<i32>,
    pub(super) stun_immune: Option<bool>,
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
        let mut a = o.get("attributes")?.object()?;
        let mut attributes = [None; Panel::LEN];
        for &(slot, name) in FIELDS {
            let listed = slot != Panel::TAUNT && slot < Panel::EP_DAMAGE_RESISTANCE;
            let value = defined(a.member(name, database || listed)?, fp_value)?;
            attributes[slot] = value.map(|v| write(slot, v));
        }
        let row = Self {
            data,
            layer,
            prefab_key: defined(Some(o.get("prefabKey")?), Field::string)?,
            motion: defined(o.member("motion", database)?, Field::int)?,
            ranged: defined(o.member("applyWay", database)?, ranged)?,
            tags: defined(o.member("enemyTags", database)?, tags)?,
            life_reduction: defined(Some(o.get("lifePointReduce")?), Field::int)?,
            not_count_in_total: defined(o.member("notCountInTotal", database)?, Field::bool)?,
            range_radius: defined(Some(o.get("rangeRadius")?), fp_value)?,
            block_volume: defined(a.member("blockVolume", database)?, Field::int)?,
            stun_immune: defined(Some(a.get("stunImmune")?), Field::bool)?,
            attributes,
            talent: o.get("talentBlackboard")?,
            skills: o.get("skills")?,
            sp_data: o.get("spData")?,
        };
        a.ignore(&[
            "spRecoveryPerSec",
            // Each hides one flag or combination that no buff here can have.
            "silenceImmune",
            "sleepImmune",
            "frozenImmune",
            "levitateImmune",
            "disarmedCombatImmune",
            "fearedImmune",
            "palsyImmune",
            "attractImmune",
            "teleportImmune",
            "groundBoundImmune",
            "isolateImmune",
        ]);
        a.close_enemy()?;
        o.ignore(&[
            "name",
            "description",
            "levelType",
            "numOfExtraDrops",
            "viewRadius",
        ]);
        o.close_enemy()?;
        Ok(row)
    }

    pub(super) fn reject(&self, member: &str, rule: &'static str) -> LoadError {
        unsupported(
            self.data.file,
            &format!("{}.{member}", self.data.path),
            rule,
        )
    }
}

/// Of a SourceApplyWay.
fn ranged(way: &Field<'_>) -> Result<bool> {
    match way.int()? {
        0 | 1 => Ok(false),
        2 | 3 => Ok(true),
        _ => Err(way.shape("NONE (0), MELEE (1), RANGED (2) or ALL (3)")),
    }
}

/// A defined null has no tag (2B7FA5C).
fn tags(list: &Field<'_>) -> Result<Arc<[String]>> {
    if list.value.is_null() {
        return Ok(Arc::default());
    }
    let tag = |tag: Field<'_>| Ok(tag.string()?.to_owned());
    list.indexed()?.map(tag).collect()
}

fn defined<'a, T>(f: Option<Field<'a>>, read: fn(&Field<'a>) -> Result<T>) -> Result<Option<T>> {
    let Some(f) = f else { return Ok(None) };
    let mut o = f.object()?;
    let value = if o.get("m_defined")?.bool()? {
        Some(read(&o.get("m_value")?)?)
    } else {
        o.ignore(&["m_value"]); // Serialized storage is inactive.
        None
    };
    o.close()?;
    Ok(value)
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

    fn parameters(&self, enemy: &str) -> Result<EnemyParameters> {
        let mut talent = Merged::default();
        let mut skills = Vec::new();
        for row in &self.0 {
            if !is_empty(&row.talent)? {
                overlay(&mut talent, &row.talent, row.layer)?;
            }
            if !row.skills.value.is_null() {
                for skill in row.skills.indexed()? {
                    apply_skill(&mut skills, skill, row.layer)?;
                }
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
    let key = row.get("prefabKey")?;
    let skill = EnemySkill {
        prefab_key: key.string()?.into(),
        layer,
        priority: row.get("priority")?.int()?,
        cooldown: row.get("cooldown")?.float()?,
        init_cooldown: row.get("initCooldown")?.float()?,
        sp_cost: row.get("spCost")?.int()?,
        board: None,
    };
    let delta = row.get("blackboard")?;
    row.close()?;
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
        "require skill keys that differ in more than case",
    )?;
    skills.push((skill, board));
    Ok(())
}

impl GameData {
    /// The parameters of an enemy database entry.
    pub(super) fn enemy_parameters(&self, enemy: &str, level: i32) -> Result<EnemyParameters> {
        self.existing_layers(enemy, level)?.parameters(enemy)
    }

    /// The parameters of `enemyDbRefs[]` entry `id`, including its `overwrittenData`.
    pub(super) fn stage_enemy_parameters(
        &self,
        stage_id: &str,
        id: &str,
    ) -> Result<EnemyParameters> {
        let (file, value, _) = self.read_level(stage_id)?;
        let refs = Field {
            file: &file,
            path: "enemyDbRefs".into(),
            value: &value["enemyDbRefs"],
        };
        let mut matches = refs.indexed()?.filter(|r| r.value["id"] == id);
        let (Some(reference), None) = (matches.next(), matches.next()) else {
            return Err(refs.reject("require exactly one reference with the enemy id"));
        };
        let mut reference = reference.object()?;
        let overrides = reference.get("overwrittenData")?;
        let mut layers = if reference.get("useDb")?.bool()? {
            self.existing_layers(id, reference.get("level")?.int()?)?
        } else {
            overrides.require(
                !overrides.value.is_null(),
                "require overwrittenData when useDb is false",
            )?;
            EnemyLayers(Vec::new())
        };
        layers.overwrite(overrides)?;
        layers.parameters(id)
    }

    fn existing_layers(&self, enemy: &str, level: i32) -> Result<EnemyLayers<'_>> {
        let layers = self.enemy_layers(enemy, level)?;
        if layers.database(level).is_none() {
            return Err(unsupported(
                &self.enemy_file,
                enemy,
                "require an enemy database id with an entry at the requested level",
            ));
        }
        Ok(layers)
    }

    /// The database entries of `enemy` up to `level`; none for an unknown id.
    pub(super) fn enemy_layers(&self, enemy: &str, level: i32) -> Result<EnemyLayers<'_>> {
        let mut layers = EnemyLayers(Vec::new());
        let Some(value) = self.enemies.get(enemy) else {
            return Ok(layers);
        };
        let rows = Field {
            file: &self.enemy_file,
            path: format!("{enemy}.value"),
            value,
        };
        for row in rows.indexed()? {
            let mut row = row.object()?;
            let n = row.get("level")?.int()?;
            if n > level {
                break;
            }
            let data = row.get("enemyData")?;
            row.close()?;
            layers
                .0
                .push(EnemyRow::read(data, EnemyLayer::Database(n))?);
        }
        Ok(layers)
    }
}
