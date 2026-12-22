use super::blackboard::{Blackboard, BlackboardValue};
use super::level::{ENEMIES, defined};
use super::read::{Field, Object, Result, json, unsupported};
use super::{GameData, Member};
use serde_json::Value;
use std::cmp::Reverse;
use std::fmt;
use std::path::{Path, PathBuf};

const CHARACTERS: &str = "excel/character_table.json";
const SKILLS: &str = "excel/skill_table.json";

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
    /// The duration that a skill's `_writeDurationToAttackBlackboard` copies (2A516CC).
    SkillDuration {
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
            Self::SkillDuration { id, level } => write!(f, "{id} level {level} duration"),
            Self::Talent {
                character,
                talent,
                candidate,
            } => write!(f, "{character}.talents[{talent}].candidates[{candidate}]"),
            Self::Trait {
                character,
                candidate,
            } => write!(f, "{character}.trait.candidates[{candidate}]"),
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
    /// The selected candidate of each talent with one unlocked, in table order.
    pub talents: Vec<CandidateParameters>,
    /// With a prefab key it is a talent. Without one its board only goes to the character's
    /// `_traitAbility`, and to nothing if that is null (2B6D520).
    pub trait_candidate: Option<CandidateParameters>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillParameters {
    /// Position in the character's skills.
    pub index: i32,
    /// The skill's own prefab: `overridePrefabKey`, else the level's `prefabId` (452CCE8).
    pub prefab_key: Option<String>,
    pub duration: f32,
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

/// The tables that describe squad members.
pub(super) struct Tables {
    pub(super) character_file: PathBuf,
    pub(super) characters: Value,
    skill_file: PathBuf,
    skills: Value,
}

impl Tables {
    pub(super) fn open(data: &GameData, members: &[Member]) -> Result<Self> {
        let character_file = data.root.join(CHARACTERS);
        let skill_file = data.root.join(SKILLS);
        Ok(Self {
            characters: json(&character_file)?,
            skills: if members.iter().any(|m| m.skill != -1) {
                json(&skill_file)?
            } else {
                Value::Null
            },
            character_file,
            skill_file,
        })
    }

    /// `file` names the input that lists the member.
    pub(super) fn member(&self, m: &Member, file: &Path) -> Result<MemberParameters> {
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
        let skill = self.select(m, &mut row, file)?;
        let mut talents = Vec::new();
        let list = row.get("talents")?;
        if !list.value.is_null() {
            for (talent, bundle) in list.indexed()?.enumerate() {
                let list = bundle.object()?.get("candidates")?;
                if let Some((candidate, row)) = selected(&list, m)? {
                    let character = m.character.clone();
                    talents.push(CandidateParameters::read(
                        row,
                        Source::Talent {
                            character,
                            talent,
                            candidate,
                        },
                    )?);
                }
            }
        }
        let bundle = row.get("trait")?;
        let trait_candidate = if bundle.value.is_null() {
            None
        } else {
            selected(&bundle.object()?.get("candidates")?, m)?
                .map(|(candidate, row)| {
                    let character = m.character.clone();
                    CandidateParameters::read(
                        row,
                        Source::Trait {
                            character,
                            candidate,
                        },
                    )
                })
                .transpose()?
        };
        Ok(MemberParameters {
            skill,
            talents,
            trait_candidate,
        })
    }

    /// The skill of a member whose phase and level exist.
    fn select(
        &self,
        m: &Member,
        c: &mut Object<'_>,
        file: &Path,
    ) -> Result<Option<SkillParameters>> {
        let phase = c.get("phases")?.indexed()?.nth(m.phase);
        let phase =
            phase.ok_or_else(|| m.reject(file, "phase", "require an existing evolution phase"))?;
        let max = phase.object()?.get("maxLevel")?.int()?;
        if !(1..=max).contains(&m.level) {
            return Err(m.reject(file, "level", "require 1 through phase maxLevel"));
        }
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
            prefab_key: prefab.filter(|k| !k.is_empty()).or(own).map(Into::into),
            duration,
            range_id: row.get("rangeId")?.nullable_string()?.map(Into::into),
            board: Board {
                source: Source::Skill {
                    id: id.into(),
                    level: m.skill_level,
                },
                blackboard,
            },
        };
        row.ignore(&["name", "description", "skillType", "durationType", "spData"]);
        row.close()?;
        Ok(parameters)
    }
}

/// The index and row of the candidate a member uses, for talents (4428AB4) and traits (4642704).
/// Phase and level compare in order, and the potential rank is an independent minimum. The client
/// sorts by descending (phase, level, rank) and takes the first unlocked candidate. Its sort is
/// unstable, so equal conditions have no defined winner.
fn selected<'a>(list: &Field<'a>, m: &Member) -> Result<Option<(usize, Field<'a>)>> {
    if list.value.is_null() {
        return Ok(None);
    }
    let mut unlocked = Vec::new();
    for (index, row) in list.indexed()?.enumerate() {
        let threshold = |value: &'a Value, name: &str| {
            let field = Field {
                path: format!("{}.{name}", row.path),
                value,
                file: row.file,
            };
            let n = field.i64()?;
            field.require(n >= 0, "require a nonnegative integer")?;
            Ok(n)
        };
        let unlock = &row.value["unlockCondition"];
        let phase = threshold(&unlock["phase"], "unlockCondition.phase")?;
        let level = threshold(&unlock["level"], "unlockCondition.level")?;
        let rank = threshold(&row.value["requiredPotentialRank"], "requiredPotentialRank")?;
        if (m.phase as i64, i64::from(m.level)) >= (phase, level) && i64::from(m.potential) >= rank
        {
            unlocked.push(((phase, level, rank), index, row));
        }
    }
    unlocked.sort_by_key(|(order, ..)| Reverse(*order));
    if let [(first, ..), (second, _, row), ..] = &unlocked[..] {
        row.require(first != second, "require distinct unlock conditions")?;
    }
    Ok(unlocked
        .into_iter()
        .next()
        .map(|(_, index, row)| (index, row)))
}

impl CandidateParameters {
    fn read(row: Field<'_>, source: Source) -> Result<Self> {
        let mut row = row.object()?;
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

/// EnemyDatabase.ApplyDefinedData (442FA2C). The lists have no `m_defined`: an empty one leaves
/// the earlier layer as it is.
#[derive(Default)]
struct EnemyLayers {
    prefab_key: Option<String>,
    talent: Merged,
    skills: Vec<(EnemySkill, Option<Merged>)>,
}

impl EnemyLayers {
    fn apply(&mut self, data: Field<'_>, layer: EnemyLayer) -> Result<()> {
        let mut data = data.object()?;
        if let Some(key) = defined(data.get("prefabKey")?, Field::string)? {
            self.prefab_key = Some(key.into());
        }
        let talent = data.get("talentBlackboard")?;
        if !is_empty(&talent)? {
            overlay(&mut self.talent, &talent, layer)?;
        }
        let skills = data.get("skills")?;
        if !skills.value.is_null() {
            for row in skills.indexed()? {
                self.skill(row, layer)?;
            }
        }
        Ok(())
    }

    // _ApplySkillData (4430BD8): a listed skill replaces the one with its exact key and moves to
    // the end; two nonempty boards merge. A key repeated inside one list follows the same rule.
    fn skill(&mut self, row: Field<'_>, layer: EnemyLayer) -> Result<()> {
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
        let earlier = self
            .skills
            .iter()
            .position(|(s, _)| s.prefab_key == skill.prefab_key)
            .map(|i| self.skills.remove(i).1);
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
            !self
                .skills
                .iter()
                .any(|(s, _)| s.prefab_key.eq_ignore_ascii_case(&skill.prefab_key)),
            "require skill keys that differ in more than case",
        )?;
        self.skills.push((skill, board));
        Ok(())
    }

    fn finish(self, enemy: &str) -> EnemyParameters {
        let (layers, blackboard) = self.talent;
        EnemyParameters {
            prefab_key: self.prefab_key.unwrap_or_else(|| enemy.into()),
            talent: Board {
                source: Source::EnemyTalent {
                    enemy: enemy.into(),
                    layers,
                },
                blackboard,
            },
            skills: self
                .skills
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
        }
    }
}

impl GameData {
    /// The parameters of an enemy database entry: every level up to `level` applies in order.
    pub(super) fn enemy_parameters(&self, enemy: &str, level: i32) -> Result<EnemyParameters> {
        let mut layers = EnemyLayers::default();
        self.database_layers(enemy, level, &mut layers)?;
        Ok(layers.finish(enemy))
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
        let mut layers = EnemyLayers::default();
        let overrides = reference.get("overwrittenData")?;
        if reference.get("useDb")?.bool()? {
            self.database_layers(id, reference.get("level")?.int()?, &mut layers)?;
        } else {
            overrides.require(
                !overrides.value.is_null(),
                "require overwrittenData when useDb is false",
            )?;
        }
        if !overrides.value.is_null() {
            layers.apply(overrides, EnemyLayer::Stage)?;
        }
        Ok(layers.finish(id))
    }

    // EnemyDatabase.GetComputedEnemyData (442F718).
    fn database_layers(&self, enemy: &str, level: i32, layers: &mut EnemyLayers) -> Result<()> {
        let file = self.root.join(ENEMIES);
        let value = self
            .enemies
            .get(enemy)
            .ok_or_else(|| unsupported(&file, enemy, "require an enemy database id"))?;
        let rows = Field {
            file: &file,
            path: format!("{enemy}.value"),
            value,
        };
        rows.require(
            rows.array()?.iter().any(|r| r["level"] == level),
            "require a database entry at the requested level",
        )?;
        for row in rows.indexed()? {
            let mut row = row.object()?;
            let n = row.get("level")?.int()?;
            if n > level {
                break;
            }
            layers.apply(row.get("enemyData")?, EnemyLayer::Database(n))?;
        }
        Ok(())
    }
}
