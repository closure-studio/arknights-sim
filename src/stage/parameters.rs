use super::Member;
use crate::engine::{Attribute, Blackboard, BlackboardValue, Fp, Panel};
use crate::entity::{ATTRIBUTES, AttributeRow, COMBOS, Change, FLAGS, IMMUNITIES, Masks};
use crate::math::round_int;
use crate::read::Fields;
use crate::read::Rule::{Data, Skills};
use crate::read::{Field, Log, Object, Result, Rows, Unused, every};
use crate::sort::list_sort;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

const CHARACTERS: &str = "excel/character_table.json";
const TOKENS: &str = "excel/token_table.json";
const FORMS: &str = "excel/char_patch_table.json";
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
    /// SpData.CreateFrom 452BE40, of an enemy: one charge.
    pub(super) fn of_enemy(field: Field<'_>) -> Result<Self> {
        let mut o = field.object()?;
        let (sp_type, cost, initial) = (o.int("spType"), o.int("maxSp"), o.int("initSp"));
        let increment = o.get("increment").and_then(|f| fp_value(&f));
        o.close();
        Ok(Self {
            sp_type: sp_type?,
            max_charge_time: 1,
            cost: cost?,
            initial: initial?,
            increment: increment?,
        })
    }

    pub(super) fn read(field: Field<'_>) -> Result<Self> {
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
    /// `overridePrefabKey`, else the ID of the skill (2A4E51C).
    pub signal: String,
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

/// AttributesData, by the number of the AttributeType.
pub(super) type Attributes = [f32; Panel::LEN];

/// The attributes that data have. Entity.Init 27BCC18 replaces that of the recovery of SP with the increment
/// of the SpData, which is 1 without a skill.
pub(super) fn attribute_fields() -> impl Iterator<Item = (usize, &'static AttributeRow)> {
    let rows = ATTRIBUTES.iter();
    let rows = rows.filter(|row| row.attribute != Attribute::SpRecovery);
    rows.map(|row| (row.attribute as usize, row))
}

/// Those of them that every row of a character or an enemy lists. That of a character also has its
/// MaxDeckStackCnt. The constructor of AttributesData gives the others.
pub(super) const LISTED: [Attribute; 15] = [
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
/// AttributesData constructor (434EC74).
pub(super) fn constructed() -> Attributes {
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
pub(super) fn immune(has: impl Fn(usize) -> bool) -> Masks {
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
    /// BattleCharacterData.id, which every form of an operator shares.
    pub(super) id: String,
    pub token_key: Option<String>,
    pub skin: Option<String>,
    pub sub_profession: &'a str,
    pub(super) profession: &'a str,
    pub(super) position: i32,
    pub(super) rarity: u8,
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
    skins: crate::read::Whole,
    characters: Rows,
    token_file: PathBuf,
    tokens: Rows,
    form_file: PathBuf,
    /// By the ID of an operator, its forms. The rows of all but the first are in `forms`.
    infos: Rows,
    forms: Rows,
    skill_file: PathBuf,
    skills: Rows,
    module_file: PathBuf,
    modules: Rows,
    module_level_file: PathBuf,
    module_levels: Rows,
}

impl MemberTables {
    pub(super) fn skill_count(&self, key: &str) -> usize {
        let row = self.characters.get(key);
        row.and_then(|row| row["skills"].as_array())
            .map_or(0, Vec::len)
    }
    pub(super) fn over(&mut self, below: &Self) {
        self.characters.over(&below.characters);
        self.tokens.over(&below.tokens);
        self.infos.over(&below.infos);
        self.forms.over(&below.forms);
        self.skills.over(&below.skills);
        self.modules.over(&below.modules);
        self.module_levels.over(&below.module_levels);
    }
    pub(super) fn open(log: &Log, data_root: &Path) -> Result<Self> {
        let character_file = data_root.join(CHARACTERS);
        let token_file = data_root.join(TOKENS);
        let form_file = data_root.join(FORMS);
        let skill_file = data_root.join(SKILLS);
        let module_file = data_root.join(MODULES);
        let module_level_file = data_root.join(MODULE_LEVELS);
        let characters = log.json(&character_file);
        let patches = log.json(&form_file);
        let skills = log.json(&skill_file);
        let modules = log.json(&module_file);
        let module_levels = log.json(&module_level_file);
        let mut patches = patches?;
        Ok(Self {
            skins: crate::read::Whole::new(data_root.join("excel/skin_table.json")),
            characters: Rows::new(characters?),
            tokens: Rows::new(log.json(&token_file)?),
            token_file,
            infos: Rows::new(patches["infos"].take()),
            forms: Rows::new(patches["patchChars"].take()),
            skills: Rows::new(skills?),
            modules: Rows::new(modules?["equipDict"].take()),
            module_levels: Rows::new(module_levels?),
            character_file,
            form_file,
            skill_file,
            module_file,
            module_level_file,
        })
    }

    /// 2BDA630–72C: `tokenSkinId` of the first entry for this token in the skin of its operator.
    pub(super) fn token_skin(
        &self,
        log: &Log,
        host: &Member,
        token: &str,
    ) -> Result<Option<String>> {
        let Some(id) = &host.skin else {
            return Ok(None);
        };
        let table = Field::root(log, &self.skins.file, self.skins.get(log)?);
        let row = table.object()?.get("charSkins")?.object()?.get(id)?;
        let map = row.object()?.get("tokenSkinMap")?;
        if map.value.is_null() {
            return Ok(None);
        }
        for entry in map.items()? {
            let mut entry = entry.object()?;
            if entry.string("tokenId")? == token {
                let own = entry.get("tokenSkinId")?.nullable_string()?;
                return Ok(own.filter(|id| !id.is_empty()).map(Into::into));
            }
        }
        Ok(None)
    }

    // 2BD8DC8–E70, 414A464: an explicit ID is a charSkins key, not a prefab name.
    fn skin(&self, log: &Log, m: &Member) -> Result<Option<String>> {
        let Some(id) = &m.skin else { return Ok(None) };
        let table = Field::root(log, &self.skins.file, self.skins.get(log)?);
        let mut skins = table.object()?.get("charSkins")?.object()?;
        let row = skins.get(id)?;
        let mut data = row.clone().object()?;
        let owner = data.string("charId")?;
        let form = data
            .get("tmplId")?
            .nullable_string()?
            .filter(|s| !s.is_empty());
        row.require(
            form.unwrap_or(owner) == m.character,
            Data("require a skin of this character and form"),
        )?;
        let mut battle = data.get("battleSkin")?.object()?;
        let overwrite = battle.get("overwritePrefab")?;
        overwrite.require(
            !overwrite.bool()?,
            Data("require a skin without a prefab override"),
        )?;
        let key = battle.get("skinOrPrefabId")?;
        let name = key.string()?;
        key.require(!name.is_empty(), Data("require a battle skin ID"))?;
        Ok((name != "DefaultSkin").then(|| format!("{}_{name}", m.character).to_ascii_lowercase()))
    }

    /// BattleCharacterData.id of a character or of the form of one, the file of its row, and the row
    /// (TryGetCharData 4633324).
    fn character(&self, key: &str) -> Option<(String, &Path, &Value)> {
        if let Some(row) = self.characters.get(key) {
            return Some((key.into(), &self.character_file, row));
        }
        let listed = |info: &Value| {
            let forms = info["tmplIds"].as_array();
            forms.is_some_and(|forms| forms.iter().any(|form| form == key))
        };
        let mut ids = self.infos.keys();
        let id = ids.find(|id| self.infos.get(id).is_some_and(listed))?;
        Some((id.into(), &self.form_file, self.forms.get(key)?))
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
        // 4633488–4633510: only a token gets the second lookup, after CharacterDB.
        let known = self.character(&m.character).or_else(|| {
            if !options.token {
                return None;
            }
            Some((
                m.character.clone(),
                self.token_file.as_path(),
                self.tokens.get(&m.character)?,
            ))
        });
        let (id, table, value) = known.ok_or_else(|| {
            let rule = if options.token {
                "require a character or token_table id"
            } else {
                "require a character_table id or a form of char_patch_table"
            };
            fail("character", rule)
        })?;
        let mut row = Field {
            path: m.character.clone(),
            ..Field::root(log, table, value)
        }
        .object()?;
        let max_potential = row.int("maxPotentialLevel");
        if !options.token && max_potential.is_ok_and(|max| i64::from(m.potential) > i64::from(max))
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
                // 2BD90D0 keeps a serialized level zero; 7104124 uses the first keyframe.
                let (min, rule) = if options.token && m.card == 0 {
                    (0, "require 0 through phase maxLevel")
                } else {
                    (1, "require 1 through phase maxLevel")
                };
                let known = (min..=max).contains(&m.level).then_some(());
                known.ok_or_else(|| fail("level", rule))
            });
            (phase, level)
        });
        // Without a phase and a level nothing says what the member has unlocked.
        let placed = phase.as_ref().map_err(|&e| e).and_then(|(_, level)| *level);
        let skill = self.select(log, m, &mut row, placed, file, options.token);
        let additions = row.get("potentialRanks").and_then(|ranks| {
            if options.token && m.potential == 0 && ranks.value.is_null() {
                Ok(Additions::default())
            } else {
                rank_additions(&ranks, m)
            }
        });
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
        let position = row.mask("position", crate::parts::target::options::BUILDABLE)?;
        let rarity = row.int("rarity")?;
        if !(0..6).contains(&rarity) {
            return Err(row.reject("rarity", Data("require a RarityRank from 0 to 5")));
        }
        row.close();
        let own = phase.map(|(mut phase, _)| {
            let range = phase.get("rangeId").and_then(|id| id.nullable_string());
            let frames = phase
                .get("attributesKeyFrames")
                .and_then(|frames| keyframes(&frames, |data| frame(data, constructed())));
            // 2BD9064.
            let own =
                |key: Option<&str>| key.filter(|key| !key.is_empty()).unwrap_or(&id) == m.character;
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
        // 2BD992C–9964 removes each renamed candidate and appends it to the module list.
        let mut moved = Vec::new();
        for (i, mut choice) in std::mem::take(&mut module.talents).into_iter().enumerate() {
            if overridden.contains(&i) {
                if let Some(key) = &mut choice.data.prefab_key {
                    key.push_str("_override");
                }
                moved.push(choice);
            } else {
                module.talents.push(choice);
            }
        }
        module.talents.extend(moved);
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
            skin: self.skin(log, m)?,
            id,
            token_key,
            sub_profession,
            profession: profession?,
            position,
            rarity: rarity as u8,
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
        let value = self.modules.get(&module.id);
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
        for_token: bool,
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
        let id = slot.get("skillId").and_then(|id| id.nullable_string());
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
        // 2BD8974–89D0: an empty token skill still has an unlock and a possible override.
        let Some(id) = id?.filter(|s| !s.is_empty()) else {
            return if for_token {
                Ok((None, token))
            } else {
                Err(fail("skill", "require a skill slot with a skillId"))
            };
        };
        Ok((
            Some(self.skill(log, m, id, prefab, file, for_token)?),
            token,
        ))
    }

    // 452CC1C: a token inherits the host's level, which can exceed this skill's last level.
    fn skill(
        &self,
        log: &Log,
        m: &Member,
        id: &str,
        prefab: Result<Option<&str>>,
        file: &Path,
        for_token: bool,
    ) -> Result<SkillParameters> {
        let levels = self.skills.get(id).map(|row| &row["levels"]);
        let levels = Field {
            path: format!("{id}.levels"),
            ..Field::root(log, &self.skill_file, levels.unwrap_or(&Value::Null))
        };
        let index = usize::try_from(m.skill_level).ok().map(|n| {
            if for_token {
                n.max(1).min(levels.value.as_array().map_or(0, Vec::len))
            } else {
                n
            }
        });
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
        let prefab = prefab?.filter(|k| !k.is_empty());
        Ok(SkillParameters {
            index: m.skill,
            skill_type: skill_type?,
            prefab_key: prefab.or(own?).map(Into::into),
            signal: prefab.unwrap_or(id).into(),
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
        // 2FDA850, 2FDB190: DISPLAY can repeat a resource but never installs it.
        let rule = "require a prefab for TRAIT or TALENT only (DISPLAY is not installed)";
        resource.require(
            nonempty(&resource)? == brings || name == "DISPLAY",
            Data(rule),
        )?;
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
fn a3_wscoot_display_neither_installs_nor_supplies_the_talent_prefab() {
    let file = Path::new("data/gamedata").join(MODULE_LEVELS);
    let key = "uniequip_002_wscoot";
    let mut module = Log::load(|log| crate::read::Table::new(file.clone()).get(log, key))
        .unwrap()
        .unwrap();
    let member = Member {
        card: 1,
        character: "char_445_wscoot".into(),
        phase: 2,
        level: 40,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        skin: None,
        module: None,
    };
    let read = |value: &Value| {
        Log::load(|log| {
            let mut row = Field::root(log, &file, value).object()?;
            row.int("equipLevel")?;
            ModuleLevel::read(row, &member, Ok(()), (key, 0), &Conversion::default())
        })
    };
    let phase = &mut module["phases"][0];
    let level = read(phase).unwrap();
    assert!(level.prefabs.trait_ability.is_none() && level.trait_candidate.is_none());
    assert_eq!(level.prefabs.talents.len(), 1);
    assert_eq!(level.prefabs.talents[0].key, phase["parts"][0]["resKey"]);
    phase["parts"][1]["resKey"] = Value::Null;
    assert!(
        read(phase)
            .err()
            .unwrap()
            .to_string()
            .contains("parts[1].resKey")
    );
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
        skin: None,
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
        bits("abnormalFlags", &flags)?;
        bits("abnormalAntis", &flags)?;
        bits("abnormalCombos", &combos)?;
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
        Ok(row.attribute)
    });
    let operation = modifier.get("formulaItem").and_then(|f| {
        crate::parts::buff::OPERATIONS
            .get(f.int()? as usize)
            .map(|p| p.1)
            .ok_or_else(|| f.reject(Data("require a FormulaItemType (0..3)")))
    });
    for name in ["loadFromBlackboard", "fetchBaseValueFromSourceEntity"] {
        // 3B358A8: rank modifiers consume the serialized value, never a runtime source.
        modifier.get(name)?.bool()?;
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
/// Phase and level compare in order, and the potential rank is an independent minimum.
/// 4428C48: sort the whole list before filtering, since locked entries can affect the order of ties.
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
    let mut candidates = conditions?;
    list_sort(&mut candidates, |a, b| b.0.cmp(&a.0));
    let mut unlocked = candidates
        .into_iter()
        .filter(|((unlock, rank), ..)| m.position() >= *unlock && i64::from(m.potential) >= *rank);
    let Some((first, index, row)) = unlocked.next() else {
        return Ok(None);
    };
    let source = source(index);
    // EquipTalentDataBundle (44293D8) uses the first match. Keep other bundles' uniqueness check.
    if let Some((second, _, other)) = unlocked.next() {
        let equip_talent = matches!(
            source,
            Source::Module {
                of_trait: false,
                ..
            }
        );
        let rule = Skills("require distinct unlock conditions");
        other.require(first != second || equip_talent, rule)?;
    }
    Selection::read(row, source).map(Some)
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
