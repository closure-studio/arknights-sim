//! The simulator and the reference recordings use the same line-oriented trace.

use std::fmt;
use std::str::FromStr;

use crate::engine::{GameResult, Phase, SchedulerCounts};

/// Hand-built traces must follow the [Header] constraints and use nondecreasing
/// frames. Stage IDs and prefab keys must be nonempty, with no whitespace or controls.
///
/// # Panics
/// Formatting (including `to_string()`) panics on an empty [Header::kinds] or a
/// phase outside the set allowed by [Record::phase].
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub header: Header,
    pub records: Vec<Record>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub stage_id: String,
    /// `row`, `level`, then `enemy <key>` and `prefab <key>`, strictly ascending within each group.
    pub inputs: Vec<(String, u64)>,
    pub seed: i32,
    pub counter: u32,
    /// The fixed conditions body accepted by [Trace::parse], without the `conditions ` prefix.
    pub conditions: String,
    /// Coverage is a nonempty, strictly ascending subset in [Kind] declaration order.
    pub kinds: Vec<Kind>,
}

impl Header {
    pub(crate) fn for_simulator(
        stage_id: String,
        inputs: Vec<(String, u64)>,
        seed: i32,
        counter: u32,
    ) -> Self {
        Self {
            stage_id,
            inputs,
            seed,
            counter,
            conditions: CONDITIONS["conditions ".len()..].to_owned(),
            kinds: Kind::ALL.to_vec(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub frame: u32,
    /// Only `None`, [Phase::ObjectFixedUpdate] and [Phase::CoroutineSimulateTick] have wire tokens.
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

#[derive(Clone, Debug, PartialEq)]
pub struct HeaderMismatch {
    pub field: String,
    pub reference: String,
    pub simulated: String,
}

impl fmt::Display for HeaderMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "header mismatch at {}: reference {}, simulated {}",
            self.field, self.reference, self.simulated
        )
    }
}

impl std::error::Error for HeaderMismatch {}

#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// One-based position in the sequence covered by the reference.
    pub ordinal: usize,
    pub frame: u32,
    pub phase: Option<Phase>,
    pub kind: Kind,
    pub uid: Option<u32>,
    pub field: &'static str,
    pub reference: String,
    pub simulated: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// Pairs examined, including a differing pair but not an unpaired record.
    pub compared: usize,
    pub difference: Option<Difference>,
    pub unverified: Vec<(Kind, usize)>,
}

const ABSENT: &str = "absent";
const FIXED_INPUTS: [(&str, &str); 2] = [
    ("row", "input row <16 lower-case hex digits>"),
    ("level", "input level <16 lower-case hex digits>"),
];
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
        .expect("caller bug: trace record emitted in a phase other than None, 3 or 7")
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
    spawned_enemies_cnt,
    spawned_waves_cnt,
    finished_enemies_cnt
);

macro_rules! read_field {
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
    ($a:ident, $b:ident: (u32, u32)) => {{
        let (field, reference, simulated) = if $a.0 != $b.0 {
            (concat!(stringify!($a), ".x"), $a.0, $b.0)
        } else {
            (concat!(stringify!($a), ".y"), $a.1, $b.1)
        };
        (
            field,
            format!("{reference:08x}"),
            format!("{simulated:08x}"),
        )
    }};
    ($a:ident, $b:ident: SchedulerCounts) => {
        count_change($a, $b)
    };
    ($a:ident, $b:ident: $ty:ident = { $($value:pat => $name:literal),+ }) => {{
        let name = |value: &$ty| match value { $($value => $name,)+ };
        (stringify!($a), name($a).into(), name($b).into())
    }};
    ($a:ident, $b:ident: $ty:ident) => {
        (stringify!($a), $a.to_string(), $b.to_string())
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

        /// In [Event::Tick], `state` is true for MOVE (`1`) and false for stopped (`-1`).
        #[derive(Clone, Debug, PartialEq)]
        pub enum Event { $($kind { $($field: $ty,)+ },)+ }

        impl Kind {
            const ALL: &[Self] = &[$(Self::$kind,)+];
            const EXPECTED_LIST: &'static str = concat!("kinds in order:", $(" ", $name,)+);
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

            fn uid(&self) -> Option<u32> {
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
    Wave "wave" { index: usize, start: bool = { true => "start", false => "release" } }
    Action "action" { wave: usize, fragment: usize, queue_index: usize, action_type: u32 }
    Allocate "allocate" { uid: u32 }
    Foot "foot" { uid: u32, offset: (u32, u32) }
    Spawn "spawn" { uid: u32, prefab_key: String, route_index: usize, position: (u32, u32), counts: SchedulerCounts }
    Tick "tick" { uid: u32, state: bool = { true => "1", false => "-1" }, cursor_index: i32, position: (u32, u32), velocity: (u32, u32) }
    Finish "finish" { uid: u32, position: (u32, u32), counts: SchedulerCounts, life: i32 }
    Recycle "recycle" { uid: u32, counts: SchedulerCounts }
    FinishGame "finish_game" { result: GameResult = { GameResult::Win => "win", GameResult::Lose => "lose" }, life: i32, counts: SchedulerCounts }
}

impl Record {
    fn write(&self, f: &mut impl fmt::Write) -> fmt::Result {
        write!(f, "{} ", phase_text(self.phase))?;
        self.event.write(f)
    }

    fn change(&self, other: &Self) -> Option<Change> {
        if self.frame != other.frame {
            return Some(("frame", self.frame.to_string(), other.frame.to_string()));
        }
        if self.phase != other.phase {
            return Some((
                "phase",
                phase_text(self.phase).into(),
                phase_text(other.phase).into(),
            ));
        }
        self.event.change(&other.event)
    }

    fn difference(&self, ordinal: usize, (field, reference, simulated): Change) -> Difference {
        Difference {
            ordinal,
            frame: self.frame,
            phase: self.phase,
            kind: self.event.kind(),
            uid: self.event.uid(),
            field,
            reference,
            simulated,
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
        let h = &self.header;
        assert!(!h.kinds.is_empty(), "caller bug: empty trace kinds");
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
        self.take(VERSION, |s| (s == VERSION).then_some(()))?;
        let stage_id = self.take("stage <stageId>", |s| token(s.strip_prefix("stage ")?))?;
        let mut inputs = Vec::new();
        for (name, expected) in FIXED_INPUTS {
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
        let (seed, mut fields) = self.take("run: seed=<i32>", |s| {
            let mut fields = s.strip_prefix("run seed=")?.splitn(2, ' ');
            Some((decimal(fields.next()?)?, fields))
        })?;
        let counter = fields
            .next()
            .and_then(|s| decimal(s.strip_prefix("counter=")?))
            .ok_or_else(|| self.error("run: counter=<u32>"))?;
        self.take(CONDITIONS, |s| (s == CONDITIONS).then_some(()))?;
        let mut header = Header::for_simulator(stage_id.to_owned(), inputs, seed, counter);
        self.take(Kind::EXPECTED_LIST, |s| {
            let mut names = s.strip_prefix("kinds ")?.split(' ').peekable();
            // Only a subsequence of the simulator's kind table can consume every name.
            header
                .kinds
                .retain(|kind| names.next_if_eq(&kind.name()).is_some());
            names.next().is_none().then_some(header)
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
            let frame = lines.take("F <strictly increasing u32 frame>, LF, record", |s| {
                let frame = decimal(s.strip_prefix("F ")?)?;
                if records.last().is_some_and(|r: &Record| r.frame >= frame) {
                    return None;
                }
                Some(frame)
            })?;
            let start = records.len();
            while !lines.rest.is_empty() && !lines.rest.starts_with('F') {
                let line = lines.take("<phase> <kind> <fields> followed by LF", Some)?;
                let (phase, event) =
                    parse_record(line).map_err(|expected| lines.error(expected))?;
                records.push(Record {
                    frame,
                    phase,
                    event,
                });
            }
            if records.len() == start {
                return Err(lines.error("record after F: <phase> <kind> <fields>"));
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

impl HeaderMismatch {
    fn new(
        field: impl Into<String>,
        reference: impl Into<String>,
        simulated: impl Into<String>,
    ) -> Self {
        Self {
            field: field.into(),
            reference: reference.into(),
            simulated: simulated.into(),
        }
    }
}

fn compare_headers(a: &Header, b: &Header) -> Result<(), HeaderMismatch> {
    if a.stage_id != b.stage_id {
        return Err(HeaderMismatch::new("stage", &a.stage_id, &b.stage_id));
    }
    for i in 0..a.inputs.len().max(b.inputs.len()) {
        let left = a.inputs.get(i);
        let right = b.inputs.get(i);
        if left == right {
            continue;
        }
        // The earlier name is absent on the other side, not a changed value of its neighbor.
        let (name, _) = [left, right]
            .into_iter()
            .flatten()
            .min_by_key(|(name, _)| {
                let rank = FIXED_INPUTS
                    .iter()
                    .position(|(key, _)| key == name)
                    .unwrap_or(FIXED_INPUTS.len());
                (rank, name)
            })
            .expect("at least one input exists at this index");
        let value = |entry: Option<&(String, u64)>| match entry {
            Some((key, value)) if key == name => format!("{value:016x}"),
            _ => ABSENT.to_owned(),
        };
        return Err(HeaderMismatch::new(
            format!("input {name}"),
            value(left),
            value(right),
        ));
    }
    if (a.seed, a.counter) != (b.seed, b.counter) {
        let run = |h: &Header| format!("seed={} counter={}", h.seed, h.counter);
        return Err(HeaderMismatch::new("run", run(a), run(b)));
    }
    if a.conditions != b.conditions {
        return Err(HeaderMismatch::new(
            "conditions",
            &a.conditions,
            &b.conditions,
        ));
    }
    Ok(())
}

/// # Panics
/// Reporting a difference panics if it needs to format an unsupported [Record::phase].
pub fn compare(reference: &Trace, simulated: &Trace) -> Result<Comparison, HeaderMismatch> {
    compare_headers(&reference.header, &simulated.header)?;
    let mut covered = [false; Kind::ALL.len()];
    let mut skipped = [0; Kind::ALL.len()];
    for &kind in &reference.header.kinds {
        covered[kind as usize] = true;
    }
    let full_coverage = covered.iter().all(|&listed| listed);
    // A reference can withdraw coverage in its header without rewriting the body.
    let mut records = reference
        .records
        .iter()
        .filter(|r| covered[r.event.kind() as usize]);
    let mut compared = 0;
    let mut difference = None;
    for actual in &simulated.records {
        let index = actual.event.kind() as usize;
        if !covered[index] {
            skipped[index] += 1;
            continue;
        }
        if difference.is_some() {
            continue;
        }
        difference = match records.next() {
            Some(expected) => {
                compared += 1;
                expected
                    .change(actual)
                    .map(|change| expected.difference(compared, change))
            }
            None => Some(actual.difference(compared + 1, ("record", ABSENT.into(), actual.text()))),
        };
        // With partial coverage, finish counting skipped kinds even after the first difference.
        if difference.is_some() && full_coverage {
            break;
        }
    }
    if difference.is_none() {
        difference = records
            .next()
            .map(|r| r.difference(compared + 1, ("record", r.text(), ABSENT.into())));
    }
    let unverified = Kind::ALL
        .iter()
        .copied()
        .zip(skipped)
        .filter(|&(_, count)| count != 0)
        .collect();
    Ok(Comparison {
        compared,
        difference,
        unverified,
    })
}
