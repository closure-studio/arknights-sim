//! The simulator and the reference recordings use the same line-oriented trace: the battle
//! inputs, then `F <frame>` groups of `<phase> <kind> <fields>` records in execution order.

use std::fmt;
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
    pub stage_id: String,
    pub seed: i32,
    /// The global UID counter at StartGame.
    pub counter: u32,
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

type Slots = Box<Panel>;
type Uids = Vec<u32>;
/// The key of a buff, which is empty for some inline ones (273F364).
type BuffKey = String;

macro_rules! read_field {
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
            .ok_or("counts: five comma-separated unsigned decimals")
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

macro_rules! write_field {
    ($f:ident,$field:ident: Uids)=>{{for (i,uid) in $field.iter().enumerate(){if i>0{$f.write_str(",")?;}write!($f,"{uid}")?;}Ok::<_,fmt::Error>(())}};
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
    Start "start" { cost:i32, cap:i32, limit:usize }
    Cost "cost" { cost: i32 }
    CostMod "cost_mod" { uid:u32, delta:i32 }
    Card "card" { card:u32, from:u8, to:u8, period:i64, finishes:u32 }
    Init "init" { uid:u32, slots:Slots }
    Panel "panel" { uid:u32, hp:i64, slots:Slots }
    Preset "preset" { uid:u32, character:String }
    Deploy "deploy" { uid:u32, card:u32, row:i32, col:i32, direction:u8 }
    CharState "char_state" { uid:u32, from:i32, to:i32 }
    CharFinish "char_finish" { uid:u32, reason:i32, hp:i64 }
    Search "search" {uid:u32, volume:i32, count:usize}
    Block "block" {uid:u32, enemy:u32, volume:i32, count:usize}
    Unblock "unblock" {uid:u32, enemy:u32, volume:i32}
    UnblockAll "unblock_all" {uid:u32, enemies:Uids}
    Cast "cast" {uid:u32, target:u32, cooldown:i64}
    AnimEvent "anim_event" {uid:u32}
    Launch "launch" {uid:u32,source:u32,key:String}
    Fly "fly" {uid:u32,position:(u32,u32),time:i64}
    FlyEnd "fly_end" {uid:u32,time:i64}
    ProjReached "proj_reached" {uid:u32}
    Impact "impact" {uid:u32,target:u32,force:u8,result:u8}
    ProjStop "proj_stop" {uid:u32}
    ProjRecycle "proj_recycle" {uid:u32}
    Die "die" {uid:u32}
    Effect "effect" {uid:u32,target:u32}
    CastEnd "cast_end" {uid:u32, reason:i32, before:i64, after:i64}
    Draw "draw" {index:u32,value:u32,consumer:String}
    Damage "damage" {uid:u32,source:u32,before:i64,amount:i64,delta:i64,after:i64}
    Cancel "cancel" {uid:u32,source:u32,reason:i32}
    Recover "recover" {uid:u32,before:i64,after:i64}
    Skill "skill" {uid:u32,sp:i64}
    BuffOn "buff_on" {uid:u32,buff:u32,source:u32,key:BuffKey}
    BuffOff "buff_off" {uid:u32,buff:u32}
    HpZero "hp_zero" {uid:u32}
    Death "death" {uid:u32,position:(u32,u32), counts:SchedulerCounts}
    EnemyState "enemy_state" {uid:u32,from:i32,to:i32}
    CharRecycle "char_recycle" { uid:u32 }
    Wave "wave" { index: usize, start: bool = { true => "start", false => "release" } }
    Action "action" { wave: usize, fragment: usize, queue_index: usize, action_type: u32 }
    Allocate "allocate" { uid: u32 }
    Foot "foot" { uid: u32, offset: (u32, u32) }
    Spawn "spawn" { uid: u32, prefab_key: String, route_index: usize, position: (u32, u32), counts: SchedulerCounts }
    Tick "tick" { uid: u32, state: i32, cursor_index: i32, position: (u32, u32), velocity: (u32, u32) }
    Finish "finish" { uid: u32, position: (u32, u32), counts: SchedulerCounts, life: i32 }
    Recycle "recycle" { uid: u32, counts: SchedulerCounts }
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
            stage_id,
            seed,
            counter,
            input,
        } = &self.header;
        writeln!(f, "stage {stage_id}")?;
        writeln!(f, "run seed={seed} counter={counter}")?;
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
        let stage_id = self.take("stage <stageId>", |s| token(s.strip_prefix("stage ")?))?;
        let (seed, mut fields) = self.take("run: seed=<i32>", |s| {
            let mut fields = s.strip_prefix("run seed=")?.splitn(2, ' ');
            Some((decimal(fields.next()?)?, fields))
        })?;
        let counter = fields
            .next()
            .and_then(|s| decimal(s.strip_prefix("counter=")?))
            .ok_or_else(|| self.error("run: counter=<u32>"))?;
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
            stage_id: stage_id.to_owned(),
            seed,
            counter,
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
    let phase = words
        .next()
        .and_then(parse_phase)
        .ok_or("phase: - or decimal 1 to 9")?;
    let kind = words.next().and_then(Kind::parse).ok_or(Kind::EXPECTED)?;
    Ok((phase, Event::parse(kind, words)?))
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
    Difference(Difference),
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
            Self::Difference(difference) => write!(f, "{difference}"),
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
        counter,
        input,
    } = &reference.header;
    let stage = Run::load(data, stage_id, prefabs, input).map_err(ReplayError::Load)?;
    let end = reference.records.last().map_or(0, |r| r.frame);
    let mut battle = BattleController::new(*seed);
    battle.record_trace();
    battle
        .start_recording_at(Arc::new(stage), *counter)
        .map_err(|actual| {
            ReplayError::Difference(Difference {
                ordinal: 1,
                frame: 0,
                phase: None,
                kind: Kind::Start,
                uid: None,
                field: "counter",
                expected: counter.to_string(),
                actual: actual.to_string(),
            })
        })?;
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
    let actual = battle.trace().expect("recording starts before start_game");
    if let Some(difference) = compare(&reference.records, actual) {
        for unit in unit_differences(&reference.records, actual) {
            eprintln!("{stage_id}: first for unit: {unit}");
        }
        return Err(ReplayError::Difference(difference));
    }
    if !finished {
        return Err(ReplayError::Unfinished { frame: end });
    }
    Ok(())
}

/// An inline BuffData can have an empty key (273F364). The delimiter tells it from a missing one.
#[test]
fn only_the_key_of_a_buff_can_be_empty_behind_its_delimiter() {
    let head = "stage s\nrun seed=0 counter=0\nF 1\n";
    let text = format!("{head}- buff_on 7 1 0 \n");
    let trace = Trace::parse(&text).unwrap();
    let on = Event::BuffOn {
        uid: 7,
        buff: 1,
        source: 0,
        key: String::new(),
    };
    assert_eq!(trace.records[0].event, on);
    assert_eq!(trace.to_string(), text);
    for row in [
        "buff_on 7 1 0",
        "buff_on 7 1 0  ",
        "buff_on 7 1 0 \t",
        "buff_on 7 1  ",
        "launch 1 2 ",
        "preset 7 ",
        "draw 0 0 ",
        "spawn 7  0 00000000 00000000 1,1,1,1,0",
    ] {
        let text = format!("{head}- {row}\n");
        assert_eq!(Trace::parse(&text).unwrap_err().line, 4, "{row:?}");
    }
    assert!(Trace::parse("stage \nrun seed=0 counter=0\n").is_err());
}

#[test]
fn first_per_unit_keeps_original_ordinals_without_cascading() {
    let die = |uid, frame| Record {
        frame,
        phase: None,
        event: Event::Die { uid },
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
