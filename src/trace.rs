//! The simulator and the reference recordings use the same line-oriented trace: the battle
//! inputs, then `F <frame>` groups of `<phase> <kind> <fields>` records in execution order.

use std::fmt::{self, Write as _};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use crate::engine::{
    BattleController, BattleError, GameResult, ModeError, Panel, Phase, SchedulerCounts,
};
use crate::stage::{
    GameData, GridPosition, Input, LoadError, Member, Module, Operation, PrefabData, Run,
};

/// Hand-built traces must use nondecreasing frames. Stage IDs and prefab keys must be
/// nonempty, with no whitespace or controls.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub header: Header,
    pub records: Vec<Record>,
}

/// The battle inputs of a reference. Display fails on a member whose skill and level disagree.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub resource: String,
    pub stage_id: String,
    pub seed: i32,
    pub input: Input,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub frame: u32,
    /// `None` outside [BattleController::on_tick]; written `-`, a phase as its ordinal + 1.
    pub phase: Option<Phase>,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub expected: &'static str,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: expected {}", self.line, self.expected)
    }
}

impl std::error::Error for ParseError {}

/// The first expected and actual records that differ, or an unpaired record.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// One-based position in both record sequences.
    pub ordinal: usize,
    /// Frame, phase, kind and uid of the expected record, or of the actual one when only it exists.
    pub frame: u32,
    pub phase: Option<Phase>,
    pub kind: Kind,
    pub uid: Option<u32>,
    /// `record` for an unpaired record, whose missing side is `absent`.
    pub field: &'static str,
    pub expected: String,
    pub actual: String,
}

impl fmt::Display for Difference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "record {} F{} phase {} {}",
            self.ordinal,
            self.frame,
            PhaseToken(self.phase),
            self.kind.name()
        )?;
        if let Some(uid) = self.uid {
            write!(f, " uid {uid}")?;
        }
        write!(
            f,
            ": {} expected {}, actual {}",
            self.field, self.expected, self.actual
        )
    }
}

const ABSENT: &str = "absent";

struct PhaseToken(Option<Phase>);

impl fmt::Display for PhaseToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            None => f.write_str("-"),
            Some(phase) => write!(f, "{}", phase as u8 + 1),
        }
    }
}

fn parse_phase(s: &str) -> Option<Option<Phase>> {
    if s == "-" {
        return Some(None);
    }
    let ordinal = decimal::<usize>(s)?.checked_sub(1)?;
    Phase::ALL.get(ordinal).copied().map(Some)
}

pub(crate) fn token(s: &str) -> Option<&str> {
    (!s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic())).then_some(s)
}

fn decimal<T: FromStr>(s: &str) -> Option<T> {
    if s.starts_with('+') || s.starts_with("-0") || (s.starts_with('0') && s.len() > 1) {
        return None;
    }
    s.parse().ok()
}

fn hex(s: &str, width: usize) -> Option<u64> {
    if s.len() != width || !s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    u64::from_str_radix(s, 16).ok()
}

macro_rules! counts {
    ($first:ident, $($rest:ident),+) => {
        fn parse_counts(s: &str) -> Option<SchedulerCounts> {
            let mut values = s.split(',');
            let counts = SchedulerCounts {
                $first: decimal(values.next()?)?,
                $($rest: decimal(values.next()?)?,)+
            };
            values.next().is_none().then_some(counts)
        }

        fn write_counts(f: &mut impl fmt::Write, counts: &SchedulerCounts) -> fmt::Result {
            write!(f, "{}", counts.$first)?;
            $(write!(f, ",{}", counts.$rest)?;)+
            Ok(())
        }

        counts!(@compare $first, $($rest),+);
    };
    (@compare $($field:ident),+) => {
        fn count_change(a: &SchedulerCounts, b: &SchedulerCounts) -> Change {
            $(if a.$field != b.$field {
                return (concat!("counts.", stringify!($field)), a.$field.to_string(), b.$field.to_string());
            })+
            unreachable!("only differing counts are expanded")
        }
    };
}

counts!(
    wave_enemies,
    final_enemies,
    blocking,
    spawned_enemies_cnt,
    spawned_waves_cnt,
    finished_enemies_cnt,
    killed,
    valid_missed
);

type Obj = u32;
type Buf = u32;
type Flag = u8;
type Bits = u32;
type Double = u64;
type Hash = ();
type Eps = Option<[i64; 5]>;
type Six = [i32; 6];
type Counted = Vec<(u32, u32)>;
type LogText = String;

#[derive(Clone, Debug, PartialEq)]
pub struct Ref {
    pub kind: u8,
    pub key: String,
    pub uid: u32,
    pub side: i32,
    pub layer: i32,
}

/// Log keys and extras stay encoded: even an unpaired UTF-16 surrogate is a valid recording.
pub fn log_string(value: Option<&str>) -> String {
    use fmt::Write;
    let text = match value {
        None => return "-".into(),
        Some("") => return "%".into(),
        Some("-") => return "%002D".into(),
        Some(text) => text,
    };
    let mut word = String::with_capacity(text.len());
    for unit in text.encode_utf16() {
        if (0x21..=0x7e).contains(&unit) && unit != 0x25 {
            word.push(unit as u8 as char);
        } else {
            write!(word, "%{unit:04X}").unwrap();
        }
    }
    word
}

fn log_token(word: &str) -> Option<String> {
    if !matches!(word, "%" | "%002D") {
        let mut rest = token(word)?;
        while let Some((_, tail)) = rest.split_once('%') {
            let (escape, next) = tail.split_at_checked(4)?;
            if !escape
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'A'..=b'F'))
            {
                return None;
            }
            let unit = u16::from_str_radix(escape, 16).ok()?;
            if (0x21..=0x7e).contains(&unit) && unit != 0x25 {
                return None;
            }
            rest = next;
        }
    }
    Some(word.into())
}

fn array<T: FromStr + Copy + Default, const N: usize>(word: &str) -> Option<[T; N]> {
    let mut fields = word.split(',');
    let mut result = [T::default(); N];
    for value in &mut result {
        *value = decimal(fields.next()?)?;
    }
    fields.next().is_none().then_some(result)
}

fn counted(word: &str) -> Option<Counted> {
    let mut entries = Vec::new();
    for pair in word.split(',') {
        let (uid, count) = pair.split_once(':')?;
        let (uid, count) = (decimal(uid)?, decimal(count)?);
        if uid == 0 || count == 0 || entries.last().is_some_and(|&(prev, _)| prev >= uid) {
            return None;
        }
        entries.push((uid, count));
    }
    Some(entries)
}

type Slots = Box<Panel>;
type Uids = Vec<u32>;
/// The key of a buff, which is empty for some inline ones (273F364).
type BuffKey = String;

macro_rules! read_field {
    ($words:ident, $field:ident: Obj) => { read_field!($words, $field: u32) };
    ($words:ident, $field:ident: Buf) => { read_field!($words, $field: u32) };
    ($words:ident, $field:ident: Flag) => {
        $words.next().and_then(decimal).filter(|v| *v <= 1).ok_or(concat!(stringify!($field), ": 0 or 1"))
    };
    ($words:ident, $field:ident: Bits) => {
        $words.next().and_then(|s| hex(s, 8)).map(|n| n as u32).ok_or(concat!(stringify!($field), ": 8 lower-case hex digits"))
    };
    ($words:ident, $field:ident: Double) => {
        $words.next().and_then(|s| hex(s, 16)).ok_or("value: 16 lower-case hex digits")
    };
    ($words:ident, $field:ident: Hash) => {
        $words.next().filter(|s| *s == "-" || decimal::<u32>(s).is_some()).map(|_| ()).ok_or("hash: u32 or -")
    };
    ($words:ident, $field:ident: Six) => {
        $words.next().and_then(array).ok_or("rest: six comma-separated integers")
    };
    ($words:ident, $field:ident: Eps) => {
        match $words.next() {
            Some("-") => Ok(None),
            word => word.and_then(array).map(Some).ok_or("ep: five comma-separated raw values or -"),
        }
    };
    ($words:ident, $field:ident: Counted) => {
        $words.next().and_then(counted).ok_or("targets: uid:count pairs in increasing uid order")
    };
    ($words:ident, $field:ident: LogText) => {
        $words.next().and_then(log_token).ok_or(concat!(stringify!($field), ": escaped log token"))
    };
    ($words:ident, $field:ident: Ref) => {{
        let kind = read_field!($words, kind: u8)?;
        let key = read_field!($words, key: LogText)?;
        let uid = read_field!($words, uid: u32)?;
        if kind > 4 || matches!(kind, 0 | 4) && uid != 0 {
            return Err("log reference: kind 0..4, uid 0 for null and buff");
        }
        Ok::<_, &'static str>(Ref { kind, key, uid,
            side: read_field!($words, side: i32)?,
            layer: read_field!($words, layer: i32)?,
        })
    }};
    ($words:ident, $field:ident: Uids) => {
        $words
            .next()
            .and_then(|s| s.split(',').map(decimal).collect::<Option<Uids>>())
            .ok_or("enemies: comma-separated unsigned UIDs")
    };
    ($words:ident, $field:ident: Slots) => {{
        let mut a = [0; Panel::LEN];
        for v in &mut a {
            *v = $words
                .next()
                .and_then(decimal)
                .ok_or("panel: 38 signed raw slots")?;
        }
        Ok::<_, &'static str>(Box::new(Panel(a)))
    }};
    ($words:ident, $field:ident: $ty:ident = { $a:expr => $yes:literal, $b:expr => $no:literal }) => {
        match $words.next() {
            Some($yes) => Ok($a),
            Some($no) => Ok($b),
            _ => Err(concat!(stringify!($field), ": ", $yes, " or ", $no)),
        }
    };
    ($words:ident, $field:ident: (u32, u32)) => {{
        let mut bits = || $words.next().and_then(|s| hex(s, 8)).map(|n| n as u32);
        let x = bits().ok_or(concat!(stringify!($field), ".x: 8 lower-case hex digits"))?;
        bits()
            .map(|y| (x, y))
            .ok_or(concat!(stringify!($field), ".y: 8 lower-case hex digits"))
    }};
    ($words:ident, $field:ident: SchedulerCounts) => {
        $words
            .next()
            .and_then(parse_counts)
            .ok_or("counts: eight comma-separated decimals")
    };
    ($words:ident, $field:ident: BuffKey) => {
        $words
            .next()
            .filter(|s| s.is_empty() || token(s).is_some())
            .map(str::to_owned)
            .ok_or(concat!(
                stringify!($field),
                ": one non-empty token, or nothing behind the delimiter"
            ))
    };
    ($words:ident, $field:ident: String) => {
        $words
            .next()
            .and_then(token)
            .map(str::to_owned)
            .ok_or(concat!(stringify!($field), ": one non-empty token"))
    };
    ($words:ident, $field:ident: $ty:ident) => {
        $words.next().and_then(decimal).ok_or(concat!(
            stringify!($field),
            ": decimal ",
            stringify!($ty)
        ))
    };
}

fn comma(
    f: &mut impl fmt::Write,
    items: impl IntoIterator<Item = impl fmt::Display>,
) -> fmt::Result {
    for (i, item) in items.into_iter().enumerate() {
        if i != 0 {
            f.write_str(",")?;
        }
        write!(f, "{item}")?;
    }
    Ok(())
}

macro_rules! write_field {
    ($f:ident, $field:ident: Uids) => { comma($f, $field) };
    ($f:ident, $field:ident: Six) => { comma($f, $field) };
    ($f:ident, $field:ident: Eps) => {
        match $field { None => $f.write_str("-"), Some(ep) => comma($f, ep) }
    };
    ($f:ident, $field:ident: Counted) => {{
        for (i, (uid, count)) in $field.iter().enumerate() {
            if i != 0 { $f.write_str(",")?; }
            write!($f, "{uid}:{count}")?;
        }
        Ok::<_, fmt::Error>(())
    }};
    ($f:ident, $field:ident: Ref) => {
        write!($f, "{} {} {} {} {}", $field.kind, $field.key, $field.uid, $field.side, $field.layer)
    };
    ($f:ident, $field:ident: Bits) => { write!($f, "{:08x}", $field) };
    ($f:ident, $field:ident: Double) => { write!($f, "{:016x}", $field) };
    ($f:ident, $field:ident: Hash) => {{ let _ = $field; $f.write_str("-") }};
    ($f:ident, $field:ident: Slots) => {{
        for (i, v) in $field.0.iter().enumerate() {
            if i != 0 { $f.write_str(" ")?; }
            write!($f, "{v}")?;
        }
        Ok::<_, fmt::Error>(())
    }};
    ($f:ident, $field:ident: $ty:ident = { $($value:pat => $name:literal),+ }) => {
        $f.write_str(match $field { $($value => $name,)+ })
    };
    ($f:ident, $field:ident: (u32, u32)) => {
        write!($f, "{:08x} {:08x}", $field.0, $field.1)
    };
    ($f:ident, $field:ident: SchedulerCounts) => {
        write_counts($f, $field)
    };
    ($f:ident, $field:ident: $ty:ident) => {
        write!($f, "{}", $field)
    };
}

type Change = (&'static str, String, String);

macro_rules! changed_field {
    ($a:ident, $b:ident: Uids) => { (stringify!($a),format!("{:?}",$a),format!("{:?}",$b)) };
    ($a:ident, $b:ident: Slots) => {{
        let i = $a.0.iter().zip(&$b.0).position(|(a, b)| a != b).unwrap();
        ("slots", format!("[{i}]={}", $a.0[i]), format!("[{i}]={}", $b.0[i]))
    }};
    ($a:ident, $b:ident: (u32, u32)) => {{
        let (field, expected, actual) = if $a.0 != $b.0 {
            (concat!(stringify!($a), ".x"), $a.0, $b.0)
        } else {
            (concat!(stringify!($a), ".y"), $a.1, $b.1)
        };
        (
            field,
            format!("{expected:08x}"),
            format!("{actual:08x}"),
        )
    }};
    ($a:ident, $b:ident: SchedulerCounts) => {
        count_change($a, $b)
    };
    ($a:ident, $b:ident: $ty:ident = { $($value:pat => $name:literal),+ }) => {{
        let name = |value: &$ty| match value { $($value => $name,)+ };
        (stringify!($a), name($a).into(), name($b).into())
    }};
    ($a:ident, $b:ident: $ty:ident) => {{
        let show = |value: &$ty| {
            let mut text = String::new();
            let f = &mut text;
            write_field!(f, value: $ty)?;
            Ok::<_, fmt::Error>(text)
        };
        (stringify!($a), show($a).unwrap(), show($b).unwrap())
    }};
}

fn shift(id: &mut u32, base: u32) {
    if *id != 0 {
        assert!(*id > base, "trace id {id} not above base {base}");
        *id -= base;
    }
}

macro_rules! shift_field {
    ($field:ident: Obj, $obj:ident, $buf:ident) => {
        shift($field, $obj)
    };
    ($field:ident: Buf, $obj:ident, $buf:ident) => {
        shift($field, $buf)
    };
    ($field:ident: Uids, $obj:ident, $buf:ident) => {
        for id in $field {
            shift(id, $obj);
        }
    };
    ($field:ident: Counted, $obj:ident, $buf:ident) => {
        for (id, _) in $field {
            shift(id, $obj);
        }
    };
    ($field:ident: Ref, $obj:ident, $buf:ident) => {
        if matches!($field.kind, 1 | 2) {
            shift(&mut $field.uid, $obj);
        }
    };
    ($field:ident: $ty:tt, $obj:ident, $buf:ident) => {
        let _ = $field;
    };
}

macro_rules! event_uid {
    ($event:ident, $kind:ident, uid) => {
        if let Event::$kind { uid, .. } = $event {
            return Some(*uid);
        }
    };
    ($event:ident, $kind:ident, $field:ident) => {};
}

// The declaration order is also the wire order, both for kinds and within an event.
macro_rules! events {
    ($($kind:ident $name:literal { $($field:ident: $ty:tt $(= $choices:tt)?),+ })+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind { $($kind,)+ }

        /// In [Event::Tick], `state` is the native enemy state, `-1` once FinishMe stopped it.
        #[derive(Clone, Debug, PartialEq)]
        pub enum Event { $($kind { $($field: $ty,)+ },)+ }

        impl Kind {
            const EXPECTED: &'static str = concat!("kind: one of", $(" ", $name,)+);

            fn name(self) -> &'static str {
                match self { $(Self::$kind => $name,)+ }
            }

            fn parse(s: &str) -> Option<Self> {
                match s { $($name => Some(Self::$kind),)+ _ => None }
            }
        }

        impl Event {
            fn kind(&self) -> Kind {
                match self { $(Self::$kind { .. } => Kind::$kind,)+ }
            }

            fn parse(kind: Kind, mut words: std::str::Split<'_, char>) -> Result<Self, &'static str> {
                match kind {
                    $(Kind::$kind => {
                        let event = Self::$kind {
                            $($field: read_field!(words, $field: $ty $(= $choices)?)?,)+
                        };
                        if words.next().is_some() {
                            return Err(concat!($name, $(" ", stringify!($field),)+ " (no extra fields)"));
                        }
                        Ok(event)
                    })+
                }
            }

            fn shift(&mut self, obj: u32, buf: u32) {
                match self {
                    $(Self::$kind { $($field),+ } => {
                        $(shift_field!($field: $ty, obj, buf);)+
                    })+
                }
            }

            fn uid(&self) -> Option<u32> {
                if let Self::Log { source, target, .. } = self {
                    return [target, source].into_iter().find(|r| matches!(r.kind, 1 | 2) && r.uid != 0).map(|r| r.uid);
                }
                $($(event_uid!(self, $kind, $field);)+)+
                None
            }

            fn change(&self, other: &Self) -> Option<Change> {
                match self {
                    $(Self::$kind { $($field),+ } => {
                        $(let Self::$kind { $field: rhs, .. } = other else {
                            return Some(("kind", $name.into(), other.kind().name().into()));
                        };
                        if $field != rhs {
                            return Some(changed_field!($field, rhs: $ty $(= $choices)?));
                        })+
                    })+
                }
                None
            }

            fn write(&self, f: &mut impl fmt::Write) -> fmt::Result {
                f.write_str(self.kind().name())?;
                match self {
                    $(Self::$kind { $($field),+ } => {
                        $(f.write_str(" ")?;
                        write_field!(f, $field: $ty $(= $choices)?)?;)+
                    })+
                }
                Ok(())
            }
        }
    };
}

events! {
    State "state" { from: u8, to: u8, objects: u32, buffs: u32 }
    Start3 "start" { cost: i32, cost_max: i32, cost_min: i32, limit: i32, life: i32 }
    Card "card" { card: u32, from: u8, to: u8, period: i64, finishes: u32 }
    CostMod "cost_mod" { uid: Obj, delta: i32 }
    CostMax "cost_max" { side: u8, value: i32 }
    CostMin "cost_min" { side: u8, value: i32 }
    LifeTemp "life_temp" { side: u8, value: i32 }
    Allocate "allocate" { uid: Obj, class: String }
    Deploy3 "deploy" { uid: Obj, card: u32, character: String, position: (u32, u32), direction: u8 }
    Init "init" { uid: Obj, slots: Slots }
    Panel "panel" { uid: Obj, hp: i64, slots: Slots }
    UnitState "unit_state" { uid: Obj, from: i32, to: i32 }
    CharRecycle "char_recycle" { uid: Obj }
    Recycle3 "recycle" { uid: Obj }
    Wave3 "wave" { completed: i32, state: u8 }
    Fragment "fragment" { completed: i32, index: i32 }
    Action3 "action" { completed: i32, index: i32, action_type: u32 }
    Foot "foot" { uid: Obj, offset: (u32, u32) }
    Create "create" { uid: Obj, key: String, extra: Flag, route: i32, position: (u32, u32) }
    Spawn3 "spawn" { counts: SchedulerCounts }
    Ledger "ledger" { counts: SchedulerCounts }
    Modify "modify" { uid: Obj, source: Obj, target_type: u8, damage_type: i32, amount: i64, real: i64, applied: Flag, reason: i32 }
    Hp "hp" { uid: Obj, before: i64, after: i64 }
    Sp "sp" { uid: Obj, before: i64, after: i64 }
    Es "es" { uid: Obj, before: i64, after: i64 }
    Ep "ep" { uid: Obj, element: u8, before: i64, after: i64 }
    HpZero3 "hp_zero" { uid: Obj, no_source: Flag, skip_reborn: Flag }
    Cast3 "cast" { uid: Obj, class: String, target: Obj, cooldown: i64 }
    Effect3 "effect" { uid: Obj, class: String, target: Obj }
    CastEnd3 "cast_end" { uid: Obj, class: String, reason: i32, before: i64, after: i64 }
    AnimEvent3 "anim_event" { uid: Obj, class: String }
    BuffNew "buff_new" { uid: Obj, buff: Buf, source: Obj, key: BuffKey }
    BuffOn3 "buff_on" { uid: Obj, buff: Buf }
    BuffOff "buff_off" { uid: Obj, buff: Buf }
    Draw "draw" { index: i32, value: Double }
    Dice "dice" { prob: Bits, hit: Flag }
    Range "range" { lo: i32, hi: i32, result: i32 }
    Launch3 "launch" { uid: Obj, source: Obj, launch_type: u8, key: BuffKey }
    Fly3 "fly" { uid: Obj, position: (u32, u32), reached: Flag, time: i64 }
    ProjStop3 "proj_stop" { uid: Obj, reached: Flag, time: i64 }
    ProjReached "proj_reached" { uid: Obj }
    ProjRecycle "proj_recycle" { uid: Obj }
    Impact "impact" { uid: Obj, target: Obj, force: Flag, result: Flag }
    Search3 "search" { uid: Obj, force: Flag }
    Block "block" { uid: Obj, enemy: Obj, volume: i32, count: usize }
    Unblock3 "unblock" { uid: Obj, enemy: Obj, volume: i32, count: usize }
    UnblockAll "unblock_all" { uid: Obj, enemies: Uids }
    Touch "touch" { uid: Obj, class: String, index: u32, target: Obj }
    Untouch "untouch" { uid: Obj, class: String, index: u32, target: Obj }
    TouchClear "touch_clear" { uid: Obj, class: String, index: u32 }
    Log "log" { log_type: u8, source: Ref, target: Ref, delta: Bits, after: Bits, extra: LogText, extra2: LogText }
    Snap "snap" { hash: Hash, life: i32, cost: i32, limit: i32, finished: i32, killed: i32, rest: Six }
    UnitEnd "unit_end" { uid: Obj, hp: i64, max_hp: i64, atk: i64, def: i64, res: i64, aspd: i64, sp: i64, es: i64, ep: Eps, buffs: u32, state: i32, position: (u32, u32), cursor: i32, velocity: (u32, u32) }
    AuraEnd "aura_end" { uid: Obj, class: String, index: u32, targets: Counted }
    BlockEnd "block_end" { uid: Obj, volume: i32, enemies: Uids }

    Start "old_start" { cost:i32, cap:i32, limit:usize }
    Cost "cost" { cost: i32 }
    Preset "preset" { uid:Obj, character:String }
    Deploy "old_deploy" { uid:Obj, card:u32, row:i32, col:i32, direction:u8 }
    CharState "char_state" { uid:Obj, from:i32, to:i32 }
    CharFinish "char_finish" { uid:Obj, reason:i32, hp:i64 }
    Search "old_search" {uid:Obj, volume:i32, count:usize}
    Unblock "old_unblock" {uid:Obj, enemy:Obj, volume:i32}
    Cast "old_cast" {uid:Obj, target:Obj, cooldown:i64}
    AnimEvent "old_anim_event" {uid:Obj}
    Launch "old_launch" {uid:Obj,source:Obj,key:String}
    Fly "old_fly" {uid:Obj,position:(u32,u32),time:i64}
    FlyEnd "fly_end" {uid:Obj,time:i64}
    ProjStop "old_proj_stop" {uid:Obj}
    Die "die" {uid:Obj}
    Effect "old_effect" {uid:Obj,target:Obj}
    CastEnd "old_cast_end" {uid:Obj, reason:i32, before:i64, after:i64}
    OldDraw "old_draw" {index:u32,value:u32,consumer:String}
    Damage "damage" {uid:Obj,source:Obj,before:i64,amount:i64,delta:i64,after:i64}
    Cancel "cancel" {uid:Obj,source:Obj,reason:i32}
    Recover "recover" {uid:Obj,before:i64,after:i64}
    Skill "skill" {uid:Obj,sp:i64}
    BuffOn "old_buff_on" {uid:Obj,buff:Buf,source:Obj,key:BuffKey}
    HpZero "old_hp_zero" {uid:Obj}
    Death "death" {uid:Obj,position:(u32,u32), counts:SchedulerCounts}
    EnemyState "enemy_state" {uid:Obj,from:i32,to:i32}
    Wave "old_wave" { index: usize, start: bool = { true => "start", false => "release" } }
    Action "old_action" { wave: usize, fragment: usize, queue_index: usize, action_type: u32 }
    OldAllocate "old_allocate" { uid: Obj }
    Spawn "old_spawn" { uid: Obj, prefab_key: String, route_index: usize, position: (u32, u32), counts: SchedulerCounts }
    Tick "tick" { uid: Obj, state: i32, cursor_index: i32, position: (u32, u32), velocity: (u32, u32) }
    Finish "finish" { uid: Obj, position: (u32, u32), counts: SchedulerCounts, life: i32 }
    Recycle "old_recycle" { uid: Obj, counts: SchedulerCounts }
    FinishGame "finish_game" { result: GameResult = { GameResult::Win => "win", GameResult::Lose => "lose" }, life: i32, counts: SchedulerCounts }
}

impl Event {
    /// The row of an enemy's state change. References hold only changes that touch ATTACK 2,
    /// COMBAT 3, STUN 4 or DEAD 5; the `state` of the `tick` rows shows the others. REACH_EXIT 7
    /// is never in a `tick` row: the enemy leaves it for -1 before its row is written.
    pub fn enemy_state(uid: u32, from: i32, to: i32) -> Option<Self> {
        let kept = |state| (2..=5).contains(&state);
        (kept(from) || kept(to)).then_some(Self::EnemyState { uid, from, to })
    }
}

/// Convert the simulator's raw IDs once, after the battle. Card IDs are not object IDs.
pub fn relative(records: &mut [Record]) {
    let (base, buff_base) = records
        .iter()
        .find_map(|r| match r.event {
            Event::State {
                from: 0,
                to: 1,
                objects,
                buffs,
            } => Some((objects, buffs)),
            _ => None,
        })
        .expect("missing state 0 1");
    for r in records {
        match &mut r.event {
            Event::State { objects, buffs, .. } => {
                *objects = objects
                    .checked_sub(base)
                    .expect("object counter below base");
                *buffs = buffs
                    .checked_sub(buff_base)
                    .expect("buff counter below base");
            }
            event => event.shift(base, buff_base),
        }
    }
}

impl Record {
    fn write(&self, f: &mut impl fmt::Write) -> fmt::Result {
        write!(f, "{} ", PhaseToken(self.phase))?;
        self.event.write(f)
    }

    fn change(&self, other: &Self) -> Option<Change> {
        if self.frame != other.frame {
            return Some(("frame", self.frame.to_string(), other.frame.to_string()));
        }
        if self.phase != other.phase {
            return Some((
                "phase",
                PhaseToken(self.phase).to_string(),
                PhaseToken(other.phase).to_string(),
            ));
        }
        self.event.change(&other.event)
    }

    fn difference(&self, ordinal: usize, (field, expected, actual): Change) -> Difference {
        Difference {
            ordinal,
            frame: self.frame,
            phase: self.phase,
            kind: self.event.kind(),
            uid: self.event.uid(),
            field,
            expected,
            actual,
        }
    }

    fn text(&self) -> String {
        let mut line = String::new();
        self.write(&mut line)
            .expect("writing to a String cannot fail");
        line
    }
}

impl fmt::Display for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Header {
            resource,
            stage_id,
            seed,
            input,
        } = &self.header;
        writeln!(f, "trace 3 {resource}")?;
        writeln!(f, "stage {stage_id}")?;
        writeln!(f, "run seed={seed}")?;
        for m in &input.squad {
            if !m.pairs_skill_level() {
                return Err(fmt::Error);
            }
            write!(
                f,
                "member {} {} {} {} {} {} {} {}",
                m.card, m.character, m.phase, m.level, m.favor, m.potential, m.skill, m.skill_level
            )?;
            if let Some(Module { id, level }) = &m.module {
                write!(f, " {id} {level}")?;
            }
            writeln!(f)?;
        }
        for o in &input.operations {
            writeln!(
                f,
                "op {:08x} {} {} {} {} {}",
                o.stamp, o.op, o.card, o.tile.row, o.tile.col, o.direction
            )?;
        }
        let mut frame = None;
        for record in &self.records {
            if frame != Some(record.frame) {
                writeln!(f, "F {}", record.frame)?;
                frame = Some(record.frame);
            }
            record.write(f)?;
            writeln!(f)?;
        }
        Ok(())
    }
}

struct Lines<'a> {
    rest: &'a str,
    line: usize,
}

impl<'a> Lines<'a> {
    fn error(&self, expected: &'static str) -> ParseError {
        ParseError {
            line: self.line,
            expected,
        }
    }

    fn take<T>(
        &mut self,
        expected: &'static str,
        parse: impl FnOnce(&'a str) -> Option<T>,
    ) -> Result<T, ParseError> {
        self.line += 1;
        let error = self.error(expected);
        let Some((line, rest)) = self.rest.split_once('\n') else {
            return Err(error);
        };
        self.rest = rest;
        parse(line).ok_or(error)
    }

    fn header(&mut self) -> Result<Header, ParseError> {
        let resource = self.take("trace 3 <resVersion>", |s| {
            token(s.strip_prefix("trace 3 ")?)
        })?;
        let stage_id = self.take("stage <stageId>", |s| token(s.strip_prefix("stage ")?))?;
        let seed = self.take("run: seed=<i32>", |s| decimal(s.strip_prefix("run seed=")?))?;
        let mut input = Input::default();
        while self.rest.starts_with("member ") {
            input.squad.push(self.take(
                "member card character phase level favor potential skill skill_level [module module_level], with skill_level 0 for skill -1 and positive for a skill index",
                |s| {
                    let mut w = s.strip_prefix("member ")?.split(' ');
                    let m = Member {
                        card: decimal(w.next()?)?,
                        character: token(w.next()?)?.into(),
                        phase: decimal(w.next()?)?,
                        level: decimal(w.next()?)?,
                        favor: decimal(w.next()?)?,
                        potential: decimal(w.next()?)?,
                        skill: decimal(w.next()?)?,
                        skill_level: decimal(w.next()?)?,
                        module: match w.next() {
                            Some(id) => Some(Module {
                                id: token(id)?.into(),
                                level: decimal(w.next()?)?,
                            }),
                            None => None,
                        },
                    };
                    (w.next().is_none() && m.pairs_skill_level()).then_some(m)
                },
            )?);
        }
        while self.rest.starts_with("op ") {
            input
                .operations
                .push(self.take("op stamp_word op card row col direction", |s| {
                    let mut w = s.strip_prefix("op ")?.split(' ');
                    let o = Operation {
                        stamp: hex(w.next()?, 8)? as u32,
                        op: decimal(w.next()?)?,
                        card: decimal(w.next()?)?,
                        tile: GridPosition {
                            row: decimal(w.next()?)?,
                            col: decimal(w.next()?)?,
                        },
                        direction: decimal(w.next()?)?,
                    };
                    w.next().is_none().then_some(o)
                })?);
        }
        Ok(Header {
            input,
            resource: resource.to_owned(),
            stage_id: stage_id.to_owned(),
            seed,
        })
    }
}

impl Trace {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut text = String::new();
        flate2::read::MultiGzDecoder::new(File::open(path)?).read_to_string(&mut text)?;
        Self::parse(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }

    pub fn parse(text: &str) -> Result<Trace, ParseError> {
        let mut lines = Lines {
            rest: text,
            line: 0,
        };
        let header = lines.header()?;
        let mut records = Vec::new();
        let mut previous = None;
        while !lines.rest.is_empty() {
            let frame = lines.take("F <strictly increasing u32 frame>, LF, record", |s| {
                let frame = decimal(s.strip_prefix("F ")?)?;
                (previous < Some(frame)).then_some(frame)
            })?;
            previous = Some(frame);
            let start = lines.line;
            while !lines.rest.is_empty() && !lines.rest.starts_with('F') {
                let line = lines.take("<phase> <kind> <fields> followed by LF", Some)?;
                if let Some(record) =
                    parse_record(frame, line).map_err(|expected| lines.error(expected))?
                {
                    records.push(record);
                }
            }
            if lines.line == start {
                return Err(lines.error("record after F: <phase> <kind> <fields>"));
            }
        }
        Ok(Self { header, records })
    }
}

fn parse_record(frame: u32, line: &str) -> Result<Option<Record>, &'static str> {
    let mut words = line.split(' ');
    let phase = words
        .next()
        .and_then(parse_phase)
        .ok_or("phase: - or decimal 1 to 9")?;
    let kind = words.next().and_then(Kind::parse).ok_or(Kind::EXPECTED)?;
    let event = Event::parse(kind, words)?;
    if let Event::Log {
        log_type, extra, ..
    } = &event
    {
        match log_type {
            1 | 3 if decimal::<i32>(extra).is_none() => return Err("extra: decimal enum"),
            1 | 3 | 9..=13 | 17 | 18 | 20 | 21 => {}
            0 | 2 | 4..=8 | 14 | 16 | 19 => return Ok(None),
            _ => return Err("log_type: 0..14 or 16..21"),
        }
    }
    Ok(Some(Record {
        frame,
        phase,
        event,
    }))
}

/// Compares the records pairwise in order. A kind the simulator does not emit yet is an
/// ordinary difference.
pub fn compare(expected: &[Record], actual: &[Record]) -> Option<Difference> {
    first_change(expected.iter().enumerate(), actual.iter().enumerate())
}

fn first_change<'a>(
    mut expected: impl Iterator<Item = (usize, &'a Record)>,
    mut actual: impl Iterator<Item = (usize, &'a Record)>,
) -> Option<Difference> {
    loop {
        match (expected.next(), actual.next()) {
            (Some((i, e)), Some((_, a))) => {
                if let Some(change) = e.change(a) {
                    return Some(e.difference(i + 1, change));
                }
            }
            (Some((i, e)), None) => {
                return Some(e.difference(i + 1, ("record", e.text(), ABSENT.into())));
            }
            (None, Some((i, a))) => {
                return Some(a.difference(i + 1, ("record", ABSENT.into(), a.text())));
            }
            (None, None) => return None,
        }
    }
}

// Compare each UID's subsequence independently: one missing event must not shift other units.
fn unit_differences(expected: &[Record], actual: &[Record]) -> Vec<Difference> {
    let mut groups = std::collections::BTreeMap::<_, [Vec<_>; 2]>::new();
    for (side, records) in [expected, actual].into_iter().enumerate() {
        for (i, record) in records.iter().enumerate() {
            if let Some(uid) = record.event.uid() {
                groups.entry(uid).or_default()[side].push((i, record));
            }
        }
    }
    groups
        .into_values()
        .filter_map(|[e, a]| first_change(e.into_iter(), a.into_iter()))
        .collect()
}

#[derive(Debug)]
pub enum ReplayError {
    Load(LoadError),
    Mode(ModeError),
    Action(BattleError),
    Difference(Vec<Difference>),
    /// The game had no result after the reference's last frame.
    Unfinished {
        frame: u32,
    },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Load(error) => write!(f, "stage load failed: {error}"),
            Self::Mode(error) => write!(f, "{error}"),
            Self::Action(error) => write!(f, "{error}"),
            Self::Difference(differences) => {
                for (i, difference) in differences.iter().enumerate() {
                    if i != 0 {
                        f.write_str("\n  first for unit: ")?;
                    }
                    write!(f, "{difference}")?;
                }
                Ok(())
            }
            Self::Unfinished { frame } => write!(f, "no game result after the last frame F{frame}"),
        }
    }
}

impl std::error::Error for ReplayError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Load(error) => Some(error),
            Self::Mode(error) => Some(error),
            Self::Action(error) => Some(error),
            Self::Difference(_) | Self::Unfinished { .. } => None,
        }
    }
}

/// Plays until settlement, a refused action, or the reference's last frame. Only supported runs are compared.
pub fn replay(reference: &Trace, data: &GameData, prefabs: &PrefabData) -> Result<(), ReplayError> {
    let Header {
        stage_id,
        seed,
        input,
        ..
    } = &reference.header;
    let stage = Run::load(data, stage_id, prefabs, input).map_err(ReplayError::Load)?;
    let end = reference.records.last().map_or(0, |r| r.frame);
    let mut battle = BattleController::new(*seed);
    battle.record_trace();
    battle.start_replay(Arc::new(stage), true);
    let finished = loop {
        let result = battle
            .game()
            .unwrap()
            .checked_result()
            .map_err(|error| match error {
                BattleError::Mode(error) => ReplayError::Mode(error),
                other => ReplayError::Action(other),
            })?;
        if result.is_some() || battle.fixed_frame_cnt() >= end {
            break result.is_some();
        }
        battle.on_tick(|_, _| {});
    };
    let mut actual = battle
        .take_trace()
        .expect("recording starts before start_game");
    relative(&mut actual);
    if let Some(difference) = compare(&reference.records, &actual) {
        let mut differences = vec![difference];
        differences.extend(unit_differences(&reference.records, &actual));
        return Err(ReplayError::Difference(differences));
    }
    if !finished {
        return Err(ReplayError::Unfinished { frame: end });
    }
    Ok(())
}

fn paths(root: &Path, expected: usize) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let error = |e| format!("{}: {e}", path.display());
        let kind = path.symlink_metadata().map_err(error)?.file_type();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let batch = name
            .strip_prefix("batch-")
            .is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()));
        if kind.is_dir() && (path == root || path.parent() == Some(root) && batch) {
            for entry in fs::read_dir(&path).map_err(error)? {
                pending.push(entry.map_err(error)?.path());
            }
        } else if kind.is_file()
            && name
                .strip_suffix(".trace.gz")
                .is_some_and(|s| !s.is_empty())
        {
            files.push(path);
        } else {
            return Err(format!(
                "{}: expected <id>.trace.gz or batch-NNNN/",
                path.display()
            ));
        }
    }
    if files.len() != expected {
        return Err(format!(
            "{}: expected {expected} recordings, found {}",
            root.display(),
            files.len()
        ));
    }
    files.sort_unstable();
    Ok(files)
}

/// Validate the whole input first, then keep only the result of each battle in file order.
pub fn replay_all(
    root: &Path,
    expected: usize,
    data: &GameData,
    prefabs: &PrefabData,
) -> Result<Vec<(PathBuf, Option<String>)>, String> {
    let files = paths(root, expected)?;
    let errors = crate::each(&files, |path| {
        let mut version = String::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let reference = Trace::open(path).map_err(|e| e.to_string())?;
            if reference.header.resource != prefabs.resource() {
                version = format!(
                    " (trace resource {}, prefab resource {})",
                    reference.header.resource,
                    prefabs.resource()
                );
            }
            replay(&reference, data, prefabs).map_err(|e| e.to_string())
        }));
        let message = match result {
            Ok(Ok(())) => return None,
            Ok(Err(e)) => e,
            Err(panic) => {
                let reason = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic");
                format!("panic: {reason}")
            }
        };
        Some(message + &version)
    });
    Ok(files.into_iter().zip(errors).collect())
}

#[test]
fn only_a_final_key_can_be_empty_behind_its_delimiter() {
    let head = "trace 3 test\nstage s\nrun seed=0\nF 1\n";
    let text = format!("{head}- buff_new 7 1 0 \n- launch 1 2 0 \n");
    let trace = Trace::parse(&text).unwrap();
    let on = Event::BuffNew {
        uid: 7,
        buff: 1,
        source: 0,
        key: String::new(),
    };
    assert_eq!(trace.records[0].event, on);
    assert_eq!(trace.to_string(), text);
    for row in [
        "buff_new 7 1 0",
        "buff_new 7 1 0  ",
        "buff_new 7 1 0 \t",
        "buff_new 7 1  ",
        "launch 1 2 0",
        "allocate 7 ",
        "draw 0 0 ",
        "create 7  0 1 00000000 00000000",
    ] {
        let text = format!("{head}- {row}\n");
        assert_eq!(Trace::parse(&text).unwrap_err().line, 5, "{row:?}");
    }
    assert!(Trace::parse("trace 3 test\nstage \nrun seed=0\n").is_err());
}

#[test]
fn first_per_unit_keeps_original_ordinals_without_cascading() {
    let die = |uid, frame| Record {
        frame,
        phase: None,
        event: Event::CharRecycle { uid },
    };
    let expected = [die(4, 1), die(2, 2), die(3, 3), die(3, 4)];
    let actual = [die(2, 2), die(3, 4), die(3, 5), die(5, 6)];
    assert_eq!(compare(&expected, &actual).unwrap().uid, Some(4));
    let differences = unit_differences(&expected, &actual);
    assert_eq!(differences.len(), 3);
    assert_eq!(
        differences
            .iter()
            .map(|d| (d.uid.unwrap(), d.ordinal))
            .collect::<Vec<_>>(),
        [(3, 3), (4, 1), (5, 4)]
    );
    assert_eq!(differences[0].field, "frame");
    assert_eq!(differences[1].actual, ABSENT);
    assert_eq!(differences[2].expected, ABSENT);
}
