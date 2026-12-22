use arknights_sim::stage::{ADMISSION_RULES, GameData, LoadError, PrefabData, Stage};
use std::error::Error;
use std::path::Path;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, dir] = args.as_slice() else {
        return Err("usage: support_census <data root> <prefab data dir>".into());
    };
    let data = GameData::open(Path::new(root))?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    let mut first = [0usize; ADMISSION_RULES.len()];
    let mut admitted = Vec::new();
    let mut broken = Vec::new();
    for key in prefabs.enemy_keys() {
        match prefabs.admit_enemy(key) {
            Ok(()) => admitted.push(key),
            Err(LoadError::Admission { rule, .. }) => first[rule - 1] += 1,
            Err(LoadError::Reference(_)) => broken.push(key),
            Err(error) => return Err(error.into()),
        }
    }
    let mut rows = 0;
    let mut rejected = Vec::new();
    let mut loadable = Vec::new();
    let mut shape = 0;
    for id in data.stage_ids() {
        rows += 1;
        match Stage::load(&data, id, &prefabs) {
            Ok(_) => loadable.push(id),
            Err(LoadError::Admission { .. } | LoadError::Reference(_)) => rejected.push(id),
            Err(LoadError::Unsupported { file, .. }) if file.starts_with(dir) => rejected.push(id),
            Err(LoadError::Shape { .. }) => shape += 1,
            Err(LoadError::Unsupported { .. }) => {} // Outside the structural support matrix.
            Err(error) => return Err(error.into()),
        }
    }
    println!("stage rows {rows}");
    println!("shape rejections {shape}");
    println!("structural rows {}", loadable.len() + rejected.len());
    println!("rejected by prefab {}", rejected.join(" "));
    println!("loadable rows {}", loadable.len());
    println!("admitted prefabs {}", admitted.len());
    println!("enemy prefabs {}", prefabs.enemy_keys().count());
    if !broken.is_empty() {
        println!("broken references {}", broken.join(" "));
    }
    println!("rule first text");
    for (i, (count, text)) in first.iter().zip(ADMISSION_RULES).enumerate() {
        println!("{} {count} {text}", i + 1);
    }
    for id in loadable {
        println!("stage {id}");
    }
    for key in admitted {
        println!("admitted {key}");
    }
    Ok(())
}
