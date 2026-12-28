use arknights_sim::stage::{GameData, PrefabData};
use arknights_sim::trace::replay_all;
use std::error::Error;
use std::path::Path;
use std::process::ExitCode;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (root, dir, path, expected) =
        match args.as_slice() {
            [root, dir, path, count] => (
                root,
                dir,
                path,
                count.to_str().ok_or("invalid count")?.parse()?,
            ),
            [root, dir, path] if Path::new(path).is_file() => (root, dir, path, 1),
            _ => return Err(
                "usage: stage_replay <data> <prefab_data> <directory> <count> | <file.trace.gz>"
                    .into(),
            ),
        };
    let data = GameData::open(Path::new(root))?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    let results = replay_all(Path::new(path), expected, &data, &prefabs)?;
    let mut passed = 0;
    for (path, error) in results {
        match error {
            Some(error) => eprintln!("{}: {error}", path.display()),
            None => passed += 1,
        }
    }
    println!("{passed} of {expected} without difference");
    Ok(if passed == expected {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
