use super::combat::{ATK_SCALE, Basic, Class, Owner, awakes};
use super::common::{MARK, PARALLEL, mark, parallel, short};
use super::modes::ModeIndices;
use super::search::{rules, search};
use super::*;
use crate::entity::{Attribute, Flag, Operation, Rules};
use crate::parts::buff::{ATTRIBUTES, Change, DURATION};
use crate::read::Rule::{Attributes, Buffs, Skills, Targets};

/// What BasicSkill must have, whatever the class of the skill. Not listed here and below is what only
/// the interface, sounds or silence read, and what native reads only under a listed field.
const BASIC_SKILL: &[(&str, i32)] = &[
    ("_maxTriggerTime", -1),
    ("_limitGlobalTriggerTime", 0),
    ("_hidden", 0),
    ("_canCastWithNoSp", 0),
    ("_canUseInAbnormalState", 0),
    ("_defaultModeIndex", -1),
    ("_attachSignalIds", 0),
    ("_useEscapeTime", 0),
    ("_earlySkillFinishAtAttackFinished", 0),
    ("_stopAffectOnInterrupt", 0),
    ("_playSkillBeginAnim", 0),
];
const BASIC_SKILL_UNSET: &[&str] = &["_extraAbilities", "_availableValidator"];
const CAST_SKILL: &[(&str, i32)] = &[
    ("_uninterruptibleOnAbilityPredelay", 0),
    ("_canSwitchDuringBorn", 1),
    ("_canCastDuringBorn", 1),
    ("_checkHasTargetBeforeDoCast", 0),
    ("_shouldCastLikeAttack", 0),
    ("_isRemoteControlled", 0),
    ("_resetAbilityCooldownWhenCastEnd", 0),
    ("_onlyAvailableWhenTokenValid", 0),
    ("_skipSpCheckInSkillState", 0),
];
const REPLACEMENT_SKILL: &[(&str, i32)] = &[
    ("_cancelIfSearchTargetFailed", 0),
    ("_recoverSpIfTargetDead", 1),
];

const ABILITY: &[(&str, i32)] = &[
    ("_interruptAbilityOnDetach", 0),
    ("_ignoreIfOwnerDead", 0),
    ("_forceAsDmgOrHealAbility", 0),
    ("_interuptIfTargetDead", 0),
    ("_resetCdStrategy", 1),
    ("_updateLifetimeWhenSpellStart", 0),
    ("_checkBuffEarlyFinish", 0),
    ("_ignoreInfiniteBuffCooldown", 0),
    ("_enableUpdateCooldown", 0),
];
const ABILITY_UNSET: &[&str] = &["_selector", "_overrideSignalId", "_passiveBuffs"];

const BUFF: &[(&str, i32)] = &[
    ("loadFromDB", 0),
    ("isDurableBuff", 0),
    ("isDamageMissable", 0),
    ("isSilenceable", 0),
    ("isStunnable", 0),
    ("isFreezable", 0),
    ("isLevitatable", 0),
    ("isGroundBoundable", 0),
    ("overrideType", 0),
    ("maxStackCnt", 1),
    // AUTOMATIC: only a buff with a status is resisted (434F114).
    ("statusResistable", 2),
    ("triggerLifeType", 0),
];
const BUFF_UNSET: &[&str] = &["remainingTimeKey"];
/// Of the buffs of a skill: their group is their key.
const UNNAMED: (&str, i32) = ("priority", -1);
const UNNAMED_UNSET: &[&str] = &["overrideKey"];
/// The entries of the board that make up the priority of a buff.
pub(super) const PRIORITY: &str = "priorityBBKeys";
const FLAGS_UNSET: &[&str] = &["abnormalAntis", "abnormalCombos"];
/// The lists of a buff that a run reads.
const FLAGS: &str = "abnormalFlags";
pub(super) const IMMUNE: &str = "abnormalImmunes";
pub(super) const COMBO_IMMUNE: &str = "abnormalComboImmunes";
/// An entry that a buff can have in one of these lists, and what it does in a run.
pub(super) type Known = (&'static str, u64, Option<Flag>);
/// The flag `number` of a buff.
pub(super) const fn gives(number: u64, flag: Flag) -> Known {
    (FLAGS, number, Some(flag))
}

/// What a skill does.
pub(in crate::stage) struct Cast {
    /// `_allowSpRecoveryWhenAffecting`.
    pub recovers_sp: bool,
    pub kind: SkillKind,
}

/// By the class of the skill.
pub(in crate::stage) enum SkillKind {
    /// CastSkill with one ActiveBuffAbility, which can stand in an AbilityParallelGroup.
    Buff {
        /// `_switchToState`.
        enters_state: bool,
        /// `_waitForCasting`.
        lasts: bool,
        buff: Template,
        /// That of a BuffAfterAffecting.
        after: Option<Template>,
        /// Whom the other ability of the group finds with each cast, and what it puts on them.
        mark: Option<(Rules, Vec<HitPrefab>)>,
    },
    /// A skill whose ability attacks.
    Attack(AttackSkill),
}

pub(in crate::stage) struct AttackSkill {
    pub(super) basic: Basic,
    /// The entry of the board that its hits multiply the attack with.
    pub(in crate::stage) scale: &'static str,
    /// The `_activeBuffs`, which each hit puts on its target in this order.
    pub(in crate::stage) buffs: Vec<HitPrefab>,
    pub(in crate::stage) start: Start,
}

/// The template of a buff that pushes who gets it away from its source.
pub(in crate::stage) const PUSH: &str = "knockback[relative]";

/// A BuffData that a hit puts on its target.
pub(in crate::stage) enum HitPrefab {
    /// One of [`PUSH`].
    Push(BuffData),
    Lasting(Template),
}

/// What starts the ability of an [`AttackSkill`].
#[derive(Clone)]
pub(in crate::stage) enum Start {
    /// ReplacementSkill: it takes the place of an attack, with the rules of its own trigger, if it has
    /// one.
    Replace(Option<Rules>),
    /// CastSkill: an operation.
    Cast {
        /// Those of the selector of the ability. A SelfSelector, which finds the operator itself, has
        /// none.
        rules: Option<Rules>,
        /// Whether a trigger with the same selector must find a target first.
        aimed: bool,
    },
}

/// What a BuffData says whether a skill or a talent has it. Its blackboard is that of the skill or
/// the talent (273F160).
pub(in crate::stage) struct BuffData {
    pub key: String,
    /// `independentCharacterSource`.
    pub independent: bool,
    pub modifiers: Vec<Change>,
    pub flags: Vec<Flag>,
}

/// The BuffData of a skill.
pub(in crate::stage) struct Template {
    pub buff: BuffData,
    /// The entry of the board that has the lifetime: `durationKey`, or `duration` (2743928).
    pub duration: &'static str,
    /// Seconds if the board has no such entry (2743834).
    pub lifetime: f32,
    /// The mode that the template switch_mode holds from the start of the buff to its finish.
    pub mode: Option<usize>,
}

/// The skill component of a skill prefab, and what a cast of it does.
pub(in crate::stage) struct SkillPrefab {
    /// The modes whose slots receive the attack entries of its board (2A57D78).
    attack: ModeIndices,
    /// The modes that take the range of its level (2A53FA4), for slots only if `_rangeIdUsageType`
    /// has ATTACK_OR_COMBAT, which they ask for (2B61E24, 2BCA6F4).
    range: Option<ModeIndices>,
    /// `_writeDurationToAttackBlackboard`.
    pub(in crate::stage) writes_duration: bool,
    pub(in crate::stage) cast: Judged<Cast>,
}

impl SkillPrefab {
    pub(super) fn read(file: &Path, h: &Hierarchy<'_>) -> Result<Self> {
        let mut root = h.components.values().filter(|c| c.owner == 0);
        // Exactly the BasicSkill subclasses serialize it.
        let skill = root
            .find(|c| c.data.value("_maxTriggerTime").is_some())
            .ok_or_else(|| shape(file, "objects[0]".into(), "root skill with _maxTriggerTime"))?;
        let d = &skill.data;
        const ATTACK_OR_COMBAT: u8 = 2;
        let range = ModeIndices::read(d, "_rangeIdModeIndex", "_extraRangeIdModeIndices")?;
        Ok(Self {
            attack: ModeIndices::attack(d)?,
            range: (d.flag("_rangeIdUsageType")? & ATTACK_OR_COMBAT != 0).then_some(range),
            writes_duration: d.flag("_writeDurationToAttackBlackboard")? != 0,
            cast: Faults::read(|f| cast(f, h, skill)),
        })
    }

    pub(in crate::stage) fn attack(&self) -> Option<&AttackSkill> {
        match &self.cast {
            Ok(Cast {
                kind: SkillKind::Attack(attack),
                ..
            }) => Some(attack),
            _ => None,
        }
    }

    pub(in crate::stage) fn feeds(&self, mode: usize) -> bool {
        self.attack.feeds(mode)
    }

    pub(in crate::stage) fn ranges(&self, mode: usize) -> bool {
        self.range.as_ref().is_some_and(|range| range.lists(mode))
    }
}

pub(super) const EFFECTS: &str = "Torappu.Battle.Abilities.UberEffectEmitter";

fn cast(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<Cast> {
    let read = match skill.name {
        "Torappu.Battle.CastSkill" if has(h, &[MELEE_ATTACK, RANGED_ATTACK]) => strike_skill,
        "Torappu.Battle.CastSkill" if has(h, &[HEAL]) => heal_skill,
        "Torappu.Battle.CastSkill" => buff_skill,
        "Torappu.Battle.ReplacementSkill" => attack_skill,
        _ => {
            let rule = Skills("require CastSkill or ReplacementSkill");
            return Err(f.reject(skill.name, rule));
        }
    };
    let kind = read(f, h, skill);
    let recovers = "_allowSpRecoveryWhenAffecting";
    let recovers = flag(&f.below("BasicSkill."), &skill.data, recovers);
    Ok(Cast {
        recovers_sp: recovers?,
        kind: kind?,
    })
}

fn flag(f: &Faults<'_>, d: &Slot<'_, '_>, name: &'static str) -> Checked<bool> {
    let flag = d.flag(name).map(|flag| flag != 0);
    flag.map_err(|_| f.reject(name, Data("require a flag")))
}

/// The only component of one of `classes` beside the skill, which must be on the root. None but
/// `shown` may stand beside it.
fn only<'h, 'a>(
    f: &Faults<'_>,
    h: &'h Hierarchy<'a>,
    skill: &Component<'_>,
    classes: &[&str],
    shown: &[&str],
    [others, one]: [&'static str; 2],
) -> Checked<&'h Component<'a>> {
    for other in h.components.values().filter(|c| c.id != skill.id) {
        let known = classes.contains(&other.name)
            || shown.contains(&other.name)
            || ["Transform", EFFECTS].contains(&other.name);
        f.check(known, other.name, Skills(others));
    }
    let mut abilities = h.components.values().filter(|c| classes.contains(&c.name));
    match (abilities.next(), abilities.next()) {
        (Some(ability), None) if ability.owner == 0 => Ok(ability),
        _ => Err(f.reject(&classes.join(" or "), Skills(one))),
    }
}

/// The ability must receive the board as it is.
pub(super) fn no_prefix(f: &Faults<'_>, ability: &Slot<'_, '_>) {
    match ability.get("_metadata") {
        Ok(metadata) => {
            let f = &f.below("_metadata.");
            metadata.unset(f, Abilities, &["blackboardPrefix"]);
        }
        Err(_) => {
            f.reject("_metadata", Data("require ability metadata"));
        }
    }
}

pub(super) const ACTIVE: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
pub(super) const AFTER: &str = "Torappu.Battle.Abilities.BuffAfterAffecting";

/// What an ActiveBuffAbility needs, whatever casts it. Returns whether it has `_waitForCasting`.
pub(super) fn active(f: &Faults<'_>, d: &Slot<'_, '_>) -> bool {
    d.flags(f, Abilities, ABILITY);
    // Without the wait nothing reads the other field (303C8BC-E8).
    let lasts = d.is("_waitForCasting", 1);
    let flags = &[
        ("_waitForAttackEvent", i32::from(!lasts)),
        ("_waitForCasting", i32::from(lasts)),
    ];
    d.flags(f, Abilities, flags);
    d.unset(f, Abilities, ABILITY_UNSET);
    d.zeroes(f, Abilities, &["_preDelay", "_escapeTime"]);
    lasts
}

fn buff_skill(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<SkillKind> {
    let rules = [
        "require only an ActiveBuffAbility, a BuffAfterAffecting and effects beside the skill",
        "require exactly one, on the root",
    ];
    let abilities = if has(h, &[PARALLEL]) {
        let shown = [
            ACTIVE,
            MARK,
            "Torappu.Battle.SecondaryFilterAdvancedSelector",
            "Torappu.Battle.AutoLoadBoxRange",
        ];
        let beside = [
            "require only an AbilityParallelGroup, its abilities, their selector and effects beside the skill",
            rules[1],
        ];
        let group = only(f, h, skill, &[PARALLEL], &shown, beside);
        group.and_then(|group| {
            let rule = "require an ActiveBuffAbility and then an AnimatedActionToTargetAbility";
            let [ability, second] = parallel(f, h, group, true, [ACTIVE, MARK], rule)?;
            let named = [ability.id, second.id];
            for other in h.components.values() {
                let known = ![ACTIVE, MARK].contains(&other.name) || named.contains(&other.id);
                let rule = Skills("require only those that the group names");
                f.check(known, other.name, rule);
            }
            Ok((ability, Some(second)))
        })
    } else {
        let ability = only(f, h, skill, &[ACTIVE], &[AFTER], rules);
        ability.map(|ability| (ability, None))
    };
    let follows = h.components.values().any(|c| c.name == AFTER);
    let after = follows.then(|| only(f, h, skill, &[AFTER], &[ACTIVE], rules));

    let cast = &f.below("CastSkill.");
    let enters_state = cast_skill(cast, &skill.data, false);
    let (ability, second) = abilities?;
    let own = &f.below("ActiveBuffAbility.");
    let ability = &ability.data;
    let lasts = active(own, ability);
    let enters_state = enters_state?;
    let rule = Skills("require 0 with _waitForCasting");
    cast.check(!(lasts && enters_state), "_switchToState", rule);
    let rule = Skills("require 1 in a group");
    own.check(second.is_none() || lasts, "_waitForCasting", rule);
    no_prefix(own, ability);
    let undeadable = &[gives(6, Flag::Undeadable)];
    let buff = only_buff(own, ability, |f, d| template(f, d, undeadable));
    let mark = second.map(|second| mark(f, h, second)).transpose();
    let buff = buff?;
    let after = after.transpose()?.map(|c| {
        let f = &f.below("BuffAfterAffecting.");
        let flags = &[("_onlyCheckOnStopAffect", 0)];
        c.data.flags(f, Abilities, flags);
        only_buff(f, &c.data, |f, d| stun(f, d, &buff.buff.key))
    });
    Ok(SkillKind::Buff {
        enters_state,
        lasts,
        after: after.transpose()?,
        buff,
        mark: mark?,
    })
}

/// What a CastSkill needs, whatever its ability, and whether or not it is `aimed`. Returns whether it
/// enters SKILL.
fn cast_skill(f: &Faults<'_>, d: &Slot<'_, '_>, aimed: bool) -> Checked<bool> {
    d.flags(f, Skills, BASIC_SKILL);
    d.flags(f, Skills, CAST_SKILL);
    let flags = &[
        ("_allowNoTarget", i32::from(!aimed)),
        ("_recoverSpIfNoTarget", i32::from(aimed)),
    ];
    d.flags(f, Skills, flags);
    d.unset(f, Skills, BASIC_SKILL_UNSET);
    if aimed {
        d.flags(f, Skills, &[("_useTriggerInManualMode", 1)]);
    } else {
        d.unset(f, Skills, &["_trigger"]);
    }
    flag(f, d, "_switchToState")
}

/// What `read` makes of the `_buffs` of the component at `path`, which must be one.
fn only_buff(
    f: &Faults<'_>,
    d: &Slot<'_, '_>,
    read: impl Fn(&Faults<'_>, &Slot<'_, '_>) -> Checked<Template>,
) -> Checked<Template> {
    let one = || f.reject("_buffs", Skills("require exactly one buff"));
    let buffs = d.get("_buffs").map_err(|_| one())?;
    let mut buffs = buffs.elements().map_err(|_| one())?;
    let (Some(buff), None) = (buffs.next(), buffs.next()) else {
        return Err(one());
    };
    read(&f.below("_buffs[0]."), &buff)
}

/// The buff that comes after the one with the key `first`, which may last one update longer. A
/// stunned operator casts nothing, so it is gone before the next one comes.
fn stun(f: &Faults<'_>, d: &Slot<'_, '_>, first: &str) -> Checked<Template> {
    let template = template(f, d, &[gives(0, Flag::Stunned)])?;
    let rule = Skills("require empty");
    f.check(template.mode.is_none(), "templateKey", rule);
    let BuffData {
        key,
        modifiers,
        flags,
        ..
    } = &template.buff;
    let rule = Buffs("require another key than the first buff");
    f.check(key != first, "buffKey", rule);
    let rule = Attributes("require none");
    let list = "attributes.attributeModifiers";
    f.check(modifiers.is_empty(), list, rule);
    let rule = Attributes("require STUNNED (0)");
    f.check(!flags.is_empty(), "attributes.abnormalFlags", rule);
    Ok(template)
}

const MELEE_ATTACK: &str = "Torappu.Battle.Abilities.MeleeAttack";
const RANGED_ATTACK: &str = "Torappu.Battle.Abilities.RangedAttack";
const RANGED_HEAL: &str = "Torappu.Battle.Abilities.RangedHeal";

const HEAL: &str = "Torappu.Battle.Abilities.Heal";

fn has(h: &Hierarchy<'_>, classes: &[&str]) -> bool {
    h.components.values().any(|c| classes.contains(&c.name))
}

/// A CastSkill whose ability heals its own operator by a share of the maximum HP.
fn heal_skill(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<SkillKind> {
    let cast = &f.below("CastSkill.");
    if let Ok(enters) = cast_skill(cast, &skill.data, false) {
        let rule = Skills("require 0 with a Heal");
        cast.check(!enters, "_switchToState", rule);
    }
    const SELF: &str = "Torappu.Battle.SelfSelector";
    let beside = [
        "require only a Heal, its effects and its SelfSelector beside the skill",
        "require exactly one, on the root",
    ];
    let ability = only(f, h, skill, &[HEAL], &[SELF], beside)?;
    let own = &f.below("Heal.");
    awakes(own, h, ability.owner);
    no_prefix(own, &ability.data);
    let basic = Basic::read(own, h, ability, Class::Heal, Owner::Cast)?;
    let selector = basic
        .selector
        .and_then(|id| h.components.get(h.ids.get(&id)?));
    let itself = selector.is_some_and(|c| c.name == SELF);
    own.check(itself, "_selector", Targets("require a SelfSelector"));
    Ok(SkillKind::Attack(AttackSkill {
        basic,
        scale: "heal_scale",
        buffs: Vec::new(),
        start: Start::Cast {
            rules: None,
            aimed: false,
        },
    }))
}

/// A CastSkill whose ability is an attack. One with a trigger is aimed.
fn strike_skill(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<SkillKind> {
    let cast = &f.below("CastSkill.");
    let trigger = skill.data.get("_trigger");
    let trigger = trigger.and_then(|slot| slot.trigger(h));
    let trigger = trigger.map_err(|_| cast.reject("_trigger", Data("require a trigger")))?;
    let aimed = trigger.is_some();
    if let Ok(enters) = cast_skill(cast, &skill.data, aimed) {
        let rule = Skills("require 1 with an attack");
        cast.check(enters, "_switchToState", rule);
    }
    let shown: &[&str] = if aimed {
        &[
            "Torappu.Battle.SelectorTrigger",
            "Torappu.Battle.BlockedOrAdvancedSelector",
            "Torappu.Battle.AutoLoadBoxRange",
        ]
    } else {
        &[
            "Torappu.Battle.AdvancedSelector",
            "Torappu.Battle.SecondaryFilterAdvancedSelector",
            "Torappu.Battle.AutoLoadBoxRange",
        ]
    };
    let beside = [
        "require only a MeleeAttack or RangedAttack, its effects and its selector beside the skill",
        "require exactly one, on the root",
    ];
    let ability = only(f, h, skill, &[MELEE_ATTACK, RANGED_ATTACK], shown, beside)?;
    let class = if ability.name == MELEE_ATTACK {
        Class::MeleeAttack
    } else {
        Class::RangedAttack
    };
    let own = &f.below(&format!("{}.", short(ability.name)));
    let (basic, buffs) = attack(own, h, ability, class, Owner::Cast)?;
    let rule = Skills("require 0 with the _trigger of the skill, else 1");
    own.check(basic.aimed == aimed, "_allowNoTarget", rule);
    let rules = if aimed {
        let f = &cast.below("_trigger.");
        search(f, h, trigger.as_ref(), true, class, basic.selector)?.1
    } else {
        rules(
            &own.below("_selector."),
            h,
            basic.selector,
            true,
            class,
            true,
        )?
    };
    Ok(SkillKind::Attack(AttackSkill {
        basic,
        scale: ATK_SCALE,
        buffs,
        start: Start::Cast {
            rules: Some(rules),
            aimed,
        },
    }))
}

/// The attack `ability` of a skill, with what its hits put on their targets.
fn attack(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    ability: &Component<'_>,
    class: Class,
    owner: Owner,
) -> Checked<(Basic, Vec<HitPrefab>)> {
    let d = &ability.data;
    awakes(f, h, ability.owner);
    no_prefix(f, d);
    let basic = Basic::read(f, h, ability, class, owner);
    let buffs = hit_buffs(f, d, class);
    Ok((basic?, buffs?))
}

/// The `_activeBuffs` of the ability `d`, which has the effect of one of this `class`.
pub(super) fn hit_buffs(f: &Faults<'_>, d: &Slot<'_, '_>, class: Class) -> Checked<Vec<HitPrefab>> {
    let name = "_activeBuffs";
    let list = || f.reject(name, Data("require a list of buffs"));
    let buffs = d.get(name).map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    every(buffs.map(|(i, buff)| hit_buff(&f.below(&format!("{name}[{i}].")), &buff, class)))
}

/// A buff that a hit of an attack of this `class` puts on its target.
fn hit_buff(f: &Faults<'_>, d: &Slot<'_, '_>, class: Class) -> Checked<HitPrefab> {
    let name = d.value("templateKey").and_then(Value::as_str);
    let list = "attributes.attributeModifiers";
    if let (Some(PUSH), Class::MeleeAttack) = (name, class) {
        // IMMEDIATELY: it ends as soon as it has started (273E858-8A4).
        let fields = [
            ("lifeTimeType", 0),
            ("stripBlackboardParamsWithBuffKey", 0),
            UNNAMED,
        ];
        let buff = BuffData::read(f, d, &fields, &[]);
        d.unset(f, Buffs, UNNAMED_UNSET);
        d.unset(f, Buffs, &["blackboard", PRIORITY]);
        let buff = buff?;
        let rule = Attributes("require none on a push");
        f.check(buff.modifiers.is_empty(), list, rule);
        return Ok(HitPrefab::Push(buff));
    }
    let rule = "require empty, or knockback[relative] on a MeleeAttack";
    d.text(f, "templateKey", "empty", Buffs(rule));
    let template = template(f, d, &[gives(0, Flag::Stunned)])?;
    let known = [
        Attribute::Atk,
        Attribute::Def,
        Attribute::Res,
        Attribute::TauntLevel,
    ];
    let mut changes = template.buff.modifiers.iter();
    let all = changes.all(|change| known.contains(&change.attribute));
    let rule = "require only changes of ATK, DEF, RES or the taunt level by a hit";
    f.check(all, list, Attributes(rule));
    Ok(HitPrefab::Lasting(template))
}

fn attack_skill(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<SkillKind> {
    let own = &f.below("ReplacementSkill.");
    let d = &skill.data;
    d.flags(own, Skills, BASIC_SKILL);
    d.flags(own, Skills, REPLACEMENT_SKILL);
    d.unset(own, Skills, BASIC_SKILL_UNSET);
    let trigger = d.get("_trigger").and_then(|slot| slot.trigger(h));
    let rule = Data("require a trigger of this prefab or null");
    let trigger = trigger.map_err(|_| own.reject("_trigger", rule))?;
    let searches: &[_] = match trigger {
        Some(_) => &[
            "Torappu.Battle.SelectorTrigger",
            "Torappu.Battle.AdvancedSelector",
            "Torappu.Battle.AutoLoadBoxRange",
        ],
        None => &[],
    };
    let rules = [
        "require only a RangedAttack or RangedHeal, its effects and its trigger beside the skill",
        "require exactly one, on the root",
    ];
    let classes = &[RANGED_ATTACK, RANGED_HEAL];
    let ability = only(f, h, skill, classes, searches, rules)?;
    let below = &f.below(&format!("{}.", short(ability.name)));
    let (class, scale, read) = if ability.name == RANGED_ATTACK {
        let class = Class::RangedAttack;
        let read = attack(below, h, ability, class, Owner::Skill);
        (class, ATK_SCALE, read)
    } else {
        let class = Class::RangedHeal;
        awakes(below, h, ability.owner);
        no_prefix(below, &ability.data);
        let basic = Basic::read(below, h, ability, class, Owner::Skill);
        (class, "heal_scale", basic.map(|basic| (basic, Vec::new())))
    };
    // Without a trigger it takes the target of the attack, which a heal cannot.
    let search = match (class, &trigger) {
        (Class::RangedAttack, None) => None,
        _ => {
            let f = &own.below("_trigger.");
            Some(search(f, h, trigger.as_ref(), true, class, None)?.1)
        }
    };
    let (basic, buffs) = read?;
    Ok(SkillKind::Attack(AttackSkill {
        basic,
        scale,
        buffs,
        start: Start::Replace(search),
    }))
}

fn template(f: &Faults<'_>, d: &Slot<'_, '_>, known: &[Known]) -> Checked<Template> {
    let flags = [
        ("stripBlackboardParamsWithBuffKey", 0),
        ("disableOverride", 0),
        ("lifeTimeType", 1),
        UNNAMED,
    ];
    let buff = BuffData::read(f, d, &flags, known);
    d.unset(f, Buffs, UNNAMED_UNSET);
    d.unset(f, Buffs, &[PRIORITY]);
    let mode = match d.value("templateKey").and_then(Value::as_str) {
        Some("empty") => {
            d.unset(f, Buffs, &["blackboard"]);
            Ok(None)
        }
        Some("switch_mode") => {
            let rule = Skills("require only the index of a mode");
            let mode = held_mode(d).map(Some);
            mode.ok_or_else(|| f.reject("blackboard", rule))
        }
        _ => {
            let rule = Buffs("require empty or switch_mode");
            Err(f.reject("templateKey", rule))
        }
    };
    let lifetime = d.bits("lifeTime");
    let lifetime = lifetime.map_err(|_| f.reject("lifeTime", Data("require a number")));
    let duration = match d.value("durationKey").and_then(Value::as_str) {
        Some("" | DURATION) => DURATION,
        Some("stun") => "stun",
        // The ability, its selector and its shots read the same board (2689A34-AC), each its own keys,
        // such as the `max_target` of the selector (2AB6D48-60).
        _ => {
            let rule = Buffs("require none, duration or stun");
            return Err(f.reject("durationKey", rule));
        }
    };
    Ok(Template {
        buff: buff?,
        duration,
        lifetime: f32::from_bits(lifetime?),
        mode: mode?,
    })
}

impl BuffData {
    /// `fields` are those that depend on what has the buff, and `known` the flags and the immunities
    /// that a run executes there.
    pub(super) fn read(
        f: &Faults<'_>,
        d: &Slot<'_, '_>,
        fields: &[(&'static str, i32)],
        known: &[Known],
    ) -> Checked<Self> {
        d.flags(f, Buffs, BUFF);
        d.flags(f, Buffs, fields);
        d.unset(f, Buffs, BUFF_UNSET);
        let never = d.bits("triggerInterval").ok() == Some((-1f32).to_bits());
        let rule = Buffs("require default (-1)");
        f.check(never, "triggerInterval", rule);
        let key = d.value("buffKey").and_then(Value::as_str);
        let word = |key: &&str| !key.is_empty() && !key.contains(|c: char| c <= ' ');
        let key = key.filter(word);
        let key = key.ok_or_else(|| f.reject("buffKey", Data("require one word")));
        let independent = flag(f, d, "independentCharacterSource");
        let missing = || f.reject("attributes", Data("require an object"));
        let attributes = d.get("attributes").map_err(|_| missing())?;
        let f = &f.below("attributes.");
        attributes.unset(f, Attributes, FLAGS_UNSET);
        let flags = abnormal_flags(f, &attributes, known);
        let modifiers = modifiers(f, &attributes)?;
        Ok(Self {
            key: key?.into(),
            independent: independent?,
            flags: flags?,
            modifiers,
        })
    }
}

fn abnormal_flags(
    f: &Faults<'_>,
    attributes: &Slot<'_, '_>,
    known: &[Known],
) -> Checked<Vec<Flag>> {
    let lists = [FLAGS, IMMUNE, COMBO_IMMUNE].into_iter();
    let flags = every(lists.map(|list| {
        let rule = Attributes("require only what this buff can give");
        let broken = || f.reject(list, rule);
        let numbers = attributes.value(list).and_then(Value::as_array);
        every(numbers.ok_or_else(broken)?.iter().map(|number| {
            let is = |(of, known, _): &&Known| *of == list && number.as_u64() == Some(*known);
            Ok(known.iter().find(is).ok_or_else(broken)?.2)
        }))
    }));
    Ok(flags?.into_iter().flatten().flatten().collect())
}

fn modifiers(f: &Faults<'_>, attributes: &Slot<'_, '_>) -> Checked<Vec<Change>> {
    let list = "attributeModifiers";
    let unreadable = || f.reject(list, Data("require a list of modifiers"));
    let modifiers = attributes.get(list).map_err(|_| unreadable())?;
    let modifiers = modifiers.elements().map_err(|_| unreadable())?;
    every(modifiers.enumerate().map(|(i, m)| {
        let f = &f.below(&format!("{list}[{i}]."));
        let flags = &[("fetchBaseValueFromSourceEntity", 0)];
        m.flags(f, Attributes, flags);
        let number = |name| m.value(name).and_then(Value::as_u64);
        let slot = number("attributeType");
        let mut known = ATTRIBUTES.into_iter();
        let known = known.find(|(attribute, _)| Some(attribute.slot() as u64) == slot);
        let rule = Attributes("require an attribute that a modifier can change");
        let known = known.ok_or_else(|| f.reject("attributeType", rule));
        let operation = match number("formulaItem") {
            Some(0) => Ok(Operation::Addition),
            Some(1) => Ok(Operation::Multiplier),
            Some(2) => Ok(Operation::FinalAddition),
            Some(3) => Ok(Operation::FinalScaler),
            _ => Err(f.reject("formulaItem", Data("require 0 through 3"))),
        };
        let value = m.bits("value");
        let value = value.map_err(|_| f.reject("value", Data("require a number")));
        let from_board = number("loadFromBlackboard") == Some(1);
        let (attribute, key) = known?;
        Ok(Change {
            attribute,
            operation: operation?,
            key: from_board.then_some(key),
            value: f32::from_bits(value?),
        })
    }))
}

/// The one entry `mode` of the buff's own blackboard.
fn held_mode(d: &Slot<'_, '_>) -> Option<usize> {
    let board = d.get("blackboard").ok()?;
    let mut entries = board.elements().ok()?;
    let (entry, None) = (entries.next()?, entries.next()) else {
        return None;
    };
    let text = |name| entry.value(name).and_then(Value::as_str);
    let mode = f32::from_bits(entry.bits("value").ok()?);
    let valid = text("key") == Some("mode") && text("valueStr") == Some("");
    (valid && mode >= 0. && mode.fract() == 0.).then_some(mode as usize)
}
