use super::{PREFAB_DIR, PREFABS, Root, fnv1a64};
use serde_json::{Value, json};
use std::fs;

// Keep only the real records used by the case, so an unrelated file cannot fail first.
pub fn export(enemies: &[&str], tiles: &[&str]) -> (Root, Value) {
    let root = Root::new();
    let schema = fs::read(format!("{PREFAB_DIR}/schema.json")).unwrap();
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

pub fn duplicate_root_component(record: &mut Value, index: usize) {
    let mut component = record[index].clone();
    component[0] = json!(1);
    let links = record[0][2][0].as_array_mut().unwrap();
    links.push(json!([[0, 1]]));
    let position = links.len();
    record.as_array_mut().unwrap().insert(position, component);
}

pub fn replace(root: &Root, entry: &mut Value, text: &str) {
    let kind = entry["kind"].as_str().unwrap();
    let key = entry["key"].as_str().unwrap();
    let path = root.0.join(format!("{kind}/{key}.json"));
    assert!(!root.0.join(kind).is_symlink() && !path.is_symlink());
    fs::write(path, text).unwrap();
    entry["fnv1a64"] = json!(format!("{:016x}", fnv1a64(text.as_bytes())));
}

pub fn save(root: &Root, manifest: &Value) {
    fs::write(root.0.join("manifest.json"), manifest.to_string()).unwrap();
}
