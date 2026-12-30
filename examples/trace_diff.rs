mod trace_files;

use arknights_sim::nodes::Nodes;
use arknights_sim::trace::{Event, Trace, differences};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use trace_files::{Error, batch, files, nodes_of};

fn settlement(trace: &Trace) -> String {
    // Trace::open requires exactly one settlement log in the final frame.
    trace
        .records
        .iter()
        .rev()
        .find_map(|r| match &r.event {
            Event::Log {
                log_type: 1, extra, ..
            } => {
                let result = match extra.as_str() {
                    "1" => "Win",
                    "2" => "Lose",
                    other => other,
                };
                Some(format!("{result} F{}", r.frame))
            }
            _ => None,
        })
        .unwrap()
}

fn diff(reference: &Path, actual: &Path) -> Result<String, Error> {
    let read = |path: &Path| -> Result<Trace, Error> {
        if path.extension().is_some_and(|ext| ext == "partial") {
            return Err(format!("{}: partial recording", path.display()).into());
        }
        Trace::open(path).map_err(|e| format!("{}: {e}", path.display()).into())
    };
    let expected = read(reference)?;
    let got = read(actual)?;
    let (a, b) = (&expected.header, &got.header);
    let mut report = String::new();
    macro_rules! field {
        ($($key:ident).+) => {
            if a.$($key).+ != b.$($key).+ {
                writeln!(report, "input {}: {:?} -> {:?}", stringify!($($key).+), a.$($key).+, b.$($key).+)?;
            }
        };
    }
    field!(resource);
    field!(stage_id);
    field!(seed);
    field!(input.squad);
    field!(input.operations);
    for (index, change) in differences(&expected.records, &got.records)
        .iter()
        .enumerate()
    {
        if index != 0 {
            report.push_str("  first for unit: ");
        }
        writeln!(report, "{change}")?;
    }
    // A recording from before ArkHook wrote the nodes has none.
    let nodes = nodes_of(reference);
    let mut ran = String::new();
    if nodes.try_exists()? {
        let open = |path: &Path| Nodes::open(path).map_err(|e| format!("{}: {e}", path.display()));
        let expected = open(&nodes)?;
        match expected.difference(&open(&nodes_of(actual))?) {
            Some(change) => writeln!(report, "{change}")?,
            None => ran = format!(", {} nodes", expected.rows.len()),
        }
    }
    if report.is_empty() {
        Ok(format!("match {}{ran}", settlement(&got)))
    } else {
        Err(format!(
            "{report}  settlement: {} -> {}",
            settlement(&expected),
            settlement(&got)
        )
        .into())
    }
}

fn main() -> Result<ExitCode, Error> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let [reference, actual] = args.as_slice() else {
        return Err("usage: trace_diff <reference> <actual> (two files or two directories)".into());
    };
    if !reference.is_dir() && !actual.is_dir() {
        return Ok(batch("matched", vec![reference.clone()], 0, |path| {
            diff(path, actual)
        }));
    }
    let (expected, left_errors) = files(reference);
    let (got, right_errors) = files(actual);
    let paths = expected.union(&got).cloned().collect();
    Ok(batch(
        "matched",
        paths,
        left_errors + right_errors,
        |path| {
            if !expected.contains(path) {
                return Err("extra actual file".into());
            }
            if !got.contains(path) {
                return Err("missing actual file".into());
            }
            diff(&reference.join(path), &actual.join(path))
        },
    ))
}

#[test]
fn independent_diff_reports_input_first_change_and_settlement() {
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;
    let path = Path::new("tests/references/40-p51-a.4.main_00-01.trace.gz");
    let output = std::env::temp_dir().join(format!("trace-diff-{}.trace.gz", std::process::id()));
    let mut trace = Trace::open(path).unwrap();
    trace.header.seed ^= 1;
    for r in &mut trace.records {
        match &mut r.event {
            Event::Foot { offset, .. } => offset.1 ^= 1,
            Event::Log {
                log_type: 1, extra, ..
            } => *extra = "2".into(),
            _ => {}
        }
    }
    let mut gz = GzEncoder::new(
        std::fs::File::create_new(&output).unwrap(),
        Compression::fast(),
    );
    write!(gz, "{trace}").unwrap();
    gz.finish().unwrap();
    assert!(diff(&output, &output).is_ok());
    let message = diff(path, &output).unwrap_err().to_string();
    for part in [
        "input seed",
        "offset.y",
        "first for unit",
        "Win F2377 -> Lose F2377",
    ] {
        assert!(message.contains(part), "{message}");
    }
    std::fs::remove_file(output).unwrap();
}
