//! Reading a BuffData, whichever file has it, and checking it with a board.
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::entity::{Attribute, BuffData, Change, Flag, LifeType, Operation, Trigger};
use crate::read::Rule::{Attributes, Buffs, Data};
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
/// Those of AbnormalCombo.
const ABNORMAL_COMBO: &[(&str, i32)] = &[("SLEEPING", 0)];
const LIFE_TYPE: &[(&str, i32)] = &[("IMMEDIATELY", 0), ("LIMITED", 1), ("INFINITY", 2)];
const OVERRIDE_TYPE: &[(&str, i32)] = &[("DEFAULT", 0), ("UNIQUE", 2)];
const FORMULA_ITEM: &[(&str, i32)] = &[
    ("ADDITION", 0),
    ("MULTIPLIER", 1),
    ("FINAL_ADDITION", 2),
    ("FINAL_SCALER", 3),
];

/// What no buff of a run can be yet.
const OFF: [&str; 10] = [
    "loadFromDB",
    "isDurableBuff",
    "isDamageMissable",
    "isSilenceable",
    "isStunnable",
    "isFreezable",
    "isLevitatable",
    "isGroundBoundable",
    "overrideOnEventPriority",
    "enableInitDirectionFromSource",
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
    for name in OFF {
        if let Ok(true) = d.truth(name) {
            d.reject(name, Buffs("require false"));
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
    let rule = Buffs("require AUTOMATIC");
    let resistable = d.member("statusResistable", &[("AUTOMATIC", 2)], rule);
    let rule = Buffs("require IMMEDIATELY, LIMITED or INFINITY");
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
    let rule = Buffs("require DEFAULT or UNIQUE");
    let unique = d.member("overrideType", OVERRIDE_TYPE, rule);
    let unique = unique.map(|kind| kind == 2);
    let (most, priority) = (d.whole("maxStackCnt"), d.whole("priority"));
    let priority_keys = d.words("priorityBBKeys");
    // Only a STACK reads the first three, and only an EXTEND the last (274C8B4-274CB58).
    let unread = [
        "refreshRemainingTimeWhenStackMax",
        "clearAllStackCntWhenTimeUp",
        "maxValidStackCnt",
        "takeSnapshotWhenExtend",
    ];
    d.ignore(Unused::Native, &unread);
    d.ignore(Unused::Native, &["onEventPriority"]);
    d.ignore(Unused::Battle, &["audioSignal", "overrideEffectKey"]);
    if let Ok(false) = alone {
        if most.is_ok_and(|most| most != 1) {
            d.reject("maxStackCnt", Buffs("require 1"));
        }
        // Its card would come behind that (273FD14, 273FD8C).
        if matches!((&named, by_card), (Ok(Some(_)), Ok(true))) {
            let rule = Buffs("require false with an overrideKey");
            d.reject("independentCharacterSource", rule);
        }
        // It can bring others in its finish, before it leaves the group.
        let changes = attributes.as_ref().is_some_and(|(_, c)| !c.is_empty());
        if changes && matches!(unique, Ok(true)) {
            let rule = Buffs("require DEFAULT for a buff with modifiers");
            d.reject("overrideType", rule);
        }
    }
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
        unique: unique?,
        by_card: by_card?,
        priority: priority.map(|priority| (priority >= 0).then_some(priority))?,
        priority_keys: priority_keys?,
    })
}

/// Its periodic trigger. One that triggers IMMEDIATELY has none, and native reads nothing else then
/// (273F900).
fn trigger(d: &mut dyn Fields, rule: crate::read::Rule) -> Result<Option<Trigger>> {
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

/// The `blackboard` of a buff. An entry with a `valueStr` is that string.
fn own_board(d: &mut dyn Fields) -> Result<Blackboard> {
    let mut entries = Vec::new();
    d.each("blackboard", &mut |entry| {
        let (key, text) = (entry.word("key")?, entry.word("valueStr")?);
        entries.push((key, text, entry.real("value")?));
        Ok(())
    })?;
    let mut board = Blackboard::default();
    for (key, text, number) in entries {
        let key = key.filter(|key| key.is_ascii() && !board.has(key));
        let rule = Data("require distinct ASCII keys");
        let key = key.ok_or_else(|| d.reject("blackboard", rule))?;
        let value = text.map_or(BlackboardValue::Number(number), BlackboardValue::String);
        board.put(&key, value);
    }
    Ok(board)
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
    if data.life == LifeType::Limited && data.lifetime(board) < Fp::EN5 {
        let key = data.duration_key();
        let field = match board.number(key) {
            Some(_) => field(key),
            None => "lifeTime".into(),
        };
        return Err(f.reject(&field, Data("require at least 42950 raw (10 us)")));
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
