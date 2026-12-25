use super::parameters::{SkillParameters, SkillType};
use super::prefab::{AttackSkill, Cast, PrefabData, SkillKind, Start};
use crate::engine::{Blackboard, Fp};
use crate::entity::{AbilityBuff, BuffData, HitBuff, Rules};
use crate::parts::buff::{Request, check, number};
use crate::read::Rule::{Data, Skills, Targets};
use crate::read::{Faults, Result, every};
use std::sync::Arc;

/// The skill of one member as a battle casts it. Loading builds it and nothing changes it.
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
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
#[derive(Clone, Debug, PartialEq)]
pub struct BuffCast {
    /// Whether it casts by itself as soon as it can, or by an operation.
    pub automatic: bool,
    /// Whether the cast ends a running attack and takes the operator into SKILL.
    pub enters_state: bool,
    /// The skill gives it the board of its level.
    pub buff: Arc<BuffData>,
}

/// Entries that native reads instead of a field of the prefab (2A51D2C, 2A51D58).
const OVERRIDES: [&str; 6] = [
    "skill_max_trigger_time",
    "skill_cost_min_sp",
    // SpData.Init 452BA34: each adds a kind of SP with an increment of its own.
    "INCREASE_WITH_TIME",
    "INCREASE_WHEN_ATTACK",
    "INCREASE_WHEN_TAKEN_DAMAGE",
    "NEVER_USE",
];

/// What a skill has beside its [`SkillConfig`].
#[derive(Default)]
pub(super) struct Beside {
    /// The board of its level, which all its buffs get.
    pub board: Arc<Blackboard>,
    /// The buff that follows the effect of each cast.
    pub after: Option<Arc<BuffData>>,
    /// Whether the cast of the buff lasts as long as the buff.
    pub lasts: bool,
    /// How each cast finds whom it marks with its `hits`.
    pub mark: Option<Rules>,
    /// What each of its hits puts on its target, in this order.
    pub hits: Vec<HitBuff>,
}

/// Finds what a request means, and reports by itself what is wrong with that.
pub(super) type Resolve<'a> = &'a dyn Fn(&Request) -> Result<Arc<BuffData>>;

impl SkillConfig {
    pub(super) fn read(
        f: &Faults<'_>,
        prefabs: &PrefabData,
        skill: &SkillParameters,
        data: Resolve<'_>,
    ) -> Result<(Self, Beside)> {
        // Nothing casts it.
        if skill.skill_type == SkillType::Passive {
            return Err(f.reject(&kind(skill), Skills("require Manual or Auto")));
        }
        let source = SpSource::read(f, skill);
        let board = &skill.board.blackboard;
        for key in OVERRIDES {
            let field = format!("blackboard[{key}]");
            let rule = Skills("require no such entry");
            f.check(!board.has(key), &field, rule);
        }
        let key = skill.prefab_key.as_deref().unwrap_or("null");
        let path = format!("prefab {key}");
        let missing = || f.reject(&path, Data("require this skill prefab"));
        let prefab = prefabs.skill(key).ok_or_else(missing)?;
        let cast = prefab.cast.as_ref();
        let cast = cast.map_err(|broken| f.below(&format!("{path} ")).reject_all(broken))?;
        let mut beside = Beside {
            board: board.clone().into(),
            ..Beside::default()
        };
        let kind = read_cast(f, (skill, key, cast), data, &mut beside);
        let sp = SpConfig {
            cost: skill.sp.cost,
            initial: skill.sp.initial.min(skill.sp.cost),
            source: source?,
            increment: Fp::from_float(skill.sp.increment),
            recovers_during_effect: cast.recovers_sp,
        };
        Ok((Self { sp, cast: kind? }, beside))
    }
}

/// What a `cast` of the prefab `key` does, with what is `beside` it.
fn read_cast(
    f: &Faults<'_>,
    (skill, key, cast): (&SkillParameters, &str, &Cast),
    data: Resolve<'_>,
    beside: &mut Beside,
) -> Result<SkillCast> {
    let board = &skill.board.blackboard;
    match &cast.kind {
        SkillKind::Buff {
            enters_state,
            lasts,
            buff,
            after,
            mark,
        } => {
            let read = |request| {
                let data = data(request)?;
                check(f, &data, &data.join(board)).map(|()| data)
            };
            let (own, next) = (read(buff), after.as_ref().map(read).transpose());
            if let Some((rules, buffs)) = mark {
                // Its selector would read both: a range of its own and 2AB6D48-60.
                let rule = Targets("require none for a mark");
                let range = skill.range_id.as_deref().is_none_or(str::is_empty);
                f.check(range, "rangeId", rule);
                let most = board.number("max_target").is_none();
                f.check(most, "blackboard[max_target]", rule);
                beside.mark = Some(rules.clone());
                beside.hits = hits(f, buffs, data, &beside.board)?;
            }
            let own = own?;
            beside.after = next?;
            beside.lasts = *lasts;
            Ok(SkillCast::Buff(BuffCast {
                automatic: skill.skill_type == SkillType::Auto,
                enters_state: *enters_state,
                buff: own,
            }))
        }
        SkillKind::Attack(attack) => {
            let hits = hits(f, &attack.buffs, data, &beside.board);
            let cast = SkillCast::attack(f, skill, key, attack);
            beside.hits = hits?;
            cast
        }
    }
}

fn hits(
    f: &Faults<'_>,
    buffs: &[Request],
    data: Resolve<'_>,
    board: &Arc<Blackboard>,
) -> Result<Vec<HitBuff>> {
    every(buffs.iter().map(|request| {
        let data = data(request)?;
        check(f, &data, &data.join(board))?;
        let buff = AbilityBuff {
            data,
            board: Arc::clone(board),
        };
        Ok(HitBuff {
            buff,
            attached: false,
        })
    }))
}

fn kind(skill: &SkillParameters) -> String {
    format!("skillType {:?}", skill.skill_type)
}

impl SpSource {
    /// That of a row which a battle executes.
    fn read(f: &Faults<'_>, skill: &SkillParameters) -> Result<Self> {
        let sp = &skill.sp;
        let rule = Skills("require NONE (0)");
        f.check(skill.duration_type == 0, "durationType", rule);
        let rule = Skills("require one charge");
        f.check(sp.max_charge_time == 1, "spData.maxChargeTime", rule);
        let rule = Skills("require positive SP");
        f.check(sp.cost > 0, "spData.spCost", rule);
        let rule = Data("require nonnegative SP");
        f.check(sp.initial >= 0, "spData.initSp", rule);
        f.check(sp.increment >= 0., "spData.increment", rule);
        let mut sources = [Self::Time, Self::Attack, Self::Hit].into_iter();
        let source = sources.find(|&s| s as i32 == sp.sp_type);
        let rule = Skills("require time (1), attacks (2) or damage taken (4)");
        source.ok_or_else(|| f.reject("spData.spType", rule))
    }
}

impl SkillCast {
    /// That of the attack in the prefab `key`.
    fn attack(
        f: &Faults<'_>,
        skill: &SkillParameters,
        key: &str,
        attack: &AttackSkill,
    ) -> Result<Self> {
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
        f.check(skill.skill_type == kind_of, &kind(skill), Skills(rule));
        // Every selector of the skill takes it for its limit (2AB6D48-60). No one asks for any other entry
        // that neither the attack nor the nodes of its buffs read.
        let rule = Targets("require no limit of the targets of an attack");
        let limit = "max_target";
        f.check(!board.has(limit), &format!("blackboard[{limit}]"), rule);
        let range_id = skill.range_id.clone();
        let range_id = range_id.filter(|id| searches != Some(false) && !id.is_empty());
        let found = searches != Some(true) || range_id.is_some();
        let rule = Data("require a range for the trigger of the skill");
        f.check(found, "rangeId", rule);
        let scale = number(f, board, attack.scale, 1.)?;
        let field = format!("blackboard[{}]", attack.scale);
        let rule = Data("require a nonnegative number");
        f.check(scale >= Fp::from(0), &field, rule);
        Ok(Self::Attack {
            prefab: key.into(),
            scale,
            range_id,
        })
    }
}
