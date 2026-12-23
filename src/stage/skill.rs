use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{SkillParameters, SkillType};
use super::prefab::{AttackSkill, Broken, Change, PrefabData, SkillKind, Template};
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

/// The entry that native takes for the time that a new buff has left, beside its nominal lifetime
/// (273F6FC, 273F898).
pub(super) const REMAINING_TIME: &str = "buff_remaining_time";
/// Entries that native reads instead of a field of the prefab (2A51D2C, 2A51D58).
const OVERRIDES: [&str; 3] = [
    "skill_max_trigger_time",
    "skill_cost_min_sp",
    REMAINING_TIME,
];

type Result<T> = std::result::Result<T, Broken>;

fn require(passes: bool, field: &str, rule: &'static str) -> Result<()> {
    passes.then_some(()).ok_or_else(|| (field.into(), rule))
}

/// The number under `key`, or `absent` without such an entry.
pub(super) fn number(board: &Blackboard, key: &str, absent: f32) -> Result<Fp> {
    let field = format!("blackboard[{key}]");
    let value = match board.get(key) {
        Some(BlackboardValue::Number(n)) => *n,
        Some(BlackboardValue::String(_)) => return Err((field, "require a number")),
        None => absent,
    };
    let rule = "require binary32 within FP range";
    require(value.abs() < 2147483648., &field, rule)?;
    Ok(Fp::from_float(value))
}

/// The modifiers of a buff with this `board`.
pub(super) fn modifiers(changes: &[Change], board: &Blackboard) -> Result<Vec<Modifier>> {
    let modifier = |change: &Change| {
        let value = match change.key {
            Some(key) => number(board, key, change.value)?,
            None => Fp::from_float(change.value),
        };
        Ok(Modifier {
            attribute: change.attribute,
            operation: change.operation,
            value,
        })
    };
    changes.iter().map(modifier).collect()
}

/// Of a buff with an end.
pub(super) const LIFETIME: &str = "require at least 42950 raw (10 us)";

impl SkillConfig {
    /// With the buff that follows the effect of each cast, if there is one. An error names the first
    /// field that a battle does not execute.
    pub(super) fn read(
        prefabs: &PrefabData,
        skill: &SkillParameters,
    ) -> Result<(Self, Option<Buff>)> {
        let active = skill.skill_type != SkillType::Passive;
        require(active, &kind(skill), "require Manual or Auto")?;
        let source = SpSource::read(skill)?;
        let board = &skill.board.blackboard;
        if let Some(key) = OVERRIDES.into_iter().find(|key| board.get(key).is_some()) {
            return Err((format!("blackboard[{key}]"), "require no such entry"));
        }
        let key = skill.prefab_key.as_deref().unwrap_or("null");
        let path = format!("prefab {key}");
        let Some(prefab) = prefabs.skill(key) else {
            return Err((path, "require this skill prefab"));
        };
        let cast = prefab.cast.as_ref();
        let cast = cast.map_err(|(field, rule)| (format!("{path} {field}"), *rule))?;
        let mut follows = None;
        let config = Self {
            sp: SpConfig {
                cost: skill.sp.cost,
                initial: skill.sp.initial.min(skill.sp.cost),
                source,
                increment: Fp::from_float(skill.sp.increment),
                recovers_during_effect: cast.recovers_sp,
            },
            cast: match &cast.kind {
                SkillKind::Buff {
                    enters_state,
                    buff,
                    after,
                } => {
                    let cast = BuffCast::read(skill, *enters_state, buff)?;
                    follows = after.as_ref().map(|after| after.with(board)).transpose()?;
                    SkillCast::Buff(cast)
                }
                SkillKind::Attack(attack) => SkillCast::attack(skill, key, attack)?,
            },
        };
        Ok((config, follows))
    }
}

impl Template {
    /// The buff with this `board`.
    fn with(&self, board: &Blackboard) -> Result<Buff> {
        let key = &self.duration;
        let buff = Buff {
            key: self.buff.key.clone(),
            lifetime: Some(number(board, key, self.lifetime)?),
            modifiers: modifiers(&self.buff.modifiers, board)?,
            flags: self.buff.flags.clone(),
        };
        let field = match key.as_str() {
            "duration" => key.clone(),
            _ => format!("blackboard[{key}]"),
        };
        require(!buff.is_over(), &field, LIFETIME)?;
        Ok(buff)
    }
}

fn kind(skill: &SkillParameters) -> String {
    format!("skillType {:?}", skill.skill_type)
}

impl SpSource {
    /// That of a row which a battle executes.
    fn read(skill: &SkillParameters) -> Result<Self> {
        let sp = &skill.sp;
        let mut sources = [Self::Time, Self::Attack, Self::Hit].into_iter();
        let source = sources.find(|&s| s as i32 == sp.sp_type);
        let rule = "require time (1), attacks (2) or damage taken (4)";
        let source = source.ok_or_else(|| ("spData.spType".into(), rule))?;
        let (one, positive) = (sp.max_charge_time == 1, sp.cost > 0);
        let nonnegative = "require nonnegative SP";
        require(skill.duration_type == 0, "durationType", "require NONE (0)")?;
        require(one, "spData.maxChargeTime", "require one charge")?;
        require(positive, "spData.spCost", "require positive SP")?;
        require(sp.initial >= 0, "spData.initSp", nonnegative)?;
        require(sp.increment >= 0., "spData.increment", nonnegative)?;
        Ok(source)
    }
}

impl BuffCast {
    fn read(skill: &SkillParameters, enters_state: bool, template: &Template) -> Result<Self> {
        Ok(Self {
            automatic: skill.skill_type == SkillType::Auto,
            enters_state,
            buff: template.with(&skill.board.blackboard)?,
            mode: template.mode,
        })
    }
}

impl SkillCast {
    /// That of a ReplacementSkill, whose prefab is `key`.
    fn attack(skill: &SkillParameters, key: &str, attack: &AttackSkill) -> Result<Self> {
        let board = &skill.board.blackboard;
        let automatic = skill.skill_type == SkillType::Auto;
        let rule = "require Auto for a ReplacementSkill";
        require(automatic, &kind(skill), rule)?;
        // It is the cooldown of the ability (`_cooldownKey`), which has that of the attack.
        let none = number(board, "duration", 0.)? == Fp::from(0);
        require(none, "duration", "require 0 for a ReplacementSkill")?;
        let known = [attack.scale, "duration"];
        for (key, _) in board.entries() {
            let known = known.iter().any(|k| k.eq_ignore_ascii_case(key));
            let rule = "require no other entry than the scale of the attack";
            require(known, &format!("blackboard[{key}]"), rule)?;
        }
        let scale = number(board, attack.scale, 1.)?;
        let field = format!("blackboard[{}]", attack.scale);
        let rule = "require a nonnegative number";
        require(scale >= Fp::from(0), &field, rule)?;
        let searches = attack.search.is_some();
        let range_id = skill.range_id.clone();
        let range_id = range_id.filter(|id| searches && !id.is_empty());
        let rule = "require a range for the trigger of the skill";
        require(range_id.is_some() == searches, "rangeId", rule)?;
        Ok(Self::Attack {
            prefab: key.into(),
            scale,
            range_id,
        })
    }
}
