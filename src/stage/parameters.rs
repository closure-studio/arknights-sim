use super::blackboard::Blackboard;
use super::level::ENEMIES;
use super::read::{Dict, Field, Result, json, unsupported};
use super::{GameData, Member};
use serde_json::Value;
use std::cmp::Reverse;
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
    pub trait_candidate: Option<CandidateParameters>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SkillParameters {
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
    pub talent: Option<Board>,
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
    character_file: PathBuf,
    pub(super) characters: Value,
    skill_file: PathBuf,
    skills: Value,
}

/// A member's rows after its phase, level and skill are checked.
pub(super) struct Selection<'a> {
    pub(super) phase: &'a Value,
    pub(super) skill: Option<SkillParameters>,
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
    pub(super) fn select(&self, m: &Member, file: &Path) -> Result<Selection<'_>> {
        let c = &self.characters[&m.character];
        let phase = c["phases"]
            .get(m.phase)
            .ok_or_else(|| m.reject(file, "phase", "require an existing evolution phase"))?;
        let max = Field {
            file: &self.character_file,
            path: format!("{}.phases[{}].maxLevel", m.character, m.phase),
            value: &phase["maxLevel"],
        };
        if !(1..=max.int()?).contains(&m.level) {
            return Err(m.reject(file, "level", "require 1 through phase maxLevel"));
        }
        let skill = if m.skill == -1 {
            if m.skill_level != 0 {
                return Err(m.reject(file, "skill_level", "require 0 when skill is -1"));
            }
            None
        } else {
            let slot = usize::try_from(m.skill)
                .ok()
                .and_then(|i| c["skills"].get(i))
                .ok_or_else(|| m.reject(file, "skill", "require -1 or a valid skill index"))?;
            let id = slot["skillId"]
                .as_str()
                .ok_or_else(|| m.reject(file, "skill", "require a skill slot with a skillId"))?;
            Some(self.skill(m, id, file)?)
        };
        Ok(Selection { phase, skill })
    }

    // The client adds specializeLevel to mainSkillLvl (4238150) and reads levels[sum - 1]
    // (452CC1C). It clamps a larger sum; that input is an error here.
    fn skill(&self, m: &Member, id: &str, file: &Path) -> Result<SkillParameters> {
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
        let parameters = SkillParameters {
            duration: row.get("duration")?.float()?,
            range_id: row.get("rangeId")?.nullable_string()?.map(Into::into),
            board: Board {
                source: Source::Skill {
                    id: id.into(),
                    level: m.skill_level,
                },
                blackboard: Blackboard::read(&row.get("blackboard")?)?,
            },
        };
        row.ignore(&[
            "name",
            "description",
            "skillType",
            "durationType",
            "spData",
            "prefabId",
        ]);
        row.close()?;
        Ok(parameters)
    }
}

pub(super) struct Candidate<'a> {
    index: usize,
    order: (i64, i64, i64),
    pub(super) unlocked: bool,
    pub(super) row: Field<'a>,
}

/// The unlock rule of talents and traits (4428AB4, 4642704): phase and level compare in order,
/// and the potential rank is an independent minimum.
pub(super) fn candidates<'a>(list: &Field<'a>, m: &Member) -> Result<Vec<Candidate<'a>>> {
    list.indexed()?
        .enumerate()
        .map(|(index, row)| {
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
            Ok(Candidate {
                index,
                order: (phase, level, rank),
                unlocked: (m.phase as i64, i64::from(m.level)) >= (phase, level)
                    && i64::from(m.potential) >= rank,
                row,
            })
        })
        .collect()
}

// The client sorts by descending (phase, level, rank) and takes the first unlocked candidate.
// Its sort is unstable, so equal conditions have no defined winner.
fn selected<'a>(list: &Field<'a>, m: &Member) -> Result<Option<Candidate<'a>>> {
    if list.value.is_null() {
        return Ok(None);
    }
    let mut unlocked = candidates(list, m)?;
    unlocked.retain(|c| c.unlocked);
    unlocked.sort_by_key(|c| Reverse(c.order));
    if let [first, second, ..] = &unlocked[..] {
        second.row.require(
            first.order != second.order,
            "require distinct unlock conditions",
        )?;
    }
    Ok(unlocked.into_iter().next())
}

impl Candidate<'_> {
    fn read(self, source: Source) -> Result<CandidateParameters> {
        let mut row = self.row.object()?;
        let parameters = CandidateParameters {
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

fn overlay(board: &mut Option<Merged>, delta: &Field<'_>, layer: EnemyLayer) -> Result<()> {
    let (layers, blackboard) = board.get_or_insert_default();
    blackboard.overlay(delta)?;
    layers.push(layer);
    Ok(())
}

fn is_empty(list: &Field<'_>) -> Result<bool> {
    Ok(list.value.is_null() || list.array()?.is_empty())
}

/// EnemyDatabase.ApplyDefinedData (442FA2C). These members have no `m_defined`: an empty list
/// leaves the earlier layer as it is.
#[derive(Default)]
struct EnemyLayers {
    talent: Option<Merged>,
    skills: Vec<(EnemySkill, Option<Merged>)>,
}

impl EnemyLayers {
    fn apply(&mut self, data: Field<'_>, layer: EnemyLayer) -> Result<()> {
        let mut data = data.object()?;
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
                let mut board = board.filter(|(_, b)| !b.entries().is_empty());
                overlay(&mut board, &delta, layer)?;
                board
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
        EnemyParameters {
            talent: self.talent.map(|(layers, blackboard)| Board {
                source: Source::EnemyTalent {
                    enemy: enemy.into(),
                    layers,
                },
                blackboard,
            }),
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
    /// The table parameters of a member. This does not say that a run supports the member.
    pub fn member_parameters(&self, m: &Member) -> Result<MemberParameters> {
        let tables = Tables::open(self, std::slice::from_ref(m))?;
        let file = &tables.character_file;
        let row: &Dict = tables
            .characters
            .get(&m.character)
            .and_then(Value::as_object)
            .ok_or_else(|| m.reject(file, "character", "require a character_table id"))?;
        let field = |name: &str, value| Field {
            file,
            path: format!("{}.{name}", m.character),
            value,
        };
        let max = field("maxPotentialLevel", &row["maxPotentialLevel"]).int()?;
        if i64::from(m.potential) > i64::from(max) {
            return Err(m.reject(file, "potential", "require 0 through maxPotentialLevel"));
        }
        let skill = tables.select(m, file)?.skill;
        let mut talents = Vec::new();
        let list = field("talents", &row["talents"]);
        if !list.value.is_null() {
            for (talent, bundle) in list.indexed()?.enumerate() {
                let list = bundle.object()?.get("candidates")?;
                if let Some(c) = selected(&list, m)? {
                    let source = Source::Talent {
                        character: m.character.clone(),
                        talent,
                        candidate: c.index,
                    };
                    talents.push(c.read(source)?);
                }
            }
        }
        let bundle = field("trait", &row["trait"]);
        let trait_candidate = if bundle.value.is_null() {
            None
        } else {
            selected(&bundle.object()?.get("candidates")?, m)?
                .map(|c| {
                    let source = Source::Trait {
                        character: m.character.clone(),
                        candidate: c.index,
                    };
                    c.read(source)
                })
                .transpose()?
        };
        Ok(MemberParameters {
            skill,
            talents,
            trait_candidate,
        })
    }

    /// The parameters of an enemy database entry: every level up to `level` applies in order.
    pub fn enemy_parameters(&self, enemy: &str, level: i32) -> Result<EnemyParameters> {
        let mut layers = EnemyLayers::default();
        self.database_layers(enemy, level, &mut layers)?;
        Ok(layers.finish(enemy))
    }

    /// The parameters of `enemyDbRefs[]` entry `id`, including its `overwrittenData`.
    pub fn stage_enemy_parameters(&self, stage_id: &str, id: &str) -> Result<EnemyParameters> {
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
