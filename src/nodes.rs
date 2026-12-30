//! The nodes of a battle that ActionUtil.RunActions ran, in the order in which they returned. ArkHook writes
//! the same file beside each trace.

use crate::engine::{Blackboard, BlackboardValue};
use std::fmt::{self, Write};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

/// Each row is `frame depth index source class result` and then what the node took from its blackboard
/// (`-key=value`) and put there (`+key=value`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nodes {
    pub resource: String,
    pub rows: Vec<String>,
}

impl fmt::Display for Nodes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "nodes 1 {}", self.resource)?;
        self.rows.iter().try_for_each(|row| writeln!(f, "{row}"))
    }
}

/// A row without its class: the simulator has names of its own.
fn compared(row: &str) -> Option<(&str, &str)> {
    let (at, _) = row.match_indices(' ').nth(3)?;
    let (_, rest) = row[at + 1..].split_once(' ')?;
    Some((&row[..at], rest))
}

impl Nodes {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut text = String::new();
        flate2::read::MultiGzDecoder::new(File::open(path)?).read_to_string(&mut text)?;
        Self::parse(&text)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not whole nodes 1"))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.strip_suffix('\n')?.split('\n');
        let resource = lines.next()?.strip_prefix("nodes 1 ")?.to_owned();
        let rows: Vec<_> = lines.map(str::to_owned).collect();
        let whole = rows.iter().all(|row| compared(row).is_some());
        whole.then_some(Self { resource, rows })
    }

    /// The first row that differs in anything but the class.
    pub fn difference(&self, actual: &Self) -> Option<String> {
        let length = self.rows.len().max(actual.rows.len());
        let row = |nodes: &Self, at: usize| nodes.rows.get(at).cloned();
        let at = (0..length).find(|&at| {
            let (a, b) = (row(self, at), row(actual, at));
            a.as_deref().map(compared) != b.as_deref().map(compared)
        })?;
        let show = |nodes| row(nodes, at).unwrap_or_else(|| "absent".into());
        let before = at.checked_sub(1).and_then(|at| row(self, at));
        Some(format!(
            "node {}: {} -> {} (after {})",
            at + 1,
            show(self),
            show(actual),
            before.as_deref().unwrap_or("none")
        ))
    }
}

/// The name that Debug starts with; the rest, which can be a whole tree of nodes, is not written.
struct Name(String);
impl Write for Name {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for c in text.chars() {
            if !c.is_alphanumeric() && c != '_' {
                return Err(fmt::Error);
            }
            self.0.push(c);
        }
        Ok(())
    }
}

/// As ArkHook writes it: no space or line break, and ASCII only.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for unit in text.encode_utf16() {
        match u8::try_from(unit) {
            Ok(c) if c.is_ascii_graphic() && c != b'"' && c != b'\\' => out.push(c.into()),
            _ => write!(out, "\\u{unit:04x}").unwrap(),
        }
    }
    out
}

fn entries(board: &Blackboard) -> Vec<String> {
    let show = |(key, value): &(String, BlackboardValue)| match value {
        BlackboardValue::Number(n) => format!("{}={:08x}", escape(key), n.to_bits()),
        BlackboardValue::String(s) => format!("{}=\"{}\"", escape(key), escape(s)),
    };
    board.entries().iter().map(show).collect()
}

/// What a battle writes its rows with.
#[derive(Clone, Default)]
pub(crate) struct NodeLog {
    pub rows: Vec<String>,
    pub depth: u32,
}

impl NodeLog {
    /// The node at `place` (`frame depth index source`) returned.
    pub fn push(
        &mut self,
        place: &str,
        node: &dyn fmt::Debug,
        result: bool,
        boards: [Option<&Blackboard>; 2],
    ) {
        let mut name = Name(String::new());
        let _ = write!(name, "{node:?}");
        let mut row = format!("{place} {} {}", name.0, u8::from(result));
        if let [Some(before), Some(after)] = boards.map(|b| b.filter(|_| boards[0] != boards[1])) {
            let (old, now) = (entries(before), entries(after));
            for entry in old.iter().filter(|entry| !now.contains(entry)) {
                row.extend([" -", entry]);
            }
            for entry in now.iter().filter(|entry| !old.contains(entry)) {
                row.extend([" +", entry]);
            }
        }
        self.rows.push(row);
    }
}

#[test]
fn rows_show_changes_and_differ_in_all_but_the_class() {
    let board = |entries: &[(&str, BlackboardValue)]| {
        let mut board = Blackboard::default();
        for (key, value) in entries {
            board.put(key, value.clone());
        }
        board
    };
    use BlackboardValue::{Number, String as Text};
    let before = board(&[
        ("atk", Number(1.5)),
        ("cur", Number(-1.)),
        ("id", Text("a".into())),
    ]);
    let after = board(&[
        ("atk", Number(1.5)),
        ("cur", Number(1.)),
        ("id", Text("b \"干".into())),
    ]);
    let mut log = NodeLog::default();
    log.push("1 0 0 1", &Some(3), true, [Some(&before), Some(&before)]);
    log.push("1 1 0 2", &"", false, [Some(&before), Some(&after)]);
    // The row that the test of ArkHook expects.
    let change = r#"0 -cur=bf800000 -id="a" +cur=3f800000 +id="b\u0020\u0022\u5e72""#;
    assert_eq!(
        log.rows,
        ["1 0 0 1 Some 1".to_owned(), format!("1 1 0 2  {change}")]
    );

    let nodes = |rows: &[&str]| Nodes {
        resource: "res-1".into(),
        rows: rows.iter().map(|&row| row.into()).collect(),
    };
    let native = nodes(&["1 0 0 1 Dice 1", "2 0 0 1 Add 1 +a=00000000"]);
    assert_eq!(Nodes::parse(&native.to_string()), Some(native.clone()));
    assert_eq!(Nodes::parse("nodes 1 res-1\n1 0 0 1 Dice 1"), None);
    assert_eq!(Nodes::parse("nodes 1 res-1\n1 0 0 1\n"), None);
    let same = nodes(&["1 0 0 1 Op 1", "2 0 0 1 Op 1 +a=00000000"]);
    assert_eq!(native.difference(&same), None);
    for (rows, shown) in [
        (
            &["1 0 0 1 Op 0"][..],
            "node 1: 1 0 0 1 Dice 1 -> 1 0 0 1 Op 0 (after none)",
        ),
        (
            &["1 0 0 1 Op 1"],
            "node 2: 2 0 0 1 Add 1 +a=00000000 -> absent (after 1 0 0 1 Dice 1)",
        ),
        (&["1 0 0 1 Op 1", "2 0 0 1 Op 1"], "-> 2 0 0 1 Op 1 (after"),
    ] {
        let found = native.difference(&nodes(rows)).unwrap();
        assert!(found.contains(shown), "{found}");
    }
}
