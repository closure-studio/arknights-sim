use super::assembly::{Assembly, Parameters};
use super::blackboard::Blackboard;
use super::prefab::{Broken, PrefabData};
use super::read::{self, Result};
use super::skill::{modifiers, number};
use super::{GameData, LoadError, Member, SkillCast};
use crate::engine::Buff;
use crate::entity::Effect;
use serde_core::Deserializer;
use serde_core::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

/// A buff that a talent puts on its operator at each deployment.
#[derive(Clone)]
pub(crate) struct Passive {
    pub buff: Buff,
    pub effect: Option<Effect>,
}

/// What the talents of one member do in a battle. Loading builds it and nothing changes it.
#[derive(Default)]
pub(super) struct Talents {
    /// Character._GetDefaultModeIndex 2B6C990: that of the last talent that names one.
    pub default_mode: usize,
    /// In the order of the talents, which is that of Character.OnInit 2B6926C.
    pub passives: Vec<Passive>,
}

impl Talents {
    /// The active talents of `unit`, which is `m`. An error names the first thing in them that a run
    /// does not execute.
    pub fn read(
        prefabs: &PrefabData,
        m: &Member,
        unit: &Assembly<'_>,
        templates: &mut Templates,
        file: &Path,
    ) -> Result<Self> {
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!("only a member has a squad entry")
        };
        let skill = unit.skill.as_ref().and_then(|skill| match &skill.cast {
            SkillCast::Buff(cast) => Some(&cast.buff.key),
            SkillCast::Attack { .. } => None,
        });
        let after = unit.after.as_ref().map(|buff| &buff.key);
        let mut talents = Self::default();
        let known = prefabs.graph(&m.character)?.talents.iter();
        for (definition, prefab) in known.zip(prefabs.talents(&m.character)) {
            let mut active = unit.talents.iter();
            let Some(talent) = active.find(|t| t.definition.path_id == definition.path_id) else {
                continue;
            };
            let mut candidates = parameters.keyed(&definition.key);
            let candidate = candidates.next().expect("an active talent has its row");
            let fail = |(field, rule): Broken| {
                m.reject(file, &format!("{} {field}", candidate.board.source), rule)
            };
            if candidate.range_id.as_ref().is_some_and(|id| !id.is_empty()) {
                return Err(fail(("rangeId".into(), "require none")));
            }
            let prefab = prefab.as_ref().map_err(|broken| fail(broken.clone()))?;
            talents.default_mode = prefab.default_mode.unwrap_or(talents.default_mode);
            let mut board = Blackboard::default();
            for entry in &talent.received {
                board.put(entry.key.clone(), entry.value.clone());
            }
            for passive in &prefab.passives {
                let key = &passive.buff.key;
                let others = talents.passives.iter().map(|p| &p.buff.key);
                let mut others = others.chain(skill).chain(after);
                if others.any(|other| other == key) {
                    let rule = "require a key that no other buff of the operator has";
                    return Err(fail((format!("buff {key}"), rule)));
                }
                let template = templates.get(&passive.template)?;
                let effect = effect(&passive.template, template, &board).map_err(fail)?;
                let modifiers = modifiers(&passive.buff.modifiers, &board).map_err(fail)?;
                talents.passives.push(Passive {
                    buff: Buff {
                        key: key.clone(),
                        lifetime: None,
                        modifiers,
                        flags: Vec::new(),
                    },
                    effect,
                });
            }
        }
        Ok(talents)
    }
}

const EVADE: &str = "Torappu.Battle.Action.Nodes+Evade, Assembly-CSharp";

/// What the template `name` does to a buff with this `board`.
fn effect(
    name: &str,
    template: Option<&Value>,
    board: &Blackboard,
) -> std::result::Result<Option<Effect>, Broken> {
    let path = format!("template {name}");
    let template = template.ok_or_else(|| (path.clone(), "require a template of this name"))?;
    let events = format!("{path}.eventToActions");
    let list = template["eventToActions"].as_object();
    let list = list.ok_or_else(|| (events.clone(), "require an object"))?;
    let mut effect = None;
    for (event, nodes) in list {
        let event_path = format!("{events}.{event}");
        let nodes = nodes.as_array().filter(|_| event == "ON_TAKE_DAMAGE");
        let nodes = nodes.ok_or((event_path.clone(), "require only ON_TAKE_DAMAGE"))?;
        for (i, node) in nodes.iter().enumerate() {
            let field = |field: &str| format!("{event_path}[{i}].{field}");
            if node["$type"] != EVADE {
                return Err((field("$type"), "require Nodes.Evade"));
            }
            if effect.is_some() {
                return Err((field("$type"), "require one node"));
            }
            if node["_applyWayFilter"] != "ALL" {
                return Err((field("_applyWayFilter"), "require ALL"));
            }
            let (physical, arts) = match node["_damageMask"].as_str() {
                Some("PHYSICAL") => (true, false),
                Some("MAGICAL") => (false, true),
                Some("PHYSICAL_AND_MAGICAL") => (true, true),
                _ => {
                    let rule = "require PHYSICAL, MAGICAL or PHYSICAL_AND_MAGICAL";
                    return Err((field("_damageMask"), rule));
                }
            };
            effect = Some(Effect::Evade {
                physical,
                arts,
                probability: number(board, "prob", 0.)?,
            });
        }
    }
    if template["onEventPriority"] != "DEFAULT" {
        return Err((format!("{path}.onEventPriority"), "require DEFAULT"));
    }
    Ok(effect)
}

/// The buff templates that the talents of a squad name. The file has 31 MB, so it is read once, for
/// these alone, and not before a member has an active talent.
pub(super) struct Templates {
    file: PathBuf,
    names: BTreeSet<String>,
    read: Option<BTreeMap<String, Value>>,
}

impl Templates {
    pub fn new(data: &GameData, prefabs: &PrefabData, squad: &[Member]) -> Self {
        let talents = squad.iter().flat_map(|m| prefabs.talents(&m.character));
        let passives = talents.flatten().flat_map(|talent| &talent.passives);
        Self {
            file: data.root.join("battle/buff_template_data.json"),
            names: passives.map(|passive| passive.template.clone()).collect(),
            read: None,
        }
    }

    fn get(&mut self, name: &str) -> Result<Option<&Value>> {
        let read = match self.read.take() {
            Some(read) => read,
            None => {
                let text = read::text(&self.file)?;
                let mut json = serde_json::Deserializer::from_str(&text);
                let read = Named(&self.names).deserialize(&mut json);
                let read = read.and_then(|read| json.end().map(|()| read));
                read.map_err(|source| LoadError::Syntax {
                    path: self.file.clone(),
                    source: Box::new(source),
                })?
            }
        };
        Ok(self.read.insert(read).get(name))
    }
}

/// Reads the entries of an object that have these names and skips the others.
struct Named<'a>(&'a BTreeSet<String>);

impl<'de> DeserializeSeed<'de> for Named<'_> {
    type Value = BTreeMap<String, Value>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        json: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        json.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Named<'_> {
    type Value = BTreeMap<String, Value>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object of buff templates")
    }

    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<Self::Value, M::Error> {
        let mut found = BTreeMap::new();
        while let Some(name) = map.next_key::<String>()? {
            if self.0.contains(&name) {
                found.insert(name, map.next_value()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(found)
    }
}
