//! Reading a BuffData, whichever file has it, and checking it with a board. One can also ask for an entry of
//! buff_table.json.
use super::node::User;
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::entity::{
    ATTRIBUTES, AttributeRow, BuffData, COMBOS, Change, FLAGS, Flag, LifeType, Limits, Masks,
    Operation, OverrideType, Trigger,
};
use crate::read::Rule::{self, Data};
use crate::read::{Faults, Field, Fields, Log, Result, Table, Unused, every};
use crate::trace::token;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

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
pub(in crate::parts) const OVERRIDE_TYPE: &[(&str, i32)] = &[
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

/// What BuffData.DeepClone 4354A7C forgets, so that the copy of an entry has the defaults of the constructor
/// (4354D18): false, and no key.
const FORGOTTEN: [&str; 2] = ["isGroundBoundable", "remainingTimeKey"];

/// What nobody reads of a request for an entry: all but `buffKey` and `blackboard` (2BFC264-70).
const UNASKED: [&str; 36] = [
    "attributes",
    "isDurableBuff",
    "isDamageMissable",
    "isSilenceable",
    "isStunnable",
    "isFreezable",
    "isLevitatable",
    "isGroundBoundable",
    "statusResistable",
    "templateKey",
    "disableOverride",
    "overrideKey",
    "overrideType",
    "maxStackCnt",
    "refreshRemainingTimeWhenStackMax",
    "clearAllStackCntWhenTimeUp",
    "maxValidStackCnt",
    "independentCharacterSource",
    "overrideEffectKey",
    "overrideOnEventPriority",
    "onEventPriority",
    "audioSignal",
    "lifeTimeType",
    "takeSnapshotWhenExtend",
    "durationKey",
    "remainingTimeKey",
    "lifeTime",
    "triggerLifeType",
    "triggerCnt",
    "triggerInterval",
    "waitFirstTriggerInterval",
    "firstTriggerInterval",
    "priority",
    "priorityBBKeys",
    "stripBlackboardParamsWithBuffKey",
    "enableInitDirectionFromSource",
];

/// What the place that gives a buff asks of its data.
pub(crate) type Place = fn(&Faults<'_>, &BuffData);

/// The BuffData of whoever gives a buff.
pub(crate) enum Request {
    Own(Arc<BuffData>),
    /// `loadFromDB`: a copy of the entry of [`BuffTable`] with this key.
    Entry {
        key: String,
        /// Its entries replace those of the copy (2BFBF70).
        board: Blackboard,
        /// The entry is not known where the request is read.
        place: Place,
    },
}

const TABLE: &str = "buff_table.json";

/// The BuffDB (cs 289920).
pub(crate) struct BuffTable(Table);

impl BuffTable {
    pub fn new(root: &Path) -> Self {
        Self(Table::new(root.join(TABLE)))
    }

    pub fn over(&mut self, below: &Self) {
        self.0.over(&below.0);
    }

    /// The entry `key`, if there is one.
    pub fn raw(&self, log: &Log, key: &str) -> Result<Option<Value>> {
        self.0.get(log, key)
    }

    /// BuffDBUtil.TryGetBuff 2BFC1EC, whose template [`super::node::Templates`] looks up.
    pub fn resolve(&self, user: User<'_>, request: &Request) -> Result<Arc<BuffData>> {
        match request {
            Request::Own(data) => Ok(Arc::clone(data)),
            Request::Entry { key, board, place } => self.entry(user, key, board, *place),
        }
    }

    /// BuffDBUtil.TryGetBuff 2BFBE64. Adding a buff without an entry throws (27B7400, 27B7C4C).
    pub fn entry(
        &self,
        User { log, file, path }: User<'_>,
        key: &str,
        board: &Blackboard,
        place: Place,
    ) -> Result<Arc<BuffData>> {
        let path = format!("{path} {TABLE} {key}");
        let Some(value) = self.0.get(log, key)? else {
            return Err(log.refuse(file, path, Data("require an entry with this key")));
        };
        let mut entry = Field {
            log,
            file,
            path,
            value: &value,
        }
        .object()?;
        // Of an entry nobody asks for it.
        entry.ignore(Unused::Native, &["loadFromDB"]);
        // As in the other tables of the client, an entry without a string has no `valueStr`.
        let own = entry.get("blackboard");
        let own = own.and_then(|list| match list.value.is_null() {
            true => Ok(Blackboard::default()),
            false => Blackboard::read(&list),
        });
        let key = entry_key(&mut entry);
        let data = data(&mut entry, key, own, true).and_then(|mut data| {
            data.board.merge(board);
            entry.judge(|f| {
                place(f, &data);
                Ok(data)
            })
        });
        entry.close();
        Ok(Arc::new(data?))
    }
}

/// A number that the original converts to FP.
fn fixed(d: &mut dyn Fields, name: &'static str) -> Result<Fp> {
    let value = d.real(name)?;
    if in_range(value) {
        Ok(Fp::from_float(value))
    } else {
        Err(d.reject(name, Data("require binary32 within FP range")))
    }
}

pub(crate) fn in_range(value: f32) -> bool {
    value.abs() < 2147483648.
}

/// Reads the BuffData of whoever gives a buff. In this `place` an entry is checked later, and its own data by
/// the caller.
pub(crate) fn request(d: &mut dyn Fields, place: Place) -> Result<Request> {
    let (listed, board) = (d.truth("loadFromDB"), data_pairs(d, "blackboard"));
    if let Ok(true) = listed {
        let key = entry_key(d);
        d.ignore(Unused::Native, &UNASKED);
        let (key, board) = (key?, board?);
        return Ok(Request::Entry { key, board, place });
    }
    let key = own_key(d);
    let data = data(d, key, board, false)?;
    listed?;
    Ok(Request::Own(data.into()))
}

fn entry_key(d: &mut dyn Fields) -> Result<String> {
    let key = d.word("buffKey")?;
    let key = key.filter(|key| token(key).is_some());
    key.ok_or_else(|| d.reject("buffKey", Data("require one word")))
}

/// 2BFC260-280: nobody looks up the key of BuffData that whoever gives the buff has itself, only its template.
/// An empty one is legal: it names no group (274D774) and strips nothing (273F75C). Without any, the first
/// search for a key throws (27511D8). A row writes a blank as `%0020`, but has no form for other white space.
fn own_key(d: &mut dyn Fields) -> Result<String> {
    let key = d.nullable("buffKey")?;
    let key = key.filter(|key| key.bytes().all(|b| matches!(b, b' '..=b'~')));
    key.ok_or_else(|| d.reject("buffKey", Data("require printable ASCII, not null")))
}

/// Reads all but `loadFromDB`, the `key` and the `board`, or of an entry what its copy has.
fn data(
    d: &mut dyn Fields,
    key: Result<String>,
    board: Result<Blackboard>,
    copied: bool,
) -> Result<BuffData> {
    if copied {
        d.ignore(Unused::Native, &FORGOTTEN);
    }
    let damage_missable = d.truth("isDamageMissable");
    let forgotten = |name| copied && FORGOTTEN.contains(&name);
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
    let duration_key = d.word("durationKey");
    let remaining_key = match forgotten("remainingTimeKey") {
        true => Ok(None),
        false => d.word("remainingTimeKey"),
    };
    let trigger = trigger(d, rule);
    let strips = d.truth("stripBlackboardParamsWithBuffKey");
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
    let stoppers = STOPPERS.iter().filter(|(name, _)| !forgotten(name));
    let stoppers = every(stoppers.map(|&(name, flag)| Ok(u64::from(d.truth(name)?) * flag.bit())));
    let override_effect = d.word("overrideEffectKey");
    // Only Entity.AddBuffEffect reads the last one (27BE854).
    let shown = ["audioSignal", "enableInitDirectionFromSource"];
    d.ignore(Unused::Battle, &shown);
    below?;
    let (masks, changes) = attributes.expect("the attributes were read");
    Ok(BuffData {
        damage_missable: damage_missable?,
        key: key?,
        template: template?,
        override_effect: override_effect?.map(Into::into),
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
pub(crate) fn data_pairs(d: &mut dyn Fields, field: &'static str) -> Result<Blackboard> {
    let mut entries = Vec::new();
    d.each(field, &mut |entry| {
        let (key, text) = (entry.word("key")?, entry.word("valueStr")?);
        entries.push((key, text, entry.real("value")?));
        Ok(())
    })?;
    let entries = entries.into_iter().map(|(key, text, number)| {
        // Blackboard.AddRange (43500D8) also copies the empty key of a serialized DataPair.
        let key = key.unwrap_or_default();
        if !key.is_ascii() {
            return Err(d.reject(field, Data("require ASCII keys")));
        }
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
    Ok(Masks {
        flags: own?,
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
        let own = own.map(|own| {
            let row = ATTRIBUTES.iter().find(|row| number(row) == own);
            row.expect("the names are those of the table").attribute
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// 4354A7C: the copy of an entry has neither, also if the entry has.
    #[test]
    fn a_copy_leaves_two_fields_out() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data")
            .join(TABLE);
        let mut table: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        let mut entry = table["ep_break_water"].take();
        entry["isGroundBoundable"] = json!(true);
        entry["remainingTimeKey"] = json!("left");
        let read = |copied| {
            let read = Log::load(|log| {
                let mut entry = Field::root(log, Path::new(TABLE), &entry).object()?;
                let key = entry_key(&mut entry);
                data(&mut entry, key, Ok(Blackboard::default()), copied)
            });
            let data = read.unwrap();
            (data.stoppers, data.remaining_key)
        };
        let whole = (Flag::GroundBound.bit(), Some("left".to_owned()));
        assert_eq!(read(false), whole);
        assert_eq!(read(true), (0, None));
    }
}
