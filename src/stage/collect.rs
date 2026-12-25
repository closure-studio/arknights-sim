//! What a run needs beside what names it: from the names that a squad gives, along the references.
use super::GameData;
use crate::read::{LoadError, Log, Result};
use serde_json::Value;
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The buff templates, by name. The file has 31 MB, so it is not read before a squad needs one, and only
/// those that it needs are parsed.
#[derive(Default)]
pub(super) struct Templates(OnceLock<std::result::Result<Table, LoadError>>);

type Table = BTreeMap<String, Box<RawValue>>;

/// The buff templates with these `names` and those that they create, each once, by name. One that the
/// table lacks is left out: whoever uses it reports that.
pub(super) fn templates<'a>(
    log: &Log,
    data: &GameData,
    names: impl Iterator<Item = &'a str>,
) -> Result<BTreeMap<String, Value>> {
    let mut found = BTreeMap::new();
    let mut wanted: Vec<String> = names.map(str::to_owned).collect();
    if wanted.is_empty() {
        return Ok(found);
    }
    let file = data.root.join("battle/buff_template_data.json");
    let table = data.templates.0.get_or_init(|| {
        Log::load(|log| {
            let table = serde_json::from_str(&log.text(&file)?);
            table.map_err(|source| log.syntax(&file, source))
        })
    });
    let report = |error: &LoadError| log.report_all(error.failures().iter().cloned());
    let table = table.as_ref().map_err(report)?;
    while let Some(name) = wanted.pop() {
        let Some(raw) = table.get(&name).filter(|_| !found.contains_key(&name)) else {
            continue;
        };
        let template = log.parse(&file, raw.get().as_bytes())?;
        references(&template, &mut wanted);
        found.insert(name, template);
    }
    Ok(found)
}

/// Adds the templates of the buffs that `value` holds.
fn references(value: &Value, names: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            for (name, value) in members {
                match value {
                    Value::String(template) if name == "templateKey" => {
                        names.push(template.clone());
                    }
                    _ => references(value, names),
                }
            }
        }
        Value::Array(values) => values.iter().for_each(|value| references(value, names)),
        _ => {}
    }
}
