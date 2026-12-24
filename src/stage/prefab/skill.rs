use super::combat::{ATK_SCALE, Basic, Class, Owner, Problem, awakes};
use super::common::{MARK, PARALLEL, mark, parallel};
use super::modes::ModeIndices;
use super::search::{rules, search};
use super::*;
use crate::entity::{Attribute, Flag, Operation, Rules};

/// AttributeType: the blackboard key of a modifier is the name of its enum member, in any case
/// (2740418), and its number is the panel slot.
pub(in crate::stage) const ATTRIBUTES: [(Attribute, &str); 10] = [
    (Attribute::MaxHp, "max_hp"),
    (Attribute::Atk, "atk"),
    (Attribute::Def, "def"),
    (Attribute::Res, "magic_resistance"),
    (Attribute::AttackSpeed, "attack_speed"),
    (Attribute::BaseAttackTime, "base_attack_time"),
    (Attribute::HpRecovery, "hp_recovery_per_sec"),
    (
        Attribute::HpRecoveryByMaxHp,
        "hp_recovery_per_sec_by_max_hp_ratio",
    ),
    (Attribute::TauntLevel, "taunt_level"),
    (Attribute::BlockCnt, "block_cnt"),
];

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

/// A field below the skill record and the rule it breaks.
pub(in crate::stage) type Broken = (String, &'static str);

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

/// One AttributeModifier.
pub(in crate::stage) struct Change {
    pub attribute: Attribute,
    pub operation: Operation,
    /// The entry of the board that replaces `value`, for `loadFromBlackboard` (27403D4-46C).
    pub key: Option<&'static str>,
    pub value: f32,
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
    /// Or the first thing in it that no run executes.
    pub(in crate::stage) cast: std::result::Result<Cast, Broken>,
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
            cast: cast(h, skill),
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

/// Names the field below `path`.
pub(super) fn at(path: &str) -> impl Fn(Problem) -> Broken {
    move |(field, rule)| (format!("{path}{field}"), rule)
}

pub(super) const EFFECTS: &str = "Torappu.Battle.Abilities.UberEffectEmitter";

fn cast(h: &Hierarchy<'_>, skill: &Component<'_>) -> std::result::Result<Cast, Broken> {
    let read = match skill.name {
        "Torappu.Battle.CastSkill" if has(h, &[MELEE_ATTACK, RANGED_ATTACK]) => strike_skill,
        "Torappu.Battle.CastSkill" if has(h, &[HEAL]) => heal_skill,
        "Torappu.Battle.CastSkill" => buff_skill,
        "Torappu.Battle.ReplacementSkill" => attack_skill,
        _ => return Err((skill.name.into(), "require CastSkill or ReplacementSkill")),
    };
    let kind = read(h, skill)?;
    let recovers = "_allowSpRecoveryWhenAffecting";
    let recovers = skill.data.flag(recovers).map_err(|_| (recovers, FLAG));
    Ok(Cast {
        recovers_sp: recovers.map_err(at("BasicSkill."))? != 0,
        kind,
    })
}

const FLAG: &str = "require a flag";

/// The only component of one of `classes` beside the skill, which must be on the root. None but
/// `shown` may stand beside it.
fn only<'h, 'a>(
    h: &'h Hierarchy<'a>,
    skill: &Component<'_>,
    classes: &[&str],
    shown: &[&str],
    [others, one]: [&'static str; 2],
) -> std::result::Result<&'h Component<'a>, Broken> {
    let mut components = h.components.values().filter(|c| c.id != skill.id);
    let known = |c: &&Component<'_>| {
        classes.contains(&c.name)
            || shown.contains(&c.name)
            || ["Transform", EFFECTS].contains(&c.name)
    };
    if let Some(other) = components.find(|c| !known(c)) {
        return Err((other.name.into(), others));
    }
    let mut abilities = h.components.values().filter(|c| classes.contains(&c.name));
    match (abilities.next(), abilities.next()) {
        (Some(ability), None) if ability.owner == 0 => Ok(ability),
        _ => Err((classes.join(" or "), one)),
    }
}

/// The ability must receive the board as it is.
pub(super) fn no_prefix(ability: &Slot<'_, '_>) -> std::result::Result<(), Problem> {
    let missing = ("_metadata", "require ability metadata");
    let metadata = ability.get("_metadata").map_err(|_| missing)?;
    let prefix = metadata.unset(&["blackboardPrefix"]);
    prefix.map_err(|(_, rule)| ("_metadata.blackboardPrefix", rule))
}

pub(super) const ACTIVE: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
pub(super) const AFTER: &str = "Torappu.Battle.Abilities.BuffAfterAffecting";

/// What an ActiveBuffAbility needs, whatever casts it. Returns whether it has `_waitForCasting`.
pub(super) fn active(d: &Slot<'_, '_>) -> std::result::Result<bool, Problem> {
    d.flags(ABILITY)?;
    // Without the wait nothing reads the other field (303C8BC-E8).
    let lasts = d.flags(&[("_waitForCasting", 1)]).is_ok();
    d.flags(&[
        ("_waitForAttackEvent", i32::from(!lasts)),
        ("_waitForCasting", i32::from(lasts)),
    ])?;
    d.unset(ABILITY_UNSET)?;
    d.zeroes(&["_preDelay", "_escapeTime"])?;
    Ok(lasts)
}

fn buff_skill(h: &Hierarchy<'_>, skill: &Component<'_>) -> std::result::Result<SkillKind, Broken> {
    let rules = [
        "require only an ActiveBuffAbility, a BuffAfterAffecting and effects beside the skill",
        "require exactly one, on the root",
    ];
    let (ability, second) = if has(h, &[PARALLEL]) {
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
        let group = only(h, skill, &[PARALLEL], &shown, beside)?;
        let rule = "require an ActiveBuffAbility and then an AnimatedActionToTargetAbility";
        let [ability, second] = parallel(h, group, true, [ACTIVE, MARK], rule)?;
        let mut abilities = h.components.values();
        let other = abilities
            .find(|c| [ACTIVE, MARK].contains(&c.name) && ![ability.id, second.id].contains(&c.id));
        if let Some(other) = other {
            return Err((other.name.into(), "require only those that the group names"));
        }
        (ability, Some(second))
    } else {
        (only(h, skill, &[ACTIVE], &[AFTER], rules)?, None)
    };
    let ability = &ability.data;
    let follows = h.components.values().any(|c| c.name == AFTER);
    let after = follows.then(|| only(h, skill, &[AFTER], &[ACTIVE], rules));
    let after = after.transpose()?;

    let enters_state = cast_skill(&skill.data, false).map_err(at("CastSkill."))?;

    let path = at("ActiveBuffAbility.");
    let lasts = active(ability).map_err(&path)?;
    if lasts && enters_state {
        let rule = "require 0 with _waitForCasting";
        return Err(at("CastSkill.")(("_switchToState", rule)));
    }
    if second.is_some() && !lasts {
        return Err(path(("_waitForCasting", "require 1 in a group")));
    }
    no_prefix(ability).map_err(&path)?;
    let undeadable = &[gives(6, Flag::Undeadable)];
    let buff = only_buff(ability, "ActiveBuffAbility.", |d| template(d, undeadable))?;
    let after = after.map(|c| {
        let check = c.data.flags(&[("_onlyCheckOnStopAffect", 0)]);
        check.map_err(at("BuffAfterAffecting."))?;
        only_buff(&c.data, "BuffAfterAffecting.", |d| stun(d, &buff.buff.key))
    });
    Ok(SkillKind::Buff {
        enters_state,
        lasts,
        after: after.transpose()?,
        buff,
        mark: second.map(|second| mark(h, second)).transpose()?,
    })
}

/// What a CastSkill needs, whatever its ability, and whether or not it is `aimed`. Returns whether it
/// enters SKILL.
fn cast_skill(d: &Slot<'_, '_>, aimed: bool) -> std::result::Result<bool, Problem> {
    d.flags(BASIC_SKILL)?;
    d.flags(CAST_SKILL)?;
    d.flags(&[
        ("_allowNoTarget", i32::from(!aimed)),
        ("_recoverSpIfNoTarget", i32::from(aimed)),
    ])?;
    d.unset(BASIC_SKILL_UNSET)?;
    if aimed {
        d.flags(&[("_useTriggerInManualMode", 1)])?;
    } else {
        d.unset(&["_trigger"])?;
    }
    let enters = "_switchToState";
    Ok(d.flag(enters).map_err(|_| (enters, FLAG))? != 0)
}

/// What `read` makes of the `_buffs` of the component at `path`, which must be one.
fn only_buff(
    d: &Slot<'_, '_>,
    path: &str,
    read: impl Fn(&Slot<'_, '_>) -> std::result::Result<Template, Problem>,
) -> std::result::Result<Template, Broken> {
    let one = || at(path)(("_buffs", "require exactly one buff"));
    let buffs = d.get("_buffs").map_err(|_| one())?;
    let mut buffs = buffs.elements().map_err(|_| one())?;
    let (Some(buff), None) = (buffs.next(), buffs.next()) else {
        return Err(one());
    };
    read(&buff).map_err(at(&format!("{path}_buffs[0].")))
}

/// The buff that comes after the one with the key `first`, which may last one update longer. A
/// stunned operator casts nothing, so it is gone before the next one comes.
fn stun(d: &Slot<'_, '_>, first: &str) -> std::result::Result<Template, Problem> {
    let template = template(d, &[gives(0, Flag::Stunned)])?;
    if template.mode.is_some() {
        return Err(("templateKey", "require empty"));
    }
    let BuffData {
        key,
        modifiers,
        flags,
        ..
    } = &template.buff;
    if key == first {
        return Err(("buffKey", "require another key than the first buff"));
    }
    if !modifiers.is_empty() {
        return Err(("attributes.attributeModifiers", "require none"));
    }
    if flags.is_empty() {
        return Err(("abnormalFlags", "require STUNNED (0)"));
    }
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
fn heal_skill(h: &Hierarchy<'_>, skill: &Component<'_>) -> std::result::Result<SkillKind, Broken> {
    let enters = cast_skill(&skill.data, false).map_err(at("CastSkill."))?;
    if enters {
        return Err(at("CastSkill.")((
            "_switchToState",
            "require 0 with a Heal",
        )));
    }
    const SELF: &str = "Torappu.Battle.SelfSelector";
    let beside = [
        "require only a Heal, its effects and its SelfSelector beside the skill",
        "require exactly one, on the root",
    ];
    let ability = only(h, skill, &[HEAL], &[SELF], beside)?;
    let path = at("Heal.");
    awakes(h, ability.owner).map_err(&path)?;
    no_prefix(&ability.data).map_err(&path)?;
    let basic = Basic::read(h, ability, Class::Heal, Owner::Cast).map_err(&path)?;
    let selector = basic
        .selector
        .and_then(|id| h.components.get(h.ids.get(&id)?));
    if selector.is_none_or(|c| c.name != SELF) {
        return Err(path(("_selector", "require a SelfSelector")));
    }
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
fn strike_skill(
    h: &Hierarchy<'_>,
    skill: &Component<'_>,
) -> std::result::Result<SkillKind, Broken> {
    let trigger = skill.data.get("_trigger");
    let trigger = trigger.and_then(|slot| slot.trigger(h));
    let trigger = trigger.map_err(|_| at("CastSkill.")(("_trigger", "require a trigger")))?;
    let aimed = trigger.is_some();
    let enters = cast_skill(&skill.data, aimed).map_err(at("CastSkill."))?;
    if !enters {
        return Err(at("CastSkill.")((
            "_switchToState",
            "require 1 with an attack",
        )));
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
    let ability = only(h, skill, &[MELEE_ATTACK, RANGED_ATTACK], shown, beside)?;
    let (class, name) = if ability.name == MELEE_ATTACK {
        (Class::MeleeAttack, "MeleeAttack.")
    } else {
        (Class::RangedAttack, "RangedAttack.")
    };
    let (basic, buffs) = attack(h, ability, class, name, Owner::Cast)?;
    if basic.aimed != aimed {
        let rule = "require 0 with the _trigger of the skill, else 1";
        return Err(at(name)(("_allowNoTarget", rule)));
    }
    let rules = if aimed {
        let found = search(h, trigger.as_ref(), true, class, basic.selector);
        found.map_err(at("CastSkill._trigger."))?.1
    } else {
        let path = format!("{name}_selector.");
        rules(h, basic.selector, true, class, true).map_err(at(&path))?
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
    h: &Hierarchy<'_>,
    ability: &Component<'_>,
    class: Class,
    name: &str,
    owner: Owner,
) -> std::result::Result<(Basic, Vec<HitPrefab>), Broken> {
    let d = &ability.data;
    awakes(h, ability.owner).map_err(at(name))?;
    no_prefix(d).map_err(at(name))?;
    let basic = Basic::read(h, ability, class, owner).map_err(at(name))?;
    Ok((basic, hit_buffs(d, class, name)?))
}

/// The `_activeBuffs` of the ability `d` with this `name`, which has the effect of one of this `class`.
pub(super) fn hit_buffs(
    d: &Slot<'_, '_>,
    class: Class,
    name: &str,
) -> std::result::Result<Vec<HitPrefab>, Broken> {
    let list = || at(name)(("_activeBuffs", "require a list of buffs"));
    let buffs = d.get("_activeBuffs").map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    let read = |(i, buff): (usize, Slot<'_, '_>)| {
        hit_buff(&buff, class).map_err(at(&format!("{name}_activeBuffs[{i}].")))
    };
    buffs.map(read).collect()
}

/// A buff that a hit of an attack of this `class` puts on its target.
fn hit_buff(d: &Slot<'_, '_>, class: Class) -> std::result::Result<HitPrefab, Problem> {
    let name = d.value("templateKey").and_then(Value::as_str);
    if let (Some(PUSH), Class::MeleeAttack) = (name, class) {
        // IMMEDIATELY: it ends as soon as it has started (273E858-8A4).
        let fields = [
            ("lifeTimeType", 0),
            ("stripBlackboardParamsWithBuffKey", 0),
            UNNAMED,
        ];
        let buff = BuffData::read(d, &fields, &[])?;
        d.unset(UNNAMED_UNSET)?;
        if !buff.modifiers.is_empty() {
            return Err(("attributes.attributeModifiers", "require none on a push"));
        }
        d.unset(&["blackboard", PRIORITY])?;
        return Ok(HitPrefab::Push(buff));
    }
    let rule = "require empty, or knockback[relative] on a MeleeAttack";
    d.text("templateKey", "empty", rule)?;
    let template = template(d, &[gives(0, Flag::Stunned)])?;
    let known = [
        Attribute::Atk,
        Attribute::Def,
        Attribute::Res,
        Attribute::TauntLevel,
    ];
    let mut changes = template.buff.modifiers.iter();
    if changes.any(|change| !known.contains(&change.attribute)) {
        let rule = "require only changes of ATK, DEF, RES or the taunt level by a hit";
        return Err(("attributes.attributeModifiers", rule));
    }
    Ok(HitPrefab::Lasting(template))
}

fn attack_skill(
    h: &Hierarchy<'_>,
    skill: &Component<'_>,
) -> std::result::Result<SkillKind, Broken> {
    let path = at("ReplacementSkill.");
    let d = &skill.data;
    d.flags(BASIC_SKILL).map_err(&path)?;
    d.flags(REPLACEMENT_SKILL).map_err(&path)?;
    d.unset(BASIC_SKILL_UNSET).map_err(&path)?;
    let trigger = d.get("_trigger").and_then(|slot| slot.trigger(h));
    let trigger =
        trigger.map_err(|_| path(("_trigger", "require a trigger of this prefab or null")))?;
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
    let ability = only(h, skill, &[RANGED_ATTACK, RANGED_HEAL], searches, rules)?;
    let (class, scale, (basic, buffs)) = if ability.name == RANGED_ATTACK {
        let (class, name) = (Class::RangedAttack, "RangedAttack.");
        let read = attack(h, ability, class, name, Owner::Skill)?;
        (class, ATK_SCALE, read)
    } else {
        let path = at("RangedHeal.");
        let class = Class::RangedHeal;
        awakes(h, ability.owner).map_err(&path)?;
        no_prefix(&ability.data).map_err(&path)?;
        let basic = Basic::read(h, ability, class, Owner::Skill).map_err(&path)?;
        (class, "heal_scale", (basic, Vec::new()))
    };
    // Without a trigger it takes the target of the attack, which a heal cannot.
    let search = match (class, &trigger) {
        (Class::RangedAttack, None) => None,
        _ => {
            let found = search(h, trigger.as_ref(), true, class, None);
            Some(found.map_err(at("ReplacementSkill._trigger."))?.1)
        }
    };
    Ok(SkillKind::Attack(AttackSkill {
        basic,
        scale,
        buffs,
        start: Start::Replace(search),
    }))
}

fn template(d: &Slot<'_, '_>, known: &[Known]) -> std::result::Result<Template, Problem> {
    let flags = [
        ("stripBlackboardParamsWithBuffKey", 0),
        ("disableOverride", 0),
        ("lifeTimeType", 1),
        UNNAMED,
    ];
    let buff = BuffData::read(d, &flags, known)?;
    d.unset(UNNAMED_UNSET)?;
    d.unset(&[PRIORITY])?;
    let mode = match d.value("templateKey").and_then(Value::as_str) {
        Some("empty") => {
            d.unset(&["blackboard"])?;
            None
        }
        Some("switch_mode") => {
            let rule = "require only the index of a mode";
            Some(held_mode(d).ok_or(("blackboard", rule))?)
        }
        _ => return Err(("templateKey", "require empty or switch_mode")),
    };
    let lifetime = d.bits("lifeTime");
    let lifetime = lifetime.map_err(|_| ("lifeTime", "require a number"))?;
    let duration = match d.value("durationKey").and_then(Value::as_str) {
        Some("" | "duration") => "duration",
        Some("stun") => "stun",
        // The ability, its selector and its shots read the same board (2689A34-AC), each its own keys,
        // such as the `max_target` of the selector (2AB6D48-60).
        _ => return Err(("durationKey", "require none, duration or stun")),
    };
    Ok(Template {
        buff,
        duration,
        lifetime: f32::from_bits(lifetime),
        mode,
    })
}

impl BuffData {
    /// `fields` are those that depend on what has the buff, and `known` the flags and the immunities
    /// that a run executes there.
    pub(super) fn read(
        d: &Slot<'_, '_>,
        fields: &[(&'static str, i32)],
        known: &[Known],
    ) -> std::result::Result<Self, Problem> {
        d.flags(BUFF)?;
        d.flags(fields)?;
        d.unset(BUFF_UNSET)?;
        if d.bits("triggerInterval").ok() != Some((-1f32).to_bits()) {
            return Err(("triggerInterval", "require default (-1)"));
        }
        let key = d.value("buffKey").and_then(Value::as_str);
        let word = |key: &&str| !key.is_empty() && !key.contains(|c: char| c <= ' ');
        let key = key.filter(word).ok_or(("buffKey", "require one word"))?;
        let list = "attributes.attributeModifiers";
        let attributes = d.get("attributes");
        let attributes = attributes.map_err(|_| (list, "require a list of modifiers"))?;
        attributes.unset(FLAGS_UNSET)?;
        let independent = d.flag("independentCharacterSource");
        let independent =
            independent.map_err(|_| ("independentCharacterSource", "require a flag"))?;
        Ok(Self {
            key: key.into(),
            independent: independent != 0,
            flags: abnormal_flags(&attributes, known)?,
            modifiers: modifiers(&attributes)?,
        })
    }
}

fn abnormal_flags(
    attributes: &Slot<'_, '_>,
    known: &[Known],
) -> std::result::Result<Vec<Flag>, Problem> {
    let mut flags = Vec::new();
    for list in [FLAGS, IMMUNE, COMBO_IMMUNE] {
        let broken = (list, "require only what this buff can give");
        let numbers = attributes.value(list).and_then(Value::as_array);
        for number in numbers.ok_or(broken)? {
            let is = |(of, known, _): &&Known| *of == list && number.as_u64() == Some(*known);
            flags.extend(known.iter().find(is).ok_or(broken)?.2);
        }
    }
    Ok(flags)
}

fn modifiers(attributes: &Slot<'_, '_>) -> std::result::Result<Vec<Change>, Problem> {
    let list = "attributes.attributeModifiers";
    let unreadable = (list, "require a list of modifiers");
    let modifiers = attributes
        .get("attributeModifiers")
        .map_err(|_| unreadable)?;
    let modifiers = modifiers.elements().map_err(|_| unreadable)?;
    let change = |m: Slot<'_, '_>| {
        m.flags(&[("fetchBaseValueFromSourceEntity", 0)])?;
        let number = |name| m.value(name).and_then(Value::as_u64);
        let slot = number("attributeType");
        let mut known = ATTRIBUTES.into_iter();
        let known = known.find(|(attribute, _)| Some(attribute.slot() as u64) == slot);
        let rule = "require an attribute that a modifier can change";
        let (attribute, key) = known.ok_or(("attributeType", rule))?;
        let operation = match number("formulaItem") {
            Some(0) => Operation::Addition,
            Some(1) => Operation::Multiplier,
            Some(2) => Operation::FinalAddition,
            Some(3) => Operation::FinalScaler,
            _ => return Err(("formulaItem", "require 0 through 3")),
        };
        let value = m.bits("value").map_err(|_| ("value", "require a number"))?;
        let from_board = number("loadFromBlackboard") == Some(1);
        Ok(Change {
            attribute,
            operation,
            key: from_board.then_some(key),
            value: f32::from_bits(value),
        })
    };
    modifiers.map(change).collect()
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
