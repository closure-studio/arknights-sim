use super::combat::Problem;
use super::modes::ModeIndices;
use super::*;
use crate::entity::{Attribute, Operation};

/// AttributeType: the blackboard key of a modifier is the name of its enum member, in any case
/// (2740418), and its number is the panel slot.
const ATTRIBUTES: [(Attribute, &str); 8] = [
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
];

/// What BasicSkill and CastSkill must have. Not listed is what only the interface, sounds or silence
/// read, and what native reads only under a listed field.
const CAST_SKILL: &[(&str, i32)] = &[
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
    ("_uninterruptibleOnAbilityPredelay", 0),
    ("_canSwitchDuringBorn", 1),
    ("_canCastDuringBorn", 1),
    ("_checkHasTargetBeforeDoCast", 0),
    ("_allowNoTarget", 1),
    ("_shouldCastLikeAttack", 0),
    ("_isRemoteControlled", 0),
    ("_recoverSpIfNoTarget", 0),
    ("_resetAbilityCooldownWhenCastEnd", 0),
    ("_onlyAvailableWhenTokenValid", 0),
    ("_skipSpCheckInSkillState", 0),
];
const CAST_SKILL_UNSET: &[&str] = &["_extraAbilities", "_availableValidator", "_trigger"];

const ABILITY: &[(&str, i32)] = &[
    ("_interruptAbilityOnDetach", 0),
    ("_ignoreIfOwnerDead", 0),
    ("_forceAsDmgOrHealAbility", 0),
    ("_waitForAttackEvent", 1),
    ("_interuptIfTargetDead", 0),
    ("_resetCdStrategy", 1),
    ("_waitForCasting", 0),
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
    ("disableOverride", 0),
    ("overrideType", 0),
    ("maxStackCnt", 1),
    // AUTOMATIC: only a buff with a status is resisted.
    ("statusResistable", 2),
    ("independentCharacterSource", 0),
    ("lifeTimeType", 1),
    ("triggerLifeType", 0),
    ("priority", -1),
    ("stripBlackboardParamsWithBuffKey", 0),
];
const BUFF_UNSET: &[&str] = &[
    "overrideKey",
    "durationKey",
    "remainingTimeKey",
    "priorityBBKeys",
];
const FLAGS_UNSET: &[&str] = &[
    "abnormalFlags",
    "abnormalImmunes",
    "abnormalAntis",
    "abnormalCombos",
    "abnormalComboImmunes",
];

/// A field below the skill record and the rule it breaks.
type Broken = (String, &'static str);

/// What a cast of CastSkill with one ActiveBuffAbility does.
pub(in crate::stage) struct Cast {
    /// `_switchToState`.
    pub enters_state: bool,
    /// `_allowSpRecoveryWhenAffecting`.
    pub recovers_sp: bool,
    pub buff: Template,
}

/// A BuffData, whose blackboard is that of the skill (273F160).
pub(in crate::stage) struct Template {
    pub key: String,
    /// Seconds if the board has no `duration` (2743834).
    pub lifetime: f32,
    pub modifiers: Vec<Change>,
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

    pub(in crate::stage) fn feeds(&self, mode: usize) -> bool {
        self.attack.feeds(mode)
    }

    pub(in crate::stage) fn ranges(&self, mode: usize) -> bool {
        self.range.as_ref().is_some_and(|range| range.lists(mode))
    }
}

fn cast(h: &Hierarchy<'_>, skill: &Component<'_>) -> std::result::Result<Cast, Broken> {
    const ACTIVE_BUFF: &str = "Torappu.Battle.Abilities.ActiveBuffAbility";
    if skill.name != "Torappu.Battle.CastSkill" {
        return Err((skill.name.into(), "require CastSkill"));
    }
    let shown = [
        "Transform",
        ACTIVE_BUFF,
        "Torappu.Battle.Abilities.UberEffectEmitter",
    ];
    let mut others = h.components.values().filter(|c| c.id != skill.id);
    if let Some(other) = others.find(|c| !shown.contains(&c.name)) {
        let rule = "require only an ActiveBuffAbility and its effects beside the skill";
        return Err((other.name.into(), rule));
    }
    let mut abilities = h.components.values().filter(|c| c.name == ACTIVE_BUFF);
    let ability = match (abilities.next(), abilities.next()) {
        (Some(ability), None) if ability.owner == 0 => &ability.data,
        _ => return Err((ACTIVE_BUFF.into(), "require exactly one, on the root")),
    };

    let at = |path: &'static str| move |(field, rule): Problem| (format!("{path}{field}"), rule);
    let path = "CastSkill.";
    let d = &skill.data;
    d.flags(CAST_SKILL).map_err(at(path))?;
    d.unset(CAST_SKILL_UNSET).map_err(at(path))?;
    let flag = |name| d.flag(name).map_err(|_| at(path)((name, "require a flag")));
    let enters_state = flag("_switchToState")? != 0;
    let recovers_sp = flag("_allowSpRecoveryWhenAffecting")? != 0;

    let path = "ActiveBuffAbility.";
    ability.flags(ABILITY).map_err(at(path))?;
    ability.unset(ABILITY_UNSET).map_err(at(path))?;
    let zeroes = ability.zeroes(&["_preDelay", "_escapeTime"]);
    zeroes.map_err(at(path))?;
    let metadata = ability.get("_metadata");
    let metadata = metadata.map_err(|_| at(path)(("_metadata", "require ability metadata")))?;
    let prefix = metadata.unset(&["blackboardPrefix"]);
    prefix.map_err(at("ActiveBuffAbility._metadata."))?;
    let one = at(path)(("_buffs", "require exactly one buff"));
    let buffs = ability.get("_buffs").map_err(|_| one.clone())?;
    let mut buffs = buffs.elements().map_err(|_| one.clone())?;
    let (Some(buff), None) = (buffs.next(), buffs.next()) else {
        return Err(one);
    };
    Ok(Cast {
        enters_state,
        recovers_sp,
        buff: template(&buff).map_err(at("ActiveBuffAbility._buffs[0]."))?,
    })
}

fn template(d: &Slot<'_, '_>) -> std::result::Result<Template, Problem> {
    d.flags(BUFF)?;
    d.unset(BUFF_UNSET)?;
    if d.bits("triggerInterval").ok() != Some((-1f32).to_bits()) {
        return Err(("triggerInterval", "require default (-1)"));
    }
    let key = d.value("buffKey").and_then(Value::as_str);
    let word = |key: &&str| !key.is_empty() && !key.contains(|c: char| c <= ' ');
    let key = key.filter(word).ok_or(("buffKey", "require one word"))?;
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

    let list = "attributes.attributeModifiers";
    let unreadable = (list, "require a list of modifiers");
    let attributes = d.get("attributes").map_err(|_| unreadable)?;
    attributes.unset(FLAGS_UNSET)?;
    let modifiers = attributes
        .get("attributeModifiers")
        .map_err(|_| unreadable)?;
    let modifiers = modifiers.elements().map_err(|_| unreadable)?;
    let modifiers = modifiers.map(|m| {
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
    });
    let lifetime = d.bits("lifeTime");
    let lifetime = lifetime.map_err(|_| ("lifeTime", "require a number"))?;
    Ok(Template {
        key: key.into(),
        lifetime: f32::from_bits(lifetime),
        modifiers: modifiers.collect::<std::result::Result<_, _>>()?,
        mode,
    })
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
