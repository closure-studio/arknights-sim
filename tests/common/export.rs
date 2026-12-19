use crate::common::{PREFABS, Root, fnv1a64};
use serde_json::{Value, json};
use std::fs;

// ac6ae7b:docs/evidence/stage/prefab_table.txt, old admitted census; common::fnv1a64
// over each complete `enemy <key> ...` line without LF. No dependency on that file at test time.
pub fn census() -> impl Iterator<Item = (&'static str, u64)> {
    include_str!("admitted.txt").lines().map(|line| {
        let (key, hash) = line.split_once(' ').unwrap();
        (key, u64::from_str_radix(hash, 16).unwrap())
    })
}

// Keep only the real records used by the case, so an unrelated file cannot fail first.
pub fn export(enemies: &[&str], tiles: &[&str]) -> (Root, Value) {
    let root = Root::new();
    let schema = fs::read("prefab_data/schema.json").unwrap();
    fs::write(root.0.join("schema.json"), &schema).unwrap();
    let mut entries = Vec::new();
    for (kind, keys) in [("enemy", enemies), ("tile", tiles)] {
        fs::create_dir(root.0.join(kind)).unwrap();
        for &key in keys {
            let text = if kind == "enemy" {
                PREFABS.enemy_record(key)
            } else {
                PREFABS.tile_record(key)
            }
            .unwrap();
            let mut entry = json!({"kind":kind,"key":key});
            replace(&root, &mut entry, text);
            entries.push(entry);
        }
    }
    let manifest = json!({
        "format": "arknights-sim-prefab-data 1",
        "schema": format!("{:016x}",fnv1a64(&schema)),
        "prefabs": entries,
    });
    (root, manifest)
}

pub fn replace(root: &Root, entry: &mut Value, text: &str) {
    let kind = entry["kind"].as_str().unwrap();
    let key = entry["key"].as_str().unwrap();
    fs::write(root.0.join(format!("{kind}/{key}.json")), text).unwrap();
    entry["fnv1a64"] = json!(format!("{:016x}", fnv1a64(text.as_bytes())));
}

pub fn save(root: &Root, manifest: &Value) {
    fs::write(root.0.join("manifest.json"), manifest.to_string()).unwrap();
}
