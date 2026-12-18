//! The simulator and the reference recordings use the same line-oriented trace.

use std::fmt;
use std::str::FromStr;

use crate::engine::{Phase, SchedulerCounts};

#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub header: Header,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub stage_id: String,
    pub inputs: Vec<(String, u64)>,
    pub seed: i32,
    pub counter: u32,
    pub conditions: String,
    pub kinds: Vec<Kind>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub frame: u32,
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

const VERSION: &str = "arknights-sim-trace 1";
const CONDITIONS: &str = "conditions driver=manual deterministic=1 autoReplay=1 recycleFinish=1 delayTile=1 mode=DefaultGameMode";
const PHASES: &[(Option<Phase>, &str)] = &[
    (None, "-"),
    (Some(Phase::ObjectFixedUpdate), "3"),
    (Some(Phase::CoroutineSimulateTick), "7"),
];

fn phase_text(phase: Option<Phase>) -> &'static str {
    PHASES
        .iter()
        .find(|(p, _)| *p == phase)
        .expect("trace records occur only outside a tick or in phase 3 or 7")
        .1
}

fn token(s: &str) -> Option<&str> {
    (!s.is_empty() && !s.contains(|c: char| c.is_whitespace() || c.is_control())).then_some(s)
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

fn input(s: &str) -> Option<(&str, u64)> {
    let (name, value) = s.strip_prefix("input ")?.rsplit_once(' ')?;
    Some((name, hex(value, 16)?))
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

        fn write_counts(f: &mut fmt::Formatter<'_>, counts: &SchedulerCounts) -> fmt::Result {
            write!(f, "{}", counts.$first)?;
            $(write!(f, ",{}", counts.$rest)?;)+
            Ok(())
        }
    };
}

counts!(
    wave_enemies,
    final_enemies,
    spawned_enemies_cnt,
    spawned_waves_cnt,
    finished_enemies_cnt
);

macro_rules! read_field {
    ($words:ident, $field:ident: bool = $yes:literal | $no:literal) => {
        match $words.next() {
            Some($yes) => Ok(true),
            Some($no) => Ok(false),
            _ => Err(concat!(stringify!($field), ": ", $yes, " or ", $no)),
        }
    };
    ($words:ident, state: i32) => {
        match $words.next() {
            Some("1") => Ok(1),
            Some("-1") => Ok(-1),
            _ => Err("state: 1 or -1"),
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
            .ok_or("counts: five comma-separated unsigned decimals")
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

macro_rules! write_field {
    ($f:ident, $field:ident: bool = $yes:literal | $no:literal) => {
        $f.write_str(if *$field { $yes } else { $no })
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

// The declaration order is also the wire order, both for kinds and within an event.
macro_rules! events {
    ($($kind:ident $name:literal { $($field:ident: $ty:tt $(= $yes:literal | $no:literal)?),+ })+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind { $($kind,)+ }

        #[derive(Clone, Debug, PartialEq)]
        pub enum Event { $($kind { $($field: $ty,)+ },)+ }

        impl Kind {
            const EXPECTED: &'static str = concat!("kinds in order:", $(" ", $name,)+);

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
                            $($field: read_field!(words, $field: $ty $(= $yes | $no)?)?,)+
                        };
                        if words.next().is_some() {
                            return Err(concat!($name, $(" ", stringify!($field),)+ " (no extra fields)"));
                        }
                        Ok(event)
                    })+
                }
            }

            fn write(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.kind().name())?;
                match self {
                    $(Self::$kind { $($field),+ } => {
                        $(f.write_str(" ")?;
                        write_field!(f, $field: $ty $(= $yes | $no)?)?;)+
                    })+
                }
                Ok(())
            }
        }
    };
}

events! {
    Wave "wave" { index: usize, start: bool = "start" | "release" }
    Action "action" { wave: usize, fragment: usize, queue_index: usize, action_type: u32 }
    Allocate "allocate" { uid: u32 }
    Foot "foot" { uid: u32, offset: (u32, u32) }
    Spawn "spawn" { uid: u32, prefab_key: String, route_index: usize, position: (u32, u32), counts: SchedulerCounts }
    Tick "tick" { uid: u32, state: i32, cursor_index: i32, position: (u32, u32), velocity: (u32, u32) }
    Finish "finish" { uid: u32, position: (u32, u32), counts: SchedulerCounts, life: i32 }
    Recycle "recycle" { uid: u32, counts: SchedulerCounts }
    FinishGame "finish_game" { win: bool = "win" | "lose", life: i32, counts: SchedulerCounts }
}

impl fmt::Display for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let h = &self.header;
        writeln!(f, "{VERSION}")?;
        writeln!(f, "stage {}", h.stage_id)?;
        for (name, value) in &h.inputs {
            writeln!(f, "input {name} {value:016x}")?;
        }
        writeln!(f, "run seed={} counter={}", h.seed, h.counter)?;
        writeln!(f, "conditions {}", h.conditions)?;
        f.write_str("kinds")?;
        for kind in &h.kinds {
            write!(f, " {}", kind.name())?;
        }
        writeln!(f)?;
        let mut frame = None;
        for record in &self.records {
            if frame != Some(record.frame) {
                writeln!(f, "F {}", record.frame)?;
                frame = Some(record.frame);
            }
            write!(f, "{} ", phase_text(record.phase))?;
            record.event.write(f)?;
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
    fn take<T>(
        &mut self,
        expected: &'static str,
        parse: impl FnOnce(&'a str) -> Option<T>,
    ) -> Result<T, ParseError> {
        self.line += 1;
        let error = ParseError {
            line: self.line,
            expected,
        };
        let Some((line, rest)) = self.rest.split_once('\n') else {
            return Err(error);
        };
        self.rest = rest;
        parse(line).ok_or(error)
    }

    fn header(&mut self) -> Result<Header, ParseError> {
        self.take(VERSION, |s| (s == VERSION).then_some(()))?;
        let stage_id = self.take("stage <stageId>", |s| token(s.strip_prefix("stage ")?))?;
        let mut inputs = Vec::new();
        for (name, expected) in [
            ("row", "input row <16 lower-case hex digits>"),
            ("level", "input level <16 lower-case hex digits>"),
        ] {
            let value = self.take(expected, |s| {
                let (label, value) = input(s)?;
                (name == label).then_some(value)
            })?;
            inputs.push((name.to_owned(), value));
        }
        // Missing lines must survive parsing so compare can identify the absent input.
        let mut previous = "";
        while self.rest.starts_with("input ") {
            let (name, value) = self.take(
                "input enemy|prefab <prefabKey> <16 lower-case hex digits> in ascending order",
                |s| {
                    let (name, value) = input(s)?;
                    let (group, key) = name.split_once(' ')?;
                    token(key)?;
                    (matches!(group, "enemy" | "prefab") && name > previous)
                        .then_some((name, value))
                },
            )?;
            previous = name;
            inputs.push((name.to_owned(), value));
        }
        let (seed, counter) = self.take("run seed=<i32> counter=<u32>", |s| {
            let (seed, counter) = s.strip_prefix("run seed=")?.split_once(" counter=")?;
            Some((decimal(seed)?, decimal(counter)?))
        })?;
        let conditions = self.take(CONDITIONS, |s| {
            s.strip_prefix("conditions ").filter(|_| s == CONDITIONS)
        })?;
        let kinds = self.take(Kind::EXPECTED, |s| {
            let mut kinds = Vec::new();
            for name in s.strip_prefix("kinds ")?.split(' ') {
                let kind = Kind::parse(name)?;
                if kinds
                    .last()
                    .is_some_and(|&last| last as usize >= kind as usize)
                {
                    return None;
                }
                kinds.push(kind);
            }
            Some(kinds)
        })?;
        Ok(Header {
            stage_id: stage_id.to_owned(),
            inputs,
            seed,
            counter,
            conditions: conditions.to_owned(),
            kinds,
        })
    }
}

impl Trace {
    pub fn parse(text: &str) -> Result<Trace, ParseError> {
        let mut lines = Lines {
            rest: text,
            line: 0,
        };
        let header = lines.header()?;
        let mut records = Vec::new();
        while !lines.rest.is_empty() {
            let frame = lines.take("F <strictly increasing u32 frame>", |s| {
                let frame = decimal(s.strip_prefix("F ")?)?;
                if records.last().is_some_and(|r: &Record| r.frame >= frame) {
                    return None;
                }
                Some(frame)
            })?;
            loop {
                let line = lines.take("<phase> <kind> <fields> followed by LF", Some)?;
                let (phase, event) = parse_record(line).map_err(|expected| ParseError {
                    line: lines.line,
                    expected,
                })?;
                records.push(Record {
                    frame,
                    phase,
                    event,
                });
                if lines.rest.is_empty() || lines.rest.starts_with('F') {
                    break;
                }
            }
        }
        Ok(Self { header, records })
    }
}

fn parse_record(line: &str) -> Result<(Option<Phase>, Event), &'static str> {
    let mut words = line.split(' ');
    let phase = words.next();
    let &(phase, _) = PHASES
        .iter()
        .find(|(_, s)| Some(*s) == phase)
        .ok_or("phase: - or 3 or 7")?;
    let kind = words.next().and_then(Kind::parse).ok_or(Kind::EXPECTED)?;
    Ok((phase, Event::parse(kind, words)?))
}
