use arknights_sim::stage::{GameData, PrefabData};
use arknights_sim::trace::{Trace, replay};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn check(path: &Path, data: &GameData, prefabs: &PrefabData) -> Result<(), Box<dyn Error>> {
    let reference = Trace::parse(&fs::read_to_string(path)?)?;
    Ok(replay(&reference, data, prefabs)?)
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (root, dir, cases) = match args.as_slice() {
        [root, dir, cases @ ..] if !cases.is_empty() => (root, dir, cases),
        _ => {
            return Err(
                "usage: stage_replay <data root> <prefab data dir> <reference.trace>...".into(),
            );
        }
    };
    let data = GameData::open(Path::new(root))?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    let mut status = ExitCode::SUCCESS;
    for case in cases {
        let path = Path::new(case);
        match check(path, &data, &prefabs) {
            Ok(()) => println!("{}: no difference", path.display()),
            Err(error) => {
                println!("{}: {error}", path.display());
                status = ExitCode::FAILURE;
            }
        }
    }
    Ok(status)
}
