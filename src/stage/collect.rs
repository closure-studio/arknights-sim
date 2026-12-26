//! What a run needs beside what names it: from the names that a squad gives, along the references.
use super::GameData;
use super::prefab::{AssetKind, PrefabData};
use crate::parts::buff::Request;
use crate::read::{Log, Result};
use serde_json::Value;
use std::collections::BTreeMap;

/// The buff templates of these `requests`, those of the breaks of the elements and those that they create, each
/// once, by name, with those of the projectiles that these records of prefabs launch. One that a table lacks is
/// left out: whoever uses it reports that.
pub(super) fn templates<'a>(
    log: &Log,
    data: &GameData,
    requests: impl Iterator<Item = &'a Request>,
    prefabs: &PrefabData,
    launchers: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<String, Value>> {
    let mut found = BTreeMap::new();
    let mut wanted = Vec::new();
    let mut shots = Shots::default();
    for request in requests {
        wanted.extend(data.buffs.template(log, request)?);
    }
    for record in launchers {
        launches(&parsed(record), &mut shots);
    }
    projectiles(log, data, prefabs, &mut shots, &mut wanted)?;
    if wanted.is_empty() {
        return Ok(found);
    }
    for key in data.breaks.values().flat_map(|row| &row.buffs) {
        wanted.extend(data.buffs.template_of(log, key)?);
    }
    while let Some(name) = wanted.pop() {
        if found.contains_key(&name) {
            continue;
        }
        let Some(template) = data.templates.get(log, &name)? else {
            continue;
        };
        references(log, data, &template, &mut wanted)?;
        launches(&template, &mut shots);
        projectiles(log, data, prefabs, &mut shots, &mut wanted)?;
        found.insert(name, template);
    }
    Ok(found)
}

fn parsed(record: &str) -> Value {
    serde_json::from_str(record).expect("opening the data has read it")
}

/// Adds the templates of the buffs of the new ones of `shots`, and what they launch in turn.
fn projectiles(
    log: &Log,
    data: &GameData,
    prefabs: &PrefabData,
    shots: &mut Shots,
    names: &mut Vec<String>,
) -> Result<()> {
    while let Some(key) = shots.keys.get(shots.next).cloned() {
        shots.next += 1;
        if let Some(record) = prefabs.asset_record(AssetKind::Projectile, &key) {
            let record = parsed(record);
            references(log, data, &record, names)?;
            launches(&record, shots);
        }
    }
    Ok(())
}

/// The projectiles that something launches, each once, and how many of them have been looked into.
#[derive(Default)]
struct Shots {
    keys: Vec<String>,
    next: usize,
}

/// Adds the projectiles that `value` names.
fn launches(value: &Value, shots: &mut Shots) {
    match value {
        Value::Object(members) => {
            let key = members.get("_projectileKey").and_then(Value::as_str);
            let key = key.filter(|key| !key.is_empty() && shots.keys.iter().all(|own| own != key));
            shots.keys.extend(key.map(str::to_owned));
            if let Some(nodes) = nodes(members) {
                launches(&nodes, shots);
            }
            members.values().for_each(|value| launches(value, shots));
        }
        Value::Array(values) => values.iter().for_each(|value| launches(value, shots)),
        _ => {}
    }
}
/// The nodes of an ActionArray of a prefab.
fn nodes(members: &serde_json::Map<String, Value>) -> Option<Value> {
    serde_json::from_str(members.get("SerializedState")?.as_str()?).ok()
}

/// Adds the templates of the buffs that `value` holds.
fn references(log: &Log, data: &GameData, value: &Value, names: &mut Vec<String>) -> Result<()> {
    let below: Vec<_> = match value {
        Value::Object(members) => {
            let text = |name| members.get(name).and_then(Value::as_str);
            if let Some(nodes) = nodes(members) {
                references(log, data, &nodes, names)?;
            }
            // A prefab has a number for it.
            let listed = members.get("loadFromDB");
            if listed.is_some_and(|on| *on == true || *on == 1) {
                let template = text("buffKey").map(|key| data.buffs.template_of(log, key));
                names.extend(template.transpose()?.flatten());
            } else {
                names.extend(text("templateKey").map(str::to_owned));
            }
            members.values().collect()
        }
        Value::Array(values) => values.iter().collect(),
        _ => return Ok(()),
    };
    below
        .into_iter()
        .try_for_each(|value| references(log, data, value, names))
}
