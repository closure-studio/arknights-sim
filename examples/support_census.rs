use arknights_sim::stage::{GameData, LoadError, PrefabTable, Stage};
use std::error::Error;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn sha256(keys: &[&str]) -> Result<String, Box<dyn Error>> {
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let write = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(keys.join("\n").as_bytes());
    let output = child.wait_with_output()?;
    write?;
    if !output.status.success() {
        return Err(format!("sha256sum failed: {}", output.status).into());
    }
    let text = String::from_utf8(output.stdout)?;
    Ok(text
        .strip_suffix("  -\n")
        .ok_or("unexpected sha256sum output")?
        .to_owned())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, table] = args.as_slice() else {
        return Err("usage: support_census <data root> <prefab table>".into());
    };
    let data = GameData::open(Path::new(root))?;
    let text = std::fs::read_to_string(table).map_err(|source| LoadError::Read {
        path: table.into(),
        source,
    })?;
    let prefabs = PrefabTable::parse(&text)?;
    let mut first = [0usize; 19];
    let mut admitted = Vec::new();
    for key in prefabs.enemy_keys() {
        match prefabs.admit_enemy(key) {
            Ok(()) => admitted.push(key),
            Err(LoadError::Unsupported { rule, .. }) => {
                let (number, _) = rule
                    .split_once(':')
                    .ok_or("expected numbered admission rule")?;
                first[number.parse::<usize>()? - 1] += 1;
            }
            Err(error) => return Err(error.into()),
        }
    }
    let mut rows = 0;
    let mut rejected = Vec::new();
    let mut stages = Vec::new();
    let mut shape = 0;
    for id in data.stage_ids() {
        rows += 1;
        match Stage::load(&data, id, &prefabs) {
            Ok(stage) => stages.push(stage),
            Err(LoadError::Unsupported { file, .. }) if file == Path::new("<prefab table>") => {
                rejected.push(id)
            }
            Err(LoadError::Shape { .. }) => shape += 1,
            Err(LoadError::Unsupported { .. }) => {} // Outside the structural support matrix.
            Err(error) => return Err(error.into()),
        }
    }
    // The census lists weekly melee before weekly armor, unlike lexical order.
    stages.sort_by_key(|s| s.stage_id().starts_with("wk_armor_"));
    let ids: Vec<_> = stages.iter().map(Stage::stage_id).collect();
    println!("stage rows {rows}");
    println!("shape rejections {shape}");
    println!("structural rows {}", stages.len() + rejected.len());
    println!("rejected by prefab {}", rejected.join(" "));
    println!("loadable rows {}", stages.len());
    println!("admitted prefabs {}", admitted.len());
    println!("loadable sha256 {}", sha256(&ids)?);
    println!("admitted sha256 {}", sha256(&admitted)?);
    println!("rule first");
    for (i, count) in first.iter().enumerate() {
        println!("{} {count}", i + 1);
    }
    for stage in stages {
        println!("stage {}", stage.stage_id());
        for (name, digest) in stage.inputs() {
            println!("input {name} {digest:016x}");
        }
    }
    Ok(())
}
