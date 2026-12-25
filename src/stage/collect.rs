//! What a run needs beside what names it: from the names that a squad gives, along the references.
use super::GameData;
use crate::parts::buff::Request;
use crate::read::{Log, Result};
use serde_json::Value;
use std::collections::BTreeMap;

/// The buff templates of these `requests`, those of the breaks of the elements and those that they create, each
/// once, by name. One that a table lacks is left out: whoever uses it reports that.
pub(super) fn templates<'a>(
    log: &Log,
    data: &GameData,
    requests: impl Iterator<Item = &'a Request>,
) -> Result<BTreeMap<String, Value>> {
    let mut found = BTreeMap::new();
    let mut wanted = Vec::new();
    for request in requests {
        wanted.extend(data.buffs.template(log, request)?);
    }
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
        found.insert(name, template);
    }
    Ok(found)
}

/// Adds the templates of the buffs that `value` holds.
fn references(log: &Log, data: &GameData, value: &Value, names: &mut Vec<String>) -> Result<()> {
    let below: Vec<_> = match value {
        Value::Object(members) => {
            let text = |name| members.get(name).and_then(Value::as_str);
            if members.get("loadFromDB") == Some(&Value::Bool(true)) {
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
