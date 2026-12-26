//! What a run needs beside what names it: from the names that a squad gives, along the references.
use super::GameData;
use super::prefab::{AssetKind, PrefabData};
use crate::engine::{Blackboard, BlackboardValue};
use crate::parts::buff::Request;
use crate::read::{Log, Result};
use serde_json::Value;
use std::collections::BTreeMap;

/// The buff templates of these `requests`, those of the breaks of the elements and those that they create, each
/// once, by name, with those of the projectiles that these records of prefabs and these `boards` name. One that
/// a table lacks is left out: whoever uses it reports that.
pub(super) fn templates<'a>(
    log: &Log,
    data: &GameData,
    requests: impl Iterator<Item = &'a Request>,
    prefabs: &PrefabData,
    launchers: impl Iterator<Item = &'a str>,
    boards: impl Iterator<Item = &'a Blackboard>,
) -> Result<BTreeMap<String, Value>> {
    let mut found = BTreeMap::new();
    let mut wanted = Vec::new();
    let mut shots = Shots {
        prefabs,
        keys: Vec::new(),
        next: 0,
    };
    for request in requests {
        match request {
            Request::Own(own) => wanted.extend(own.template.clone()),
            Request::Entry { key, .. } => shots.buff(log, data, key, &mut wanted)?,
        }
    }
    for record in launchers {
        let record = prefabs.named(record);
        shots.references(log, data, &record, &mut wanted)?;
        shots.launches(&record);
    }
    for (_, value) in boards.flat_map(Blackboard::entries) {
        if let BlackboardValue::String(text) = value {
            shots.add(text);
        }
    }
    shots.look_into(log, data, &mut wanted)?;
    if wanted.is_empty() {
        return Ok(found);
    }
    for key in data.breaks.values().flat_map(|row| &row.buffs) {
        shots.buff(log, data, key, &mut wanted)?;
    }
    while let Some(name) = wanted.pop() {
        if found.contains_key(&name) {
            continue;
        }
        let Some(template) = data.templates.get(log, &name)? else {
            continue;
        };
        shots.references(log, data, &template, &mut wanted)?;
        shots.launches(&template);
        shots.look_into(log, data, &mut wanted)?;
        found.insert(name, template);
    }
    Ok(found)
}

/// The projectiles that something launches, each once, and how many of them have been looked into.
struct Shots<'p> {
    prefabs: &'p PrefabData,
    keys: Vec<String>,
    next: usize,
}
impl Shots<'_> {
    /// Adds the projectile `key`, if there is one.
    fn add(&mut self, key: &str) {
        let known = self.prefabs.asset_record(AssetKind::Projectile, key);
        if known.is_some() && self.keys.iter().all(|own| own != key) {
            self.keys.push(key.to_owned());
        }
    }
    /// Adds every projectile that `value` names: fields of many names and the entries of boards do.
    fn launches(&mut self, value: &Value) {
        match value {
            Value::Object(members) => {
                if let Some(nodes) = nodes(members) {
                    self.launches(&nodes);
                }
                members.values().for_each(|value| self.launches(value));
            }
            Value::Array(values) => values.iter().for_each(|value| self.launches(value)),
            Value::String(text) => self.add(text),
            _ => {}
        }
    }
    /// Adds the templates of the buffs of the new ones to `names`, and what they launch in turn.
    fn look_into(&mut self, log: &Log, data: &GameData, names: &mut Vec<String>) -> Result<()> {
        while let Some(key) = self.keys.get(self.next) {
            let record = self.prefabs.asset_record(AssetKind::Projectile, key);
            let record = self
                .prefabs
                .named(record.expect("only such keys are added"));
            self.next += 1;
            self.references(log, data, &record, names)?;
            self.launches(&record);
        }
        Ok(())
    }
    /// Adds the template of the buff `key` of the table to `names`, and what its board launches.
    fn buff(
        &mut self,
        log: &Log,
        data: &GameData,
        key: &str,
        names: &mut Vec<String>,
    ) -> Result<()> {
        if let Some(entry) = data.buffs.raw(log, key)? {
            names.extend(entry["templateKey"].as_str().map(str::to_owned));
            self.launches(&entry);
        }
        Ok(())
    }
    /// Adds the templates of the buffs that `value` holds to `names`.
    fn references(
        &mut self,
        log: &Log,
        data: &GameData,
        value: &Value,
        names: &mut Vec<String>,
    ) -> Result<()> {
        let below: Vec<_> = match value {
            Value::Object(members) => {
                let text = |name| members.get(name).and_then(Value::as_str);
                if let Some(nodes) = nodes(members) {
                    self.references(log, data, &nodes, names)?;
                }
                // A prefab has a number for it.
                let listed = members.get("loadFromDB");
                if listed.is_some_and(|on| *on == true || *on == 1) {
                    if let Some(key) = text("buffKey") {
                        self.buff(log, data, key, names)?;
                    }
                } else {
                    names.extend(text("templateKey").map(str::to_owned));
                }
                members.values().collect()
            }
            Value::Array(values) => values.iter().collect(),
            _ => return Ok(()),
        };
        let mut below = below.into_iter();
        below.try_for_each(|value| self.references(log, data, value, names))
    }
}
/// The nodes of an ActionArray of a prefab.
fn nodes(members: &serde_json::Map<String, Value>) -> Option<Value> {
    serde_json::from_str(members.get("SerializedState")?.as_str()?).ok()
}
