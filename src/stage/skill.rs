use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{SkillParameters, SkillType};
use super::prefab::PrefabData;
use super::read::Result;
use crate::engine::Fp;
use crate::entity::{Buff, Modifier};

/// The skill of one member as a battle casts it: by an operation, for SP that comes with time. The
/// cast puts one buff on the operator. Loading builds it and nothing changes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillConfig {
    /// The SP that a cast takes, which is also the most there can be: the skill holds one charge
    /// (452BC28).
    pub cost: i32,
    /// The SP at each deployment.
    pub initial: i32,
    /// SP per second, which replaces the operator's own rate (27BCC18-84).
    pub increment: Fp,
    /// Whether the cast ends a running attack and takes the operator into SKILL.
    pub enters_state: bool,
    /// Whether SP comes in while the buff lasts.
    pub recovers_during_effect: bool,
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
        for (passes, field, rule) in [
            (
                skill.skill_type == SkillType::Manual,
                &*kind,
                "require Manual; passive and automatic skills are unsupported",
            ),
            (skill.duration_type == 0, "durationType", "require NONE (0)"),
            (
                sp.sp_type == 1,
                "spData.spType",
                "require INCREASE_WITH_TIME (1)",
            ),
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
        let modifiers = cast.buff.modifiers.iter().map(|change| {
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
        let buff = Buff {
            key: cast.buff.key.clone(),
            lifetime: Some(entry("duration", cast.buff.lifetime)?),
            modifiers: modifiers.collect::<Result<_>>()?,
            flags: Vec::new(),
        };
        if buff.is_over() {
            return Err(refuse("duration", "require at least 42950 raw (10 us)"));
        }
        Ok(Self {
            cost: sp.cost,
            initial: sp.initial.min(sp.cost),
            increment: Fp::from_float(sp.increment),
            enters_state: cast.enters_state,
            recovers_during_effect: cast.recovers_sp,
            buff,
            mode: cast.buff.mode,
        })
    }
}
