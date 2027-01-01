//! Reading fields, and what is wrong with them. A load goes on after a failure: whoever finds one puts
//! it into the [`Log`] and gives back [`Reported`], so only what needs the missing value is left out.

use serde_json::value::RawValue;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Why something does not load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// The data is good, but this simulator lacks what executes it.
    MissingPart,
    /// The data contradicts itself or names what does not exist.
    BadData,
    /// It belongs to a way of playing that this simulator does not have.
    OutOfScope,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MissingPart => "missing part",
            Self::BadData => "bad data",
            Self::OutOfScope => "out of scope",
        })
    }
}

/// What a value breaks. All but the first two are missing parts, each named after what has to execute
/// the value: whoever builds that removes the variant, and the compiler lists what still refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    Data(&'static str),
    Scope(&'static str),
    /// Abilities, their animations and the modes that hold them.
    Abilities(&'static str),
    Projectiles(&'static str),
    /// Skills, talents, traits and modules.
    Skills(&'static str),
    /// Cards and deployment.
    Cards(&'static str),
    /// Enemies and their movement.
    Enemies(&'static str),
    /// Waves and their actions.
    Waves(&'static str),
    /// Runes, presets, stories, scripts and the options of a level.
    Levels(&'static str),
}

impl Rule {
    pub fn text(self) -> &'static str {
        match self {
            Self::Data(text)
            | Self::Scope(text)
            | Self::Abilities(text)
            | Self::Projectiles(text)
            | Self::Skills(text)
            | Self::Cards(text)
            | Self::Enemies(text)
            | Self::Waves(text)
            | Self::Levels(text) => text,
        }
    }
}

/// A PPtr field that does not lead to a component of its declared class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceError {
    pub file: PathBuf,
    pub path: String,
    pub file_id: i32,
    pub path_id: i64,
    pub problem: ReferenceProblem,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReferenceProblem {
    /// Local, but the record has no such object.
    Missing,
    /// Points into another serialized file.
    External,
    Class {
        expected: &'static str,
        actual: String,
    },
}

impl fmt::Display for ReferenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (file, path) = (self.file.display(), &self.path);
        let (file_id, path_id) = (self.file_id, self.path_id);
        write!(f, "{file}: {path}: reference [{file_id},{path_id}] ")?;
        match &self.problem {
            ReferenceProblem::Missing => write!(f, "names no object in this record"),
            ReferenceProblem::External => {
                write!(f, "is external; require a local object (file ID 0)")
            }
            ReferenceProblem::Class { expected, actual } => {
                write!(f, "names {actual}; require {expected}")
            }
        }
    }
}

/// One thing that keeps a load from succeeding. Its path names the place and who uses it.
#[derive(Clone, Debug)]
pub enum Failure {
    /// No table of parts has this class.
    Unregistered {
        file: PathBuf,
        path: String,
        class: String,
    },
    /// Nothing in a battle brings this event yet. The `owner` that will is a task of
    /// P5_BATTLE_FRAMEWORK.md or a game mode.
    Unwired {
        file: PathBuf,
        path: String,
        event: String,
        owner: &'static str,
    },
    /// No reader reads this field.
    Unread {
        file: PathBuf,
        path: String,
    },
    Refused {
        file: PathBuf,
        path: String,
        rule: Rule,
    },
    Read {
        path: PathBuf,
        source: Arc<std::io::Error>,
    },
    Syntax {
        path: PathBuf,
        source: Arc<dyn Error + Send + Sync>,
    },
    Shape {
        file: PathBuf,
        path: String,
        expected: &'static str,
    },
    Reference(ReferenceError),
}

impl Failure {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Read { .. }
            | Self::Syntax { .. }
            | Self::Shape { .. }
            | Self::Reference(_)
            | Self::Refused {
                rule: Rule::Data(_),
                ..
            } => Kind::BadData,
            Self::Refused {
                rule: Rule::Scope(_),
                ..
            } => Kind::OutOfScope,
            Self::Unregistered { .. }
            | Self::Unwired { .. }
            | Self::Unread { .. }
            | Self::Refused { .. } => Kind::MissingPart,
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let at = |f: &mut fmt::Formatter<'_>, file: &Path, path: &str| {
            write!(f, "{}: {path}: ", file.display())
        };
        match self {
            Self::Unregistered { file, path, class } => {
                at(f, file, path)?;
                write!(f, "no part is registered for {class}")
            }
            Self::Unwired {
                file,
                path,
                event,
                owner,
            } => {
                at(f, file, path)?;
                write!(f, "nothing brings the event {event} yet ({owner})")
            }
            Self::Unread { file, path } => {
                at(f, file, path)?;
                write!(f, "expected known field")
            }
            Self::Refused { file, path, rule } => {
                at(f, file, path)?;
                f.write_str(rule.text())
            }
            Self::Read { path, source } => write!(f, "cannot read {}: {source}", path.display()),
            Self::Syntax { path, source } => {
                write!(f, "invalid JSON in {}: {source}", path.display())
            }
            Self::Shape {
                file,
                path,
                expected,
            } => {
                at(f, file, path)?;
                write!(f, "expected {expected}")
            }
            Self::Reference(error) => error.fmt(f),
        }
    }
}

/// Everything that keeps a load from succeeding, in the order in which it reads the data. It has at
/// least one failure, and none twice.
#[derive(Clone, Debug)]
pub struct LoadError(Vec<Failure>);

impl LoadError {
    pub fn failures(&self) -> &[Failure] {
        &self.0
    }
}

/// One line for each failure.
impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, failure) in self.0.iter().enumerate() {
            let end = if i == 0 { "" } else { "\n" };
            write!(f, "{end}{failure}")?;
        }
        Ok(())
    }
}

impl Error for LoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self.0.first()? {
            Failure::Read { source, .. } => Some(&**source),
            Failure::Syntax { source, .. } => Some(&**source),
            _ => None,
        }
    }
}

/// Stands for a value that is missing because of a failure which is in the log already.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reported(());

pub(crate) type Result<T> = std::result::Result<T, Reported>;

/// The failures of a load.
#[derive(Default)]
pub(crate) struct Log(RefCell<(BTreeSet<String>, Vec<Failure>)>);

impl Log {
    /// What `read` makes, or every failure that it reports, those included after which it went on.
    pub fn load<T>(read: impl FnOnce(&Self) -> Result<T>) -> std::result::Result<T, LoadError> {
        let log = Self::default();
        let value = read(&log);
        let (_, failures) = log.0.into_inner();
        match value {
            Ok(value) if failures.is_empty() => Ok(value),
            _ => Err(LoadError(failures)),
        }
    }

    /// Two failures with one text are one cause at one place.
    pub fn report(&self, failure: Failure) -> Reported {
        let (known, failures) = &mut *self.0.borrow_mut();
        if known.insert(failure.to_string()) {
            failures.push(failure);
        }
        Reported(())
    }

    /// Reports at least one failure.
    pub fn report_all(&self, failures: impl Iterator<Item = Failure>) -> Reported {
        for failure in failures {
            self.report(failure);
        }
        Reported(())
    }

    pub fn refuse(&self, file: &Path, path: impl Into<String>, rule: Rule) -> Reported {
        self.report(Failure::Refused {
            file: file.into(),
            path: path.into(),
            rule,
        })
    }

    /// Reports what a check found in a record, now that `path` names who uses it.
    pub fn broken(&self, file: &Path, path: &str, broken: &[Broken]) -> Reported {
        self.report_all(broken.iter().map(|(field, fault)| {
            let (file, path) = (file.into(), format!("{path}{field}"));
            match fault {
                Fault::Rule(rule) => Failure::Refused {
                    file,
                    path,
                    rule: *rule,
                },
                Fault::Unread => Failure::Unread { file, path },
                Fault::Unregistered(class) => Failure::Unregistered {
                    file,
                    path: path.trim_end_matches(['.', ' ']).into(),
                    class: class.clone(),
                },
            }
        }))
    }

    pub fn shape(&self, file: &Path, path: String, expected: &'static str) -> Reported {
        self.report(shape(file, path, expected))
    }

    pub fn failed(&self) -> bool {
        !self.0.borrow().1.is_empty()
    }

    /// Reports the classes and events in `found` that nothing has, but for those that a failure so far or one of
    /// `allowed` tells.
    pub fn report_missing<'a>(
        &self,
        found: &LoadError,
        allowed: impl Iterator<Item = &'a Failure>,
    ) {
        let missing = |failure: &Failure| match failure {
            Failure::Unregistered { class, .. } => Some(class.clone()),
            Failure::Unwired { event, .. } => Some(event.clone()),
            _ => None,
        };
        let mut known: BTreeSet<_> = allowed.filter_map(missing).collect();
        known.extend(self.0.borrow().1.iter().filter_map(missing));
        for failure in found.failures() {
            if missing(failure).is_some_and(|name| known.insert(name)) {
                self.report(failure.clone());
            }
        }
    }

    /// The failures so far.
    pub fn failures(self) -> Vec<Failure> {
        self.0.into_inner().1
    }

    pub fn text(&self, path: &Path) -> Result<String> {
        let bytes = fs::read(path).map_err(|source| {
            self.report(Failure::Read {
                path: path.into(),
                source: Arc::new(source),
            })
        })?;
        String::from_utf8(bytes).map_err(|source| self.syntax(path, source))
    }

    pub fn parse(&self, path: &Path, bytes: &[u8]) -> Result<Value> {
        serde_json::from_slice(bytes).map_err(|source| self.syntax(path, source))
    }

    pub fn json(&self, path: &Path) -> Result<Value> {
        self.parse(path, self.text(path)?.as_bytes())
    }

    pub fn syntax(&self, path: &Path, source: impl Error + Send + Sync + 'static) -> Reported {
        self.report(Failure::Syntax {
            path: path.into(),
            source: Arc::new(source),
        })
    }
}

/// Every value, once each was tried.
pub(crate) fn every<T>(values: impl Iterator<Item = Result<T>>) -> Result<Vec<T>> {
    let values: Vec<_> = values.collect();
    values.into_iter().collect()
}

/// Makes the rule of one task out of its text.
pub(crate) type Topic = fn(&'static str) -> Rule;

/// What is wrong with a field of a stored record.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Fault {
    Rule(Rule),
    /// Nobody reads it.
    Unread,
    /// No table of parts has this class.
    Unregistered(String),
}

/// A field below a stored record, and its fault.
pub(crate) type Broken = (String, Fault);

/// The [`Log`] of a check whose user is not known yet: what it finds is below `path` in the record.
pub(crate) struct Faults<'a> {
    list: &'a RefCell<Vec<Broken>>,
    path: String,
}

impl Faults<'_> {
    /// What `check` makes, or everything that it reports.
    pub fn read<T>(
        check: impl FnOnce(&Faults<'_>) -> Result<T>,
    ) -> std::result::Result<T, Vec<Broken>> {
        let list = RefCell::default();
        let value = check(&Faults {
            list: &list,
            path: String::new(),
        });
        let list = list.into_inner();
        match value {
            Ok(value) if list.is_empty() => Ok(value),
            _ => Err(list),
        }
    }

    pub fn below(&self, path: &str) -> Faults<'_> {
        Faults {
            list: self.list,
            path: format!("{}{path}", self.path),
        }
    }

    pub fn reject(&self, field: &str, rule: Rule) -> Reported {
        self.add(field, Fault::Rule(rule))
    }

    /// Refuses a class that no table of parts has.
    pub fn unregistered(&self, class: &str) -> Reported {
        self.add("", Fault::Unregistered(class.into()))
    }

    /// Reports a field that nobody has read.
    pub fn unread(&self, field: &str) -> Reported {
        self.add(field, Fault::Unread)
    }

    fn add(&self, field: &str, fault: Fault) -> Reported {
        let broken = (format!("{}{field}", self.path), fault);
        let mut list = self.list.borrow_mut();
        if !list.contains(&broken) {
            list.push(broken);
        }
        Reported(())
    }

    /// Reports a broken rule that nothing after it depends on.
    pub fn check(&self, ok: bool, field: &str, rule: Rule) {
        if !ok {
            self.reject(field, rule);
        }
    }

    /// Takes over at least one that another check found.
    pub fn reject_all(&self, broken: &[Broken]) -> Reported {
        for (field, fault) in broken {
            self.add(field, fault.clone());
        }
        Reported(())
    }
}

/// Rows by key in layers, of which the first that has a key gives its row.
pub(crate) struct Rows(Vec<Arc<Dict>>);

impl Rows {
    /// Anything but an object has no rows.
    pub fn new(rows: Value) -> Self {
        Self(match rows {
            Value::Object(rows) => vec![Arc::new(rows)],
            _ => Vec::new(),
        })
    }

    pub fn over(&mut self, below: &Self) {
        self.0.extend(below.0.iter().cloned());
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find_map(|rows| rows.get(key))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        let keys = self.0.iter().flat_map(|rows| rows.keys());
        keys.map(String::as_str)
            .collect::<BTreeSet<_>>()
            .into_iter()
    }
}

/// A table by key, in layers as [`Rows`]. Each is read when something first asks for it, and only what is
/// asked for is parsed.
pub(crate) struct Table(Vec<Arc<Source>>);

struct Source {
    file: PathBuf,
    rows: OnceLock<std::result::Result<BTreeMap<String, Box<RawValue>>, LoadError>>,
}

impl Table {
    pub fn new(file: PathBuf) -> Self {
        let rows = OnceLock::new();
        Self(vec![Arc::new(Source { file, rows })])
    }

    pub fn over(&mut self, below: &Self) {
        self.0.extend(below.0.iter().cloned());
    }

    pub fn get(&self, log: &Log, key: &str) -> Result<Option<Value>> {
        for source in &self.0 {
            let Source { file, rows } = &**source;
            let rows = rows.get_or_init(|| {
                Log::load(|log| {
                    let table = serde_json::from_str(&log.text(file)?);
                    table.map_err(|source| log.syntax(file, source))
                })
            });
            let report = |error: &LoadError| log.report_all(error.failures().iter().cloned());
            if let Some(row) = rows.as_ref().map_err(report)?.get(key) {
                return log.parse(file, row.get().as_bytes()).map(Some);
            }
        }
        Ok(None)
    }
}

/// A whole file, read when something first asks for it. Everyone who asks is told why it cannot be read.
pub(crate) struct Whole {
    pub file: PathBuf,
    value: OnceLock<std::result::Result<Value, LoadError>>,
}

impl Whole {
    pub fn new(file: PathBuf) -> Self {
        let value = OnceLock::new();
        Self { file, value }
    }

    pub fn get(&self, log: &Log) -> Result<&Value> {
        let read = || Log::load(|log| log.json(&self.file));
        let report = |error: &LoadError| log.report_all(error.failures().iter().cloned());
        self.value.get_or_init(read).as_ref().map_err(report)
    }
}

pub(crate) type Dict = Map<String, Value>;

pub(crate) fn shape(file: &Path, path: String, expected: &'static str) -> Failure {
    Failure::Shape {
        file: file.into(),
        path,
        expected,
    }
}

/// Where a [`Field`] puts a failure.
pub(crate) trait Sink: Copy {
    type Error;
    fn take(self, failure: Failure) -> Self::Error;
}

impl Sink for &Log {
    type Error = Reported;
    fn take(self, failure: Failure) -> Reported {
        self.report(failure)
    }
}

/// The caller gets it.
impl Sink for () {
    type Error = Failure;
    fn take(self, failure: Failure) -> Failure {
        failure
    }
}

#[derive(Clone)]
pub(crate) struct Field<'a, P = String, S = &'a Log> {
    pub log: S,
    pub file: &'a Path,
    pub path: P,
    pub value: &'a Value,
}

pub(crate) struct Object<'a> {
    pub field: Field<'a>,
    fields: &'a Dict,
    serialized: bool,
    remaining: Vec<&'a str>,
}

/// Why nobody reads a field.
#[derive(Clone, Copy)]
pub(crate) enum Unused {
    /// Native does not read it here either.
    Native,
    /// It changes nothing in a battle: presentation, texts, rewards and the way to a stage.
    Battle,
    /// The exporter has read it, for the bake record.
    Baked,
}

/// The fields of one raw object, whichever kind of file has it: a prefab has the numbers of its enums and
/// the bits of its floats, a table the names and the decimals.
pub(crate) trait Fields {
    fn reject(&self, name: &'static str, rule: Rule) -> Reported;
    fn truth(&mut self, name: &'static str) -> Result<bool>;
    fn whole(&mut self, name: &'static str) -> Result<i32>;
    fn wide(&mut self, name: &'static str) -> Result<i64>;
    fn real(&mut self, name: &'static str) -> Result<f32>;
    /// `None` for null.
    fn nullable(&mut self, name: &'static str) -> Result<Option<String>>;
    /// `None` for an empty string or null.
    fn word(&mut self, name: &'static str) -> Result<Option<String>> {
        Ok(self.nullable(name)?.filter(|word| !word.is_empty()))
    }
    fn words(&mut self, name: &'static str) -> Result<Vec<String>>;
    fn numbers(&mut self, name: &'static str) -> Result<Vec<i32>>;
    /// The number of a member of an enum. One that `names` lacks breaks the `rule`.
    fn member(&mut self, name: &'static str, names: &[(&str, i32)], rule: Rule) -> Result<i32>;
    /// The number of an enum, whether or not one of its `names` has it.
    fn number(&mut self, name: &'static str, names: &[(&str, i32)]) -> Result<i32>;
    /// An empty name table denotes plain integers, not enum values.
    fn members(
        &mut self,
        name: &'static str,
        names: &[(&str, i32)],
        rule: Rule,
    ) -> Result<Vec<i32>>;
    /// The bits of an enum of flags, of which a table has the names in a row.
    fn mask(&mut self, name: &'static str, names: &[(&str, i32)]) -> Result<i32>;
    fn below(&mut self, name: &'static str, read: Reader<'_>) -> Result<()>;
    /// Reads every object of a list.
    fn each(&mut self, name: &'static str, read: Reader<'_>) -> Result<()>;
    fn ignore(&mut self, why: Unused, names: &[&'static str]);
}

pub(crate) type Reader<'r> = &'r mut dyn FnMut(&mut dyn Fields) -> Result<()>;

pub(crate) const MASK: Rule = Rule::Data("require members of the enum");

/// `bits`, if `names` has each of them.
pub(crate) fn known_bits(bits: i32, names: &[(&str, i32)]) -> Option<i32> {
    let known = names.iter().fold(0, |all, (_, one)| all | one);
    (bits & !known == 0).then_some(bits)
}

/// A table also has null for an empty list.
impl Object<'_> {
    pub(crate) fn serialized(&mut self) {
        self.serialized = true;
    }
}
impl Fields for Object<'_> {
    fn reject(&self, name: &'static str, rule: Rule) -> Reported {
        Object::reject(self, name, rule)
    }
    fn truth(&mut self, name: &'static str) -> Result<bool> {
        let f = self.get(name)?;
        if self.serialized {
            match f.value.as_i64() {
                Some(0) => return Ok(false),
                Some(1) => return Ok(true),
                _ => {}
            }
        }
        f.bool()
    }
    fn wide(&mut self, name: &'static str) -> Result<i64> {
        self.get(name)?.i64()
    }
    fn whole(&mut self, name: &'static str) -> Result<i32> {
        self.int(name)
    }
    fn real(&mut self, name: &'static str) -> Result<f32> {
        self.float(name)
    }
    fn nullable(&mut self, name: &'static str) -> Result<Option<String>> {
        Ok(self.get(name)?.nullable_string()?.map(str::to_owned))
    }
    fn words(&mut self, name: &'static str) -> Result<Vec<String>> {
        let list = self.get(name)?;
        if list.value.is_null() {
            return Ok(Vec::new());
        }
        every(list.items()?.map(|word| word.string().map(str::to_owned)))
    }
    fn numbers(&mut self, name: &'static str) -> Result<Vec<i32>> {
        let list = self.get(name)?;
        if list.value.is_null() {
            return Ok(Vec::new());
        }
        every(list.items()?.map(|number| number.int()))
    }
    fn member(&mut self, name: &'static str, names: &[(&str, i32)], rule: Rule) -> Result<i32> {
        self.get(name)?.member(names, rule)
    }
    fn number(&mut self, name: &'static str, names: &[(&str, i32)]) -> Result<i32> {
        let field = self.get(name)?;
        match field.value.is_string() {
            true => field.member(names, Rule::Data("require a member of the enum")),
            false => field.int(),
        }
    }
    fn members(
        &mut self,
        name: &'static str,
        names: &[(&str, i32)],
        rule: Rule,
    ) -> Result<Vec<i32>> {
        let list = self.get(name)?;
        if list.value.is_null() {
            return Ok(Vec::new());
        }
        if names.is_empty() {
            return every(list.items()?.map(|field| field.int()));
        }
        // The list is what breaks the rule.
        let member = |field: Field<'_>| {
            let path = list.path.clone();
            Field { path, ..field }.member(names, rule)
        };
        every(list.items()?.map(member))
    }
    fn mask(&mut self, name: &'static str, names: &[(&str, i32)]) -> Result<i32> {
        self.get(name)?.mask(names)
    }
    fn below(&mut self, name: &'static str, read: Reader<'_>) -> Result<()> {
        let mut below = self.get(name)?.object()?;
        below.serialized = self.serialized;
        let result = read(&mut below);
        below.close();
        result
    }
    fn each(&mut self, name: &'static str, read: Reader<'_>) -> Result<()> {
        let mut list = self.get(name)?;
        if list.value.is_null() {
            return Ok(());
        }
        // The JSON of an action names the class of a list that is no plain one (Json.NET `$content`).
        if list.value["$type"] == "Torappu.Blackboard" {
            let mut own = list.object()?;
            own.ignore(Unused::Native, &["$type"]);
            list = own.get("$content")?;
            own.close();
        }
        let each = every(list.indexed()?.map(|item| {
            let mut item = item.object()?;
            item.serialized = self.serialized;
            let result = read(&mut item);
            item.close();
            result
        }));
        each.map(|_| ())
    }
    fn ignore(&mut self, why: Unused, names: &[&'static str]) {
        Object::ignore(self, why, names);
    }
}

impl<'a, P: fmt::Display, S: Sink> Field<'a, P, S> {
    pub fn shape(&self, expected: &'static str) -> S::Error {
        let failure = shape(self.file, self.path.to_string(), expected);
        self.log.take(failure)
    }

    fn form<T>(
        &self,
        value: Option<T>,
        expected: &'static str,
    ) -> std::result::Result<T, S::Error> {
        value.ok_or_else(|| self.shape(expected))
    }

    pub fn array(&self) -> std::result::Result<&'a [Value], S::Error> {
        self.form(self.value.as_array().map(Vec::as_slice), "array")
    }

    pub fn string(&self) -> std::result::Result<&'a str, S::Error> {
        self.form(self.value.as_str(), "string")
    }

    pub fn nullable_string(&self) -> std::result::Result<Option<&'a str>, S::Error> {
        if self.value.is_null() {
            return Ok(None);
        }
        self.string().map(Some)
    }

    pub fn int(&self) -> std::result::Result<i32, S::Error> {
        let int = self.value.as_i64().and_then(|v| i32::try_from(v).ok());
        self.form(int, "32-bit integer")
    }

    pub fn i64(&self) -> std::result::Result<i64, S::Error> {
        self.form(self.value.as_i64(), "64-bit integer")
    }

    pub fn bits(&self) -> std::result::Result<u32, S::Error> {
        let digit = |c| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        let text = self.value.as_str();
        let text = text.filter(|s| s.len() == 8 && s.bytes().all(digit));
        let bits = text.and_then(|s| u32::from_str_radix(s, 16).ok());
        self.form(bits, "binary32 as eight lowercase hex digits")
    }

    pub fn float(&self) -> std::result::Result<f32, S::Error> {
        let number = self.form(self.value.as_f64(), "number")? as f32;
        self.form(
            Some(number).filter(|n| n.is_finite()),
            "finite binary32 number",
        )
    }

    pub fn bool(&self) -> std::result::Result<bool, S::Error> {
        self.form(self.value.as_bool(), "boolean")
    }

    pub fn dict(&self) -> std::result::Result<&'a Dict, S::Error> {
        self.form(self.value.as_object(), "object")
    }
}

impl<'a> Field<'a> {
    pub fn root(log: &'a Log, file: &'a Path, value: &'a Value) -> Self {
        Self {
            log,
            file,
            path: String::new(),
            value,
        }
    }

    pub fn reject(&self, rule: Rule) -> Reported {
        self.log.refuse(self.file, &*self.path, rule)
    }

    /// Reports a broken rule that nothing after it depends on.
    pub fn check(&self, ok: bool, rule: Rule) {
        if !ok {
            self.reject(rule);
        }
    }

    /// The number of a member of an enum, by its name or by itself.
    fn mask(&self, names: &[(&str, i32)]) -> Result<i32> {
        let Some(text) = self.value.as_str() else {
            return known_bits(self.int()?, names).ok_or_else(|| self.reject(MASK));
        };
        text.split(',').map(str::trim).try_fold(0, |bits, part| {
            let (_, bit) = names
                .iter()
                .find(|(known, _)| *known == part)
                .ok_or_else(|| self.reject(MASK))?;
            Ok(bits | bit)
        })
    }

    pub fn masks(&self, names: &[(&str, i32)]) -> Result<i32> {
        if self.value.is_null() {
            return Ok(0);
        }
        self.indexed()?
            .try_fold(0, |bits, field| Ok(bits | field.mask(names)?))
    }

    fn member(&self, names: &[(&str, i32)], rule: Rule) -> Result<i32> {
        let known = if let Some(name) = self.value.as_str() {
            let same = |(known, _): &&(&str, i32)| known.eq_ignore_ascii_case(name);
            names.iter().find(same)
        } else {
            let number = self.int()?;
            names.iter().find(|(_, known)| *known == number)
        };
        known.map(|&(_, n)| n).ok_or_else(|| self.reject(rule))
    }

    /// Reports the rule if what `read` makes of the value is not `ok`.
    pub fn verify<T>(
        &self,
        read: impl FnOnce(&Self) -> Result<T>,
        ok: impl FnOnce(T) -> bool,
        rule: Rule,
    ) {
        if let Ok(value) = read(self) {
            self.check(ok(value), rule);
        }
    }

    /// For what the reader cannot go on without.
    pub fn require(&self, ok: bool, rule: Rule) -> Result<()> {
        if ok { Ok(()) } else { Err(self.reject(rule)) }
    }

    pub fn object(self) -> Result<Object<'a>> {
        let fields = self.dict()?;
        Ok(Object {
            field: self,
            fields,
            serialized: false,
            remaining: fields.keys().map(String::as_str).collect(),
        })
    }

    /// Each member of an object, by name.
    pub fn members(&self) -> Result<impl Iterator<Item = (&'a str, Field<'a>)> + use<'a>> {
        let members = self.dict()?.iter();
        let path = self.path.clone();
        let (log, file) = (self.log, self.file);
        Ok(members.map(move |(name, value)| {
            let path = format!("{path}.{name}");
            let field = Field {
                log,
                file,
                path,
                value,
            };
            (name.as_str(), field)
        }))
    }

    /// Refuses a class that no table of parts has.
    pub fn unregistered(&self, class: &str) -> Reported {
        self.log.report(Failure::Unregistered {
            file: self.file.into(),
            path: self.path.clone(),
            class: class.into(),
        })
    }

    /// Refuses the actions for an event that nothing brings before `owner` does.
    pub fn unwired(&self, event: &str, owner: &'static str) -> Reported {
        self.log.report(Failure::Unwired {
            file: self.file.into(),
            path: self.path.clone(),
            event: event.into(),
            owner,
        })
    }

    pub fn items(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let array = self.array()?;
        let path = format!("{}[]", self.path);
        let (log, file) = (self.log, self.file);
        Ok(array.iter().map(move |value| Field {
            log,
            file,
            path: path.clone(),
            value,
        }))
    }

    pub fn indexed(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let array = self.array()?;
        let path = self.path.clone();
        let (log, file) = (self.log, self.file);
        Ok(array.iter().enumerate().map(move |(i, value)| Field {
            log,
            file,
            path: format!("{path}[{i}]"),
            value,
        }))
    }

    pub fn nonempty(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let items = self.items()?;
        self.require(items.len() > 0, Rule::Data("require a non-empty array"))?;
        Ok(items)
    }
}

impl<'a> Object<'a> {
    pub fn path(&self, key: &str) -> String {
        if self.field.path.is_empty() {
            key.into()
        } else {
            format!("{}.{key}", self.field.path)
        }
    }

    /// Refuses the member `name`.
    pub fn reject(&self, name: &str, rule: Rule) -> Reported {
        self.field
            .log
            .refuse(self.field.file, self.path(name), rule)
    }

    /// Reports what a check found in the record that the member `name` names.
    pub fn broken(&self, name: &str, broken: &[Broken]) -> Reported {
        let Field { log, file, .. } = self.field;
        log.broken(file, &self.path(name), broken)
    }

    /// Reports what `check` finds below this object.
    pub fn judge<T>(&self, check: impl FnOnce(&Faults<'_>) -> Result<T>) -> Result<T> {
        let Field { log, file, .. } = self.field;
        Faults::read(check).map_err(|broken| log.broken(file, &self.path(""), &broken))
    }

    pub fn optional(&mut self, name: &str) -> Option<Field<'a>> {
        let index = self.remaining.iter().position(|k| *k == name)?;
        self.remaining.swap_remove(index);
        Some(Field {
            log: self.field.log,
            file: self.field.file,
            path: self.path(name),
            value: &self.fields[name],
        })
    }

    pub fn get(&mut self, name: &str) -> Result<Field<'a>> {
        self.optional(name).ok_or_else(|| {
            let (file, path) = (self.field.file, self.path(name));
            self.field.log.shape(file, path, "required member")
        })
    }

    /// [`Field::verify`] of a field that nothing else reads.
    pub fn verify<T>(
        &mut self,
        name: &str,
        read: impl FnOnce(&Field<'a>) -> Result<T>,
        ok: impl FnOnce(T) -> bool,
        rule: Rule,
    ) {
        if let Ok(field) = self.get(name) {
            field.verify(read, ok, rule);
        }
    }

    pub fn int(&mut self, name: &str) -> Result<i32> {
        self.get(name)?.int()
    }

    pub fn float(&mut self, name: &str) -> Result<f32> {
        self.get(name)?.float()
    }

    pub fn bool(&mut self, name: &str) -> Result<bool> {
        self.get(name)?.bool()
    }

    pub fn string(&mut self, name: &str) -> Result<&'a str> {
        self.get(name)?.string()
    }

    /// `None` only for an absent member that is not `required`.
    pub fn member(&mut self, name: &str, required: bool) -> Result<Option<Field<'a>>> {
        if required {
            self.get(name).map(Some)
        } else {
            Ok(self.optional(name))
        }
    }

    pub fn ignore(&mut self, _: Unused, names: &[&str]) {
        self.leave(names);
    }

    /// Leaves these members to another reader of the same record.
    pub fn leave(&mut self, names: &[&str]) {
        self.remaining.retain(|name| !names.contains(name));
    }

    pub fn close_enemy(mut self) {
        self.remaining.retain(|k| {
            let v = &self.fields[*k];
            !v.is_null() && v.get("m_defined") != Some(&Value::Bool(false))
        });
        self.close();
    }

    /// Reports every member that nobody has read.
    pub fn close(mut self) {
        self.remaining.sort_unstable();
        for name in &self.remaining {
            self.field.log.report(Failure::Unread {
                file: self.field.file.into(),
                path: self.path(name),
            });
        }
    }
}
