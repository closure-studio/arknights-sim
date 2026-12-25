//! Reading a BuffData, whichever file has it, and checking it with a board.
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::entity::{
    ATTRIBUTES, AttributeRow, BuffData, COMBOS, Change, FLAGS, Flag, LifeType, Limits, Masks,
    Operation, OverrideType, Trigger, flags_in,
};
use crate::read::Rule::{self, Abilities, Attributes, Data};
use crate::read::{Faults, Fields, Result, Unused, every};
use crate::trace::token;

/// The conditions of a unit under which a buff does not act, each by a field of its own.
const STOPPERS: [(&str, Flag); 5] = [
    ("isSilenceable", Flag::Silenced),
    ("isStunnable", Flag::Stunned),
    ("isFreezable", Flag::Frozen),
    ("isLevitatable", Flag::Levitate),
    ("isGroundBoundable", Flag::GroundBound),
];
/// StatusResistable (cs 290029).
const RESISTABLE: &[(&str, i32)] = &[("NO", 0), ("YES", 1), ("AUTOMATIC", 2)];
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
/// FormulaItemType.
pub(crate) const OPERATIONS: [(&str, Operation); 4] = [
    ("ADDITION", Operation::Addition),
    ("MULTIPLIER", Operation::Multiplier),
    ("FINAL_ADDITION", Operation::FinalAddition),
    ("FINAL_SCALER", Operation::FinalScaler),
];

/// What no buff of a run can be yet. The export of buff_table.json has numbers that no member of their
/// enums has.
const OFF: [(&str, Rule); 2] = [
    ("loadFromDB", Data("require false")),
    ("isDamageMissable", Abilities("require false")),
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

/// Reads a BuffData.
pub(crate) fn read(d: &mut dyn Fields) -> Result<BuffData> {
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
    let rule = Data("require NO, YES or AUTOMATIC");
    let resistable = d.member("statusResistable", RESISTABLE, rule);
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
        let (masks, changes) = (masks(d), changes(d));
        attributes = Some((masks?, changes?));
        Ok(())
    });

    let (alone, named) = (d.truth("disableOverride"), d.word("overrideKey"));
    let by_card = d.truth("independentCharacterSource");
    let limits = limits(d);
    let (refills, assigns, empties) = (
        d.truth("refreshRemainingTimeWhenStackMax"),
        d.truth("takeSnapshotWhenExtend"),
        d.truth("clearAllStackCntWhenTimeUp"),
    );
    let priority = d.whole("priority");
    let priority_keys = d.words("priorityBBKeys");
    let event_priority = event_priority(d);
    let durable = d.truth("isDurableBuff");
    let stoppers = STOPPERS.map(|(name, flag)| Ok(u64::from(d.truth(name)?) * flag.bit()));
    let stoppers = every(stoppers.into_iter());
    // Only Entity.AddBuffEffect reads the last one (27BE854).
    let shown = [
        "audioSignal",
        "overrideEffectKey",
        "enableInitDirectionFromSource",
    ];
    d.ignore(Unused::Battle, &shown);
    below?;
    let (masks, changes) = attributes.expect("the attributes were read");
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
        masks,
        resistable: match resistable? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        alone: alone?,
        named: named?,
        limits: limits?,
        refills: refills?,
        assigns: assigns?,
        empties: empties?,
        by_card: by_card?,
        priority: priority.map(|priority| (priority >= 0).then_some(priority))?,
        priority_keys: priority_keys?,
        event_priority: event_priority?,
        durable: durable?,
        stoppers: stoppers?.iter().fold(0, |all, own| all | own),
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

/// Buff._CalcAbnormalMask and _CalcAbnormalCombo of its five lists (274024C-B8).
fn masks(d: &mut dyn Fields) -> Result<Masks> {
    let flags = FLAGS.each_ref().map(|row| (row.name, row.flag as i32));
    let combos: Vec<_> = COMBOS.iter().zip(0..).map(|(own, n)| (own.0, n)).collect();
    let mut mask = |list, names: &[(&str, i32)]| {
        let own = d.members(list, names, Data("require members of the enum"))?;
        Ok(own.iter().fold(0, |all, number| all | (1 << number)))
    };
    let own = mask("abnormalFlags", &flags);
    let (immunes, antis) = (
        mask("abnormalImmunes", &flags),
        mask("abnormalAntis", &flags),
    );
    let brought = mask("abnormalCombos", &combos);
    let combo_immunes = mask("abnormalComboImmunes", &combos);
    let own = own?;
    let missing = flags_in(own).find_map(|flag| FLAGS[flag as usize].missing);
    if let Some(why) = missing {
        return Err(d.reject("abnormalFlags", Attributes(why)));
    }
    Ok(Masks {
        flags: own,
        immunes: immunes?,
        antis: antis?,
        combos: brought?,
        combo_immunes: combo_immunes?,
    })
}

fn changes(d: &mut dyn Fields) -> Result<Vec<Change>> {
    let number = |row: &AttributeRow| row.attribute as i32;
    let names: Vec<_> = ATTRIBUTES
        .iter()
        .map(|row| (row.name, number(row)))
        .collect();
    let operations = OPERATIONS.iter().zip(0..);
    let operations: Vec<_> = operations.map(|(&(name, _), n)| (name, n)).collect();
    let mut changes = Vec::new();
    d.each("attributeModifiers", &mut |d| {
        let field = "attributeType";
        let own = d.member(field, &names, Data("require an attribute"));
        let own = own.and_then(|own| {
            let row = ATTRIBUTES.iter().find(|row| number(row) == own);
            let row = row.expect("the names are those of the table");
            let missing = row.missing.map(|why| d.reject(field, Attributes(why)));
            missing.map_or(Ok(row.attribute), Err)
        });
        let rule = Data("require one of the four");
        let operation = d.member("formulaItem", &operations, rule);
        let (from_board, value) = (d.truth("loadFromBlackboard"), fixed(d, "value"));
        let fetches = d.truth("fetchBaseValueFromSourceEntity");
        changes.push(Change {
            attribute: own?,
            operation: OPERATIONS[operation? as usize].1,
            from_board: from_board?,
            value: value?,
            fetches: fetches?,
        });
        Ok(())
    })?;
    Ok(changes)
}

/// Whether a run can have a buff of `data` with this `board` of its own, as far as loading knows it.
pub(crate) fn check(f: &Faults<'_>, data: &BuffData, board: &Blackboard) -> Result<()> {
    let field = |key: &str| format!("blackboard[{key}]");
    let times = [data.duration_key(), data.remaining_key()].into_iter();
    let modifiers = data.changes.iter().filter(|change| change.from_board);
    let modifiers = modifiers.map(|change| change.attribute.row().name);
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
