use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{SkillParameters, SkillType};
use super::prefab::{PrefabData, SkillKind};
use super::read::Result;
use crate::engine::Fp;
use crate::entity::{Buff, Modifier};

/// The skill of one member as a battle casts it. Loading builds it and nothing changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillConfig {
    pub sp: SpConfig,
    pub cast: SkillCast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpConfig {
    /// What a cast takes, which is also the most there can be: the skill holds one charge
    /// (452BC28).
    pub cost: i32,
    /// The SP at each deployment.
    pub initial: i32,
    pub source: SpSource,
    /// SP for each second, or for each event of another source.
    pub increment: Fp,
    /// Whether SP comes in while the skill affects its operator.
    pub recovers_during_effect: bool,
}

impl SpConfig {
    /// The SP per second in the panel of the operator, whose own rate it replaces. It is 1 for a skill
    /// that gets none for the time (452BB78-BD4, 27BCC24-84).
    pub(super) fn rate(&self) -> Fp {
        match self.source {
            SpSource::Time => self.increment,
            SpSource::Attack | SpSource::Hit => Fp::from(1),
        }
    }
}

/// What gives SP: the bits of SpType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpSource {
    Time = 1,
    /// Each cast of the operator whose spell comes.
    Attack = 2,
    /// Each hit on the operator that is not cancelled.
    Hit = 4,
}

/// What a cast does, by the class of the skill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillCast {
    /// CastSkill.
    Buff(BuffCast),
    /// ReplacementSkill, which casts by itself: its ability takes the place of an attack.
    Attack {
        /// The skill prefab that has the ability.
        prefab: String,
        /// What its hit multiplies the attack with.
        scale: Fp,
        /// The range of its own trigger. Without one it replaces the first attack that starts.
        range_id: Option<String>,
    },
}

/// The cast that puts one buff on the operator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffCast {
    /// Whether it casts by itself as soon as it can, or by an operation.
    pub automatic: bool,
    /// Whether the cast ends a running attack and takes the operator into SKILL.
    pub enters_state: bool,
    pub buff: Buff,
    /// The mode that the operator is in while the buff lasts.
    pub mode: Option<usize>,
}

/// Entries that native reads instead of a field of the prefab (2A51D2C, 2A51D58).
const OVERRIDES: [&str; 2] = ["skill_max_trigger_time", "skill_cost_min_sp"];

/// The number under `key`, or `absent` without such an entry.
fn number(board: &Blackboard, key: &str, absent: f32) -> std::result::Result<Fp, &'static str> {
    let value = match board.get(key) {
        Some(BlackboardValue::Number(n)) => *n,
        Some(BlackboardValue::String(_)) => return Err("require a number"),
        None => absent,
    };
    if value.abs() < 2147483648. {
        Ok(Fp::from_float(value))
    } else {
        Err("require binary32 within FP range")
    }
}

impl SkillConfig {
    /// An error names the first field that a battle does not execute.
    pub(super) fn read(
        prefabs: &PrefabData,
        character: &str,
        skill: &SkillParameters,
    ) -> Result<Self> {
        let refuse = |field: &str, rule| {
            let field = format!("{} {field}", skill.board.source);
            prefabs.reject(character, &field, rule)
        };
        let (sp, board) = (&skill.sp, &skill.board.blackboard);
        let kind = format!("skillType {:?}", skill.skill_type);
        if skill.skill_type == SkillType::Passive {
            return Err(refuse(&kind, "require Manual or Auto"));
        }
        let sources = [SpSource::Time, SpSource::Attack, SpSource::Hit];
        let source = sources.into_iter().find(|&s| s as i32 == sp.sp_type);
        let source = source.ok_or_else(|| {
            let rule = "require time (1), attacks (2) or damage taken (4)";
            refuse("spData.spType", rule)
        })?;
        for (passes, field, rule) in [
            (skill.duration_type == 0, "durationType", "require NONE (0)"),
            (
                sp.max_charge_time == 1,
                "spData.maxChargeTime",
                "require one charge",
            ),
            (sp.cost > 0, "spData.spCost", "require positive SP"),
            (sp.initial >= 0, "spData.initSp", "require nonnegative SP"),
            (
                sp.increment >= 0.,
                "spData.increment",
                "require nonnegative SP",
            ),
        ] {
            if !passes {
                return Err(refuse(field, rule));
            }
        }
        if let Some(key) = OVERRIDES.into_iter().find(|key| board.get(key).is_some()) {
            return Err(refuse(
                &format!("blackboard[{key}]"),
                "require no such entry",
            ));
        }

        let key = skill.prefab_key.as_deref().unwrap_or("null");
        let below = |field: &str| format!("prefab {key} {field}");
        let prefab = prefabs.skill(key);
        let prefab =
            prefab.ok_or_else(|| refuse(&format!("prefab {key}"), "require this skill prefab"))?;
        let cast = prefab.cast.as_ref();
        let cast = cast.map_err(|(field, rule)| refuse(&below(field), rule))?;
        let entry = |key: &str, absent| {
            let value = number(board, key, absent);
            value.map_err(|rule| refuse(&format!("blackboard[{key}]"), rule))
        };
        let sp = SpConfig {
            cost: sp.cost,
            initial: sp.initial.min(sp.cost),
            source,
            increment: Fp::from_float(sp.increment),
            recovers_during_effect: cast.recovers_sp,
        };
        let cast = match &cast.kind {
            SkillKind::Buff { enters_state, buff } => {
                let modifiers = buff.modifiers.iter().map(|change| {
                    let value = match change.key {
                        Some(key) => entry(key, change.value)?,
                        None => Fp::from_float(change.value),
                    };
                    Ok(Modifier {
                        attribute: change.attribute,
                        operation: change.operation,
                        value,
                    })
                });
                let mode = buff.mode;
                let buff = Buff {
                    key: buff.key.clone(),
                    lifetime: Some(entry("duration", buff.lifetime)?),
                    modifiers: modifiers.collect::<Result<_>>()?,
                    flags: Vec::new(),
                };
                if buff.is_over() {
                    return Err(refuse("duration", "require at least 42950 raw (10 us)"));
                }
                SkillCast::Buff(BuffCast {
                    automatic: skill.skill_type == SkillType::Auto,
                    enters_state: *enters_state,
                    buff,
                    mode,
                })
            }
            SkillKind::Attack(attack) => {
                if skill.skill_type != SkillType::Auto {
                    return Err(refuse(&kind, "require Auto for a ReplacementSkill"));
                }
                // It is the cooldown of the ability (`_cooldownKey`), which has that of the attack.
                if entry("duration", 0.)? != Fp::from(0) {
                    return Err(refuse("duration", "require 0 for a ReplacementSkill"));
                }
                let known = |key: &str| {
                    [attack.scale, "duration"]
                        .iter()
                        .any(|k| k.eq_ignore_ascii_case(key))
                };
                let mut keys = board.entries().iter().map(|(key, _)| key);
                if let Some(key) = keys.find(|key| !known(key)) {
                    let rule = "require no other entry than the scale of the attack";
                    return Err(refuse(&format!("blackboard[{key}]"), rule));
                }
                let scale = entry(attack.scale, 1.)?;
                if scale < Fp::from(0) {
                    let field = format!("blackboard[{}]", attack.scale);
                    return Err(refuse(&field, "require a nonnegative number"));
                }
                let range = skill.range_id.clone().filter(|id| !id.is_empty());
                let range_id = match &attack.search {
                    Some(_) => {
                        let rule = "require a range for the trigger of the skill";
                        Some(range.ok_or_else(|| refuse("rangeId", rule))?)
                    }
                    None => None,
                };
                SkillCast::Attack {
                    prefab: key.into(),
                    scale,
                    range_id,
                }
            }
        };
        Ok(Self { sp, cast })
    }
}
