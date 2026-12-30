use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub type Error = Box<dyn std::error::Error>;

/// `<id>.nodes.gz`, which stands beside `<id>.trace.gz`.
pub fn nodes_of(trace: &Path) -> PathBuf {
    trace.with_extension("").with_extension("nodes.gz")
}

// Follow a root symlink, but never recurse through links in a batch.
pub fn files(root: &Path) -> (BTreeSet<PathBuf>, usize) {
    let mut files = BTreeSet::new();
    let mut errors = 0;
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        let mut report = |e| {
            eprintln!("{}: {e}", dir.display());
            errors += 1;
        };
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) => {
                report(e);
                continue;
            }
        };
        for entry in entries {
            let item = entry.and_then(|e| Ok((e.path(), e.file_type()?)));
            match item {
                Ok((path, kind)) if kind.is_dir() => pending.push(path),
                Ok((path, kind))
                    if kind.is_file()
                        && path.as_os_str().as_encoded_bytes().ends_with(b".trace.gz") =>
                {
                    files.insert(path.strip_prefix(root).unwrap().to_owned());
                }
                Ok((path, kind))
                    if kind.is_file()
                        && path.as_os_str().as_encoded_bytes().ends_with(b".nodes.gz") => {}
                Ok((path, _)) => report(std::io::Error::other(format!(
                    "{}: unexpected or partial file",
                    path.display()
                ))),
                Err(e) => report(e),
            }
        }
    }
    (files, errors)
}

pub fn batch(
    label: &str,
    paths: Vec<PathBuf>,
    errors: usize,
    run: impl Fn(&Path) -> Result<String, Error> + Sync,
) -> ExitCode {
    let results = arknights_sim::each(&paths, |path| {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(path)));
        let message = match result {
            Ok(Ok(message)) => {
                println!("{}: {message}", path.display());
                return true;
            }
            Ok(Err(e)) => e.to_string(),
            Err(panic) => format!(
                "panic: {}",
                panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic")
            ),
        };
        eprintln!("{}: {message}", path.display());
        false
    });
    let passed = results.into_iter().filter(|ok| *ok).count();
    println!(
        "{label}: {passed}/{}; discovery errors: {errors}",
        paths.len()
    );
    if errors == 0 && passed == paths.len() && passed > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
