mod trace_files;

use arknights_sim::stage::{GameData, PrefabData};
use arknights_sim::trace::{Header, Trace, simulate};
use flate2::{Compression, write::GzEncoder};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use trace_files::{Error, batch, files, nodes_of};

fn suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn save(trace: &impl std::fmt::Display, path: &Path, complete: bool) -> Result<(), Error> {
    if path.try_exists()? {
        return Err("output already exists".into());
    }
    fs::create_dir_all(path.parent().ok_or("expected an output file")?)?;
    // Publish only a finished gzip; hard_link, unlike rename, cannot replace an existing file.
    let temp = suffix(path, ".tmp");
    let file = File::create_new(&temp)?;
    let result = (|| -> Result<(), Error> {
        let mut writer = BufWriter::new(GzEncoder::new(file, Compression::fast()));
        write!(writer, "{trace}")?;
        writer.into_inner()?.finish()?;
        if complete {
            Trace::open(&temp)?;
        }
        fs::hard_link(&temp, path)?;
        Ok(())
    })();
    fs::remove_file(temp)?;
    result
}

fn main() -> Result<ExitCode, Error> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: stage_sim <data> <prefab_data> <file|directory> [--output <file|directory>] [--max-frames <u32>]";
    let data = args.next().ok_or(usage)?;
    let prefabs = args.next().ok_or(usage)?;
    let input = PathBuf::from(args.next().ok_or(usage)?);
    let mut output = None;
    let mut limit = 100_000;
    while let Some(flag) = args.next() {
        let value = args.next().ok_or(usage)?;
        match flag.to_str() {
            Some("--output") if output.is_none() => output = Some(PathBuf::from(value)),
            Some("--max-frames") => limit = value.to_str().ok_or(usage)?.parse()?,
            _ => return Err(usage.into()),
        }
    }
    let directory = input.metadata()?.is_dir();
    let (paths, errors) = if directory {
        if let Some(out) = &output {
            fs::create_dir_all(out)?;
            let (src, dst) = (input.canonicalize()?, out.canonicalize()?);
            if dst.starts_with(&src) || src.starts_with(&dst) {
                return Err("input and output directories must be disjoint".into());
            }
        }
        let (paths, errors) = files(&input);
        (paths.into_iter().collect(), errors)
    } else {
        (vec![input.clone()], 0)
    };
    let data = GameData::open(Path::new(&data))?;
    let prefabs = PrefabData::open(Path::new(&prefabs))?;
    Ok(batch("settled", paths, errors, |path| {
        let source = if directory {
            input.join(path)
        } else {
            path.to_owned()
        };
        let header = Header::open(&source)?;
        if header.resource != prefabs.resource() {
            eprintln!(
                "{}: trace resource {}, prefab resource {}",
                path.display(),
                header.resource,
                prefabs.resource()
            );
        }
        let run = simulate(&header, &data, &prefabs, limit, output.is_some())
            .map_err(|e| format!("stage load failed: {e}"))?;
        let frame = run.frame;
        let (complete, mut status) = match run.result {
            Ok(Some(result)) => (true, format!("{result:?} F{frame}")),
            Ok(None) => (false, format!("frame limit reached at F{frame}")),
            Err(e) => (false, format!("refused at F{frame}: {e}")),
        };
        if let (Some(out), Some(trace)) = (&output, run.trace) {
            let mut dest = if directory {
                out.join(path)
            } else {
                out.clone()
            };
            if !complete {
                dest = suffix(&dest, ".partial");
            }
            save(&trace, &dest, complete)
                .map_err(|e| format!("{status}; write {}: {e}", dest.display()))?;
            if let (true, Some(nodes)) = (complete, run.nodes) {
                let dest = nodes_of(&dest);
                save(&nodes, &dest, false)
                    .map_err(|e| format!("{status}; write {}: {e}", dest.display()))?;
            }
            status.push_str(&format!(" -> {}", dest.display()));
        }
        if complete {
            Ok(status)
        } else {
            Err(status.into())
        }
    }))
}

#[test]
fn batch_recordings_are_complete_and_never_replaced() {
    let input = Path::new("tests/references/40-p51-a.4.main_00-01.trace.gz");
    let root = std::env::temp_dir().join(format!("stage-sim-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let relative = PathBuf::from("batch-0001/a.trace.gz");
    let path = root.join(&relative);
    let mut trace = Trace::open(input).unwrap();
    save(&trace, &path, true).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(Trace::open(&path).unwrap(), trace);
    trace.records.truncate(5);
    assert!(save(&trace, &path, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let other = root.join("b.trace.gz");
    assert!(save(&trace, &other, true).is_err());
    assert!(!other.exists());
    save(&trace, &suffix(&other, ".partial"), false).unwrap();
    fs::write(nodes_of(&path), "").unwrap();
    let (found, errors) = files(&root);
    assert_eq!(found, [relative].into());
    assert_eq!(errors, 1);
    fs::remove_dir_all(root).unwrap();
}
