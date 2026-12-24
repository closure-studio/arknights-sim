use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{SkillParameters, SkillType};
use super::prefab::{
    AttackSkill, Broken, Change, HitPrefab, PUSH, PrefabData, SkillKind, Start, Template,
};
use super::talent::{EMPTY, Passive};
use crate::engine::Fp;
use crate::entity::{Buff, HitBuff, Lists, Modifier, Rules};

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
    /// A skill whose ability attacks or heals: a ReplacementSkill, which casts by itself in the place
    /// of an attack, or a CastSkill, which an operation casts.
    Attack {
        /// The skill prefab that has the ability.
        prefab: String,
        /// What its hit multiplies the attack with.
        scale: Fp,
        /// The range of its own trigger or selector. Without one a ReplacementSkill replaces the first
        /// attack that starts, and a CastSkill has the range of the operator, which a heal of the
        /// operator itself does not search.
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

/// What each hit of a skill puts on its target, in this order, with its template, whose nodes are still
/// to be read, and its `independentCharacterSource`.
pub(super) type Hits = Vec<(HitBuff, &'static str, bool)>;

/// What a skill has beside its [`SkillConfig`].
#[derive(Default)]
pub(super) struct Beside {
    /// The buff that follows the effect of each cast.
    pub after: Option<Buff>,
    /// Whether the cast of the buff lasts as long as the buff.
    pub lasts: bool,
    /// How each cast finds whom it marks with its `hits`.
    pub mark: Option<Rules>,
    pub hits: Hits,
}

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
    /// An error names the first field that a battle does not execute.
    pub(super) fn read(prefabs: &PrefabData, skill: &SkillParameters) -> Result<(Self, Beside)> {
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
        let hit = |hit: &HitPrefab| {
            let (buff, template, data) = match hit {
                HitPrefab::Push(data) => {
                    force(board)?;
                    let buff = Buff {
                        key: data.key.clone(),
                        lifetime: Some(Fp::from(0)),
                        modifiers: Vec::new(),
                        flags: Vec::new(),
                    };
                    (buff, PUSH, data)
                }
                HitPrefab::Lasting(template) => (template.with(board)?, EMPTY, &template.buff),
            };
            let passive = Passive {
                group: Some(buff.group()),
                buff,
                lists: Lists::default(),
            };
            let hit = HitBuff {
                passive,
                attached: false,
            };
            Ok((hit, template, data.independent))
        };
        let hits = |buffs: &[HitPrefab]| buffs.iter().map(hit).collect::<Result<Hits>>();
        let mut beside = Beside::default();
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
                    lasts,
                    buff,
                    after,
                    mark,
                } => {
                    let cast = BuffCast::read(skill, *enters_state, buff)?;
                    beside.after = after.as_ref().map(|after| after.with(board)).transpose()?;
                    beside.lasts = *lasts;
                    if let Some((rules, buffs)) = mark {
                        // Its selector would read both: a range of its own and 2AB6D48-60.
                        let range = skill.range_id.as_deref().is_none_or(str::is_empty);
                        require(range, "rangeId", "require none for a mark")?;
                        let most = board.get("max_target").is_none();
                        require(most, "blackboard[max_target]", "require none for a mark")?;
                        beside.mark = Some(rules.clone());
                        beside.hits = hits(buffs)?;
                    }
                    SkillCast::Buff(cast)
                }
                SkillKind::Attack(attack) => {
                    let cast = SkillCast::attack(skill, key, attack)?;
                    beside.hits = hits(&attack.buffs)?;
                    cast
                }
            },
        };
        Ok((config, beside))
    }
}

impl Template {
    /// The buff with this `board`.
    fn with(&self, board: &Blackboard) -> Result<Buff> {
        let key = self.duration;
        let buff = Buff {
            key: self.buff.key.clone(),
            lifetime: Some(number(board, key, self.lifetime)?),
            modifiers: modifiers(&self.buff.modifiers, board)?,
            flags: self.buff.flags.clone(),
        };
        let field = match key {
            "duration" => key.into(),
            _ => format!("blackboard[{key}]"),
        };
        require(!buff.is_over(), &field, LIFETIME)?;
        Ok(buff)
    }
}

/// The number of charges in the description, which no battle code names: SpData has its own.
const SHOWN: &str = "cnt";

/// The entry that the action Knockback reads (327A4BC).
const FORCE: &str = "force";

/// The level of a push: none without an entry.
pub(super) fn force(board: &Blackboard) -> Result<i32> {
    let level = number(board, FORCE, 0.)?;
    let force = level.as_float() as i32;
    let whole = Fp::from(force) == level;
    let field = format!("blackboard[{FORCE}]");
    require(whole, &field, "require a whole number")?;
    Ok(force)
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
    /// That of the attack in the prefab `key`.
    fn attack(skill: &SkillParameters, key: &str, attack: &AttackSkill) -> Result<Self> {
        let board = &skill.board.blackboard;
        let (kind_of, rule, searches) = match &attack.start {
            Start::Replace(search) => {
                let rule = "require Auto for a ReplacementSkill";
                (SkillType::Auto, rule, Some(search.is_some()))
            }
            Start::Cast { .. } => {
                let rule = "require Manual for a CastSkill with an attack or a heal";
                (SkillType::Manual, rule, None)
            }
        };
        require(skill.skill_type == kind_of, &kind(skill), rule)?;
        let read = |key: &str| {
            attack.buffs.iter().any(|hit| match hit {
                HitPrefab::Push(_) => FORCE.eq_ignore_ascii_case(key),
                HitPrefab::Lasting(Template { buff, duration, .. }) => {
                    let mut keys = buff.modifiers.iter().filter_map(|change| change.key);
                    duration.eq_ignore_ascii_case(key) || keys.any(|k| k.eq_ignore_ascii_case(key))
                }
            })
        };
        // The ability does not read it as its cooldown (`_cooldownKey`): only LOAD_FROM_BLACKBOARD
        // does (306B260-84).
        let none = read("duration") || number(board, "duration", 0.)? == Fp::from(0);
        require(
            none,
            "duration",
            "require 0 without a buff that lasts so long",
        )?;
        for (key, _) in board.entries() {
            let own = ["duration", attack.scale, SHOWN];
            let known = read(key) || own.iter().any(|k| k.eq_ignore_ascii_case(key));
            let rule = "require no other entry than those of the attack and its buffs";
            require(known, &format!("blackboard[{key}]"), rule)?;
        }
        let scale = number(board, attack.scale, 1.)?;
        let field = format!("blackboard[{}]", attack.scale);
        let rule = "require a nonnegative number";
        require(scale >= Fp::from(0), &field, rule)?;
        let range_id = skill.range_id.clone();
        let range_id = range_id.filter(|id| searches != Some(false) && !id.is_empty());
        let rule = "require a range for the trigger of the skill";
        let found = searches != Some(true) || range_id.is_some();
        require(found, "rangeId", rule)?;
        Ok(Self::Attack {
            prefab: key.into(),
            scale,
            range_id,
        })
    }
}
