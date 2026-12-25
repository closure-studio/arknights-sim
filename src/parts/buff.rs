//! Reading a BuffData, whichever file has it, and checking it with a board.
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::entity::{
    Attribute, BuffData, Change, Flag, LifeType, Limits, Operation, OverrideType, Trigger,
};
use crate::read::Rule::{self, Abilities, Attributes, Data};
use crate::read::{Faults, Fields, Result, Unused};
use crate::trace::token;

/// AttributeType: the blackboard key of a modifier is the name of its enum member, in any case
/// (2740418), and its number is the panel slot.
pub(crate) const ATTRIBUTES: [(Attribute, &str); 10] = [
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

const FLAGS: &str = "abnormalFlags";
pub(crate) const IMMUNE: &str = "abnormalImmunes";
pub(crate) const COMBO_IMMUNE: &str = "abnormalComboImmunes";
/// An entry that a buff can have in one of these lists, and what it does in a run.
pub(crate) type Known = (&'static str, i32, Option<Flag>);
/// The flag `number` of a buff.
pub(crate) const fn gives(number: i32, flag: Flag) -> Known {
    (FLAGS, number, Some(flag))
}

/// The members of AbnormalFlag that some [`Known`] has.
const ABNORMAL_FLAG: &[(&str, i32)] = &[
    ("STUNNED", 0),
    ("SP_RECOVER_STOPPED", 1),
    ("BLOCK_FREE", 3),
    ("INVINCIBLE", 5),
    ("UNDEADABLE", 6),
    ("HEAL_FREE", 7),
    ("ALLY_TARGET_FREE", 15),
    ("FROZEN", 16),
    ("FORCE_DISARMED", 18),
    ("STUNNED_NO_AMPLIFY_DAMAGE", 19),
];
/// The flags of a unit that a buff can give, by their names there.
pub(crate) const FLAG_NAMES: [(&str, Flag); 8] = [
    ("STUNNED", Flag::Stunned),
    ("SP_RECOVER_STOPPED", Flag::SpRecoverStopped),
    ("BLOCK_FREE", Flag::BlockFree),
    ("INVINCIBLE", Flag::Invincible),
    ("UNDEADABLE", Flag::Undeadable),
    ("HEAL_FREE", Flag::HealFree),
    ("ALLY_TARGET_FREE", Flag::AllyTargetFree),
    ("FORCE_DISARMED", Flag::ForceDisarmed),
];
/// Those of AbnormalCombo.
const ABNORMAL_COMBO: &[(&str, i32)] = &[("SLEEPING", 0)];
const LIFE_TYPE: &[(&str, i32)] = &[("IMMEDIATELY", 0), ("LIMITED", 1), ("INFINITY", 2)];
const OVERRIDE_TYPE: &[(&str, i32)] = &[
    ("DEFAULT", 0),
    ("STACK", 1),
    ("UNIQUE", 2),
    ("EXTEND", 3),
    ("EXTEND_TIME", 4),
];
/// BuffData.OnEventPriority (cs 290036), of which the data also have other numbers.
pub(crate) const EVENT_PRIORITY: &[(&str, i32)] = &[
    ("TITI_DOZE_PRIORITY", -4000),
    ("LOWEST_PRIORITY", -3000),
    ("LOWER_PRIORITY", -2000),
    ("LOW_PRIORITY", -1000),
    ("DEFAULT", 0),
    ("HIGH_PRIORITY", 1000),
    ("HIGHER_PRIORITY", 2000),
];
const FORMULA_ITEM: &[(&str, i32)] = &[
    ("ADDITION", 0),
    ("MULTIPLIER", 1),
    ("FINAL_ADDITION", 2),
    ("FINAL_SCALER", 3),
];

/// What no buff of a run can be yet. The export of buff_table.json has numbers that no member of their
/// enums has.
const OFF: [(&str, Rule); 6] = [
    ("loadFromDB", Data("require false")),
    ("isDamageMissable", Abilities("require false")),
    ("isSilenceable", Attributes("require false")),
    ("isFreezable", Attributes("require false")),
    ("isLevitatable", Attributes("require false")),
    ("isGroundBoundable", Attributes("require false")),
];

/// A number that the original converts to FP.
fn fixed(d: &mut dyn Fields, name: &'static str) -> Result<Fp> {
    let value = d.real(name)?;
    if in_range(value) {
        Ok(Fp::from_float(value))
    } else {
        Err(d.reject(name, Data("require binary32 within FP range")))
    }
}

fn in_range(value: f32) -> bool {
    value.abs() < 2147483648.
}

/// Reads a BuffData, whose flags and immunities must be `known` where it is.
pub(crate) fn read(d: &mut dyn Fields, known: &[Known]) -> Result<BuffData> {
    for (name, rule) in OFF {
        if let Ok(true) = d.truth(name) {
            d.reject(name, rule);
        }
    }
    let key = d.word("buffKey").and_then(|key| {
        let key = key.filter(|key| token(key).is_some());
        key.ok_or_else(|| d.reject("buffKey", Data("require one word")))
    });
    let template = d.word("templateKey").and_then(|template| {
        let missing = || d.reject("templateKey", Data("require a key"));
        template.ok_or_else(missing).map(Some)
    });
    let rule = Attributes("require AUTOMATIC");
    let resistable = d.member("statusResistable", &[("AUTOMATIC", 2)], rule);
    let rule = Data("require IMMEDIATELY, LIMITED or INFINITY");
    let life = d.member("lifeTimeType", LIFE_TYPE, rule);
    let life = life.map(|life| match life {
        0 => LifeType::Immediately,
        1 => LifeType::Limited,
        _ => LifeType::Infinity,
    });
    let lifetime = fixed(d, "lifeTime");
    let (duration_key, remaining_key) = (d.word("durationKey"), d.word("remainingTimeKey"));
    let trigger = trigger(d, rule);
    let strips = d.truth("stripBlackboardParamsWithBuffKey");
    let board = own_board(d);
    let mut attributes = None;
    let below = d.below("attributes", &mut |d| {
        let (flags, changes) = (flags(d, known), changes(d));
        attributes = Some((flags?, changes?));
        Ok(())
    });

    let (alone, named) = (d.truth("disableOverride"), d.word("overrideKey"));
    let by_card = d.truth("independentCharacterSource");
    let limits = limits(d);
    let (refills, empties) = (
        d.truth("refreshRemainingTimeWhenStackMax"),
        d.truth("clearAllStackCntWhenTimeUp"),
    );
    let priority = d.whole("priority");
    let priority_keys = d.words("priorityBBKeys");
    let event_priority = event_priority(d);
    let (durable, stunnable) = (d.truth("isDurableBuff"), d.truth("isStunnable"));
    // Only Entity.AddBuffEffect reads the last one (27BE854).
    let shown = [
        "audioSignal",
        "overrideEffectKey",
        "enableInitDirectionFromSource",
    ];
    d.ignore(Unused::Battle, &shown);
    resistable?;
    below?;
    let (flags, changes) = attributes.expect("the attributes were read");
    Ok(BuffData {
        key: key?,
        template: template?,
        life: life?,
        lifetime: lifetime?,
        duration_key: duration_key?,
        remaining_key: remaining_key?,
        trigger: trigger?,
        strips: strips?,
        board: board?,
        changes,
        flags,
        alone: alone?,
        named: named?,
        limits: limits?,
        refills: refills?,
        empties: empties?,
        by_card: by_card?,
        priority: priority.map(|priority| (priority >= 0).then_some(priority))?,
        priority_keys: priority_keys?,
        event_priority: event_priority?,
        durable: durable?,
        stunnable: stunnable?,
    })
}

/// What its group takes from it, if it is the first one there (274C574, 274C82C).
fn limits(d: &mut dyn Fields) -> Result<Limits> {
    let rule = Data("require one of the five");
    let kind = d.member("overrideType", OVERRIDE_TYPE, rule);
    let (most, valid) = match kind {
        Ok(1) => (d.whole("maxStackCnt"), d.whole("maxValidStackCnt")),
        _ => {
            d.ignore(Unused::Native, &["maxStackCnt", "maxValidStackCnt"]);
            (Ok(1), Ok(-1))
        }
    };
    let snapshot = "takeSnapshotWhenExtend";
    match kind {
        Ok(3) => {
            if let Ok(true) = d.truth(snapshot) {
                d.reject(snapshot, Attributes("require false"));
            }
        }
        _ => d.ignore(Unused::Native, &[snapshot]),
    }
    let kind = match kind? {
        0 => OverrideType::Default,
        1 => OverrideType::Stack,
        2 => OverrideType::Unique,
        3 => OverrideType::Extend,
        _ => OverrideType::ExtendTime,
    };
    let (most, valid) = (most?, valid?);
    Ok(Limits { kind, most, valid })
}

/// Its own `onEventPriority`, which counts only with the flag for it (2BEE4AC).
fn event_priority(d: &mut dyn Fields) -> Result<Option<i32>> {
    let name = "onEventPriority";
    if d.truth("overrideOnEventPriority")? {
        return d.number(name, EVENT_PRIORITY).map(Some);
    }
    d.ignore(Unused::Native, &[name]);
    Ok(None)
}

/// Its periodic trigger. One that triggers IMMEDIATELY has none, and native reads nothing else then
/// (273F900).
fn trigger(d: &mut dyn Fields, rule: Rule) -> Result<Option<Trigger>> {
    let life = d.member("triggerLifeType", LIFE_TYPE, rule);
    if let Ok(0) = life {
        let unread = [
            "triggerCnt",
            "triggerInterval",
            "firstTriggerInterval",
            "waitFirstTriggerInterval",
        ];
        d.ignore(Unused::Native, &unread);
        return Ok(None);
    }
    let count = d.whole("triggerCnt");
    let (interval, first) = (
        fixed(d, "triggerInterval"),
        fixed(d, "firstTriggerInterval"),
    );
    let waits = d.truth("waitFirstTriggerInterval");
    Ok(Some(Trigger {
        count: if life? == 1 { count? } else { -1 },
        interval: interval?,
        first: first?,
        waits: waits?,
    }))
}

/// The `blackboard` of a buff: its entries as they are, also those that share a key. One with a
/// `valueStr` is that string.
fn own_board(d: &mut dyn Fields) -> Result<Blackboard> {
    let mut entries = Vec::new();
    d.each("blackboard", &mut |entry| {
        let (key, text) = (entry.word("key")?, entry.word("valueStr")?);
        entries.push((key, text, entry.real("value")?));
        Ok(())
    })?;
    let entries = entries.into_iter().map(|(key, text, number)| {
        let key = key.filter(|key| key.is_ascii());
        let key = key.ok_or_else(|| d.reject("blackboard", Data("require ASCII keys")))?;
        let value = text.map_or(BlackboardValue::Number(number), BlackboardValue::String);
        Ok((key, value))
    });
    entries.collect()
}

fn flags(d: &mut dyn Fields, known: &[Known]) -> Result<Vec<Flag>> {
    let lists = [
        (FLAGS, ABNORMAL_FLAG),
        (IMMUNE, ABNORMAL_FLAG),
        ("abnormalAntis", ABNORMAL_FLAG),
        ("abnormalCombos", ABNORMAL_COMBO),
        (COMBO_IMMUNE, ABNORMAL_COMBO),
    ];
    let lists = lists.map(|(list, names)| {
        let own = |number: i32| known.iter().find(|k| k.0 == list && k.1 == number);
        let names = names.iter().filter(|(_, number)| own(*number).is_some());
        let names: Vec<_> = names.copied().collect();
        let rule = Attributes("require only what this buff can give");
        let numbers = d.members(list, &names, rule)?;
        let flags = numbers.into_iter().filter_map(|number| own(number)?.2);
        Ok(flags.collect::<Vec<_>>())
    });
    let lists: Vec<_> = lists.into_iter().collect::<Result<_>>()?;
    Ok(lists.concat())
}

fn changes(d: &mut dyn Fields) -> Result<Vec<Change>> {
    let names = ATTRIBUTES.map(|(attribute, key)| (key, attribute.slot() as i32));
    let mut changes = Vec::new();
    d.each("attributeModifiers", &mut |d| {
        let source = "fetchBaseValueFromSourceEntity";
        if let Ok(true) = d.truth(source) {
            d.reject(source, Attributes("require false"));
        }
        let rule = Attributes("require an attribute that a modifier can change");
        let slot = d.member("attributeType", &names, rule);
        let rule = Data("require one of the four");
        let operation = d.member("formulaItem", FORMULA_ITEM, rule);
        let operation = operation.map(|item| match item {
            0 => Operation::Addition,
            1 => Operation::Multiplier,
            2 => Operation::FinalAddition,
            _ => Operation::FinalScaler,
        });
        let (from_board, value) = (d.truth("loadFromBlackboard"), fixed(d, "value"));
        let slot = slot?;
        let named = |(attribute, _): &(Attribute, _)| attribute.slot() as i32 == slot;
        let (attribute, key) = ATTRIBUTES.into_iter().find(named).expect("a known slot");
        changes.push(Change {
            attribute,
            operation: operation?,
            key: from_board?.then_some(key),
            value: value?,
        });
        Ok(())
    })?;
    Ok(changes)
}

/// Whether a run can have a buff of `data` with this `board` of its own, as far as loading knows it.
pub(crate) fn check(f: &Faults<'_>, data: &BuffData, board: &Blackboard) -> Result<()> {
    let field = |key: &str| format!("blackboard[{key}]");
    let times = [data.duration_key(), data.remaining_key()].into_iter();
    let modifiers = data.changes.iter().filter_map(|change| change.key);
    let priority = data.priority_keys.iter().map(String::as_str);
    let triggers = ["interval", "first_trigger_interval"].into_iter();
    let triggers = triggers.filter(|_| data.trigger.is_some());
    for key in times.chain(triggers).chain(modifiers).chain(priority) {
        if board.number(key).is_some_and(|value| !in_range(value)) {
            let rule = Data("require binary32 within FP range");
            return Err(f.reject(&field(key), rule));
        }
    }
    Ok(())
}

/// The number under `key`, or `absent` without such an entry.
pub(crate) fn number(f: &Faults<'_>, board: &Blackboard, key: &str, absent: f32) -> Result<Fp> {
    let value = board.number(key).unwrap_or(absent);
    if in_range(value) {
        Ok(Fp::from_float(value))
    } else {
        let rule = Data("require binary32 within FP range");
        Err(f.reject(&format!("blackboard[{key}]"), rule))
    }
}
