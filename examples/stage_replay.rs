use arknights_sim::engine::BattleController;
use arknights_sim::stage::{GameData, PrefabData, Stage};
use arknights_sim::trace::{Trace, compare};
use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

fn replay(path: &Path, data: &GameData, prefabs: &PrefabData) -> Result<bool, Box<dyn Error>> {
    let reference = Trace::parse(&fs::read_to_string(path)?)?;
    let header = &reference.header;
    let id = &header.stage_id;
    let stage = Stage::load(data, id, prefabs)?;
    let mut battle = BattleController::with_global_counter(header.seed, header.counter);
    battle.record_trace();
    battle.start_game(stage.into());
    let result = loop {
        battle.on_tick(|_, _| {});
        if let Some(result) = battle.game().unwrap().result() {
            break result;
        }
    };
    let comparison = match compare(&reference, battle.trace().unwrap()) {
        Ok(comparison) => comparison,
        Err(mismatch) => {
            println!("{id} {result:?} compared=0 unverified=n/a {mismatch:?}");
            return Ok(false);
        }
    };
    print!(
        "{id} {result:?} compared={} unverified={:?}",
        comparison.compared, comparison.unverified
    );
    if let Some(difference) = comparison.difference {
        println!(" {difference:?}");
        return Ok(false);
    }
    println!();
    Ok(true)
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, dir, _, ..] = args.as_slice() else {
        return Err(
            "usage: stage_replay <data root> <prefab data dir> <reference.trace>...".into(),
        );
    };
    let data = GameData::open(Path::new(root))?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    let mut status = ExitCode::SUCCESS;
    for path in &args[2..] {
        let path = Path::new(path);
        match replay(path, &data, &prefabs) {
            Ok(true) => continue,
            Ok(false) => {}
            Err(error) => eprintln!("{}: {error}", path.display()),
        }
        status = ExitCode::FAILURE;
    }
    Ok(status)
}
