use super::common::short;
use super::modes::{is_ability, lone_talent};
use super::*;
use crate::entity::BuffData;
use crate::parts::buff::Place;
use crate::read::Rule::Skills;

pub(in crate::stage) struct TalentPrefab {
    pub dummy: bool,
    pub trigger: Option<search::TriggerPrefab>,
    pub grants: Vec<Vec<Request>>,
    pub class: Arc<dyn crate::entity::TalentClass>,
}

pub(in crate::stage) enum ModulePart {
    Trait,
    Talent(Box<(Talent, TalentPrefab)>),
}

impl ModulePart {
    pub(super) fn read(h: &Hierarchy<'_>) -> Result<Judged<Self>> {
        if let Some(talent) = lone_talent(h)? {
            let prefab = Faults::read(|f| TalentPrefab::read(f, h, &talent));
            return Ok(prefab.map(|p| Self::Talent(Box::new((talent, p)))));
        }
        let root = h
            .components
            .values()
            .find(|c| c.owner == 0 && is_ability(c));
        Ok(Faults::read(|f| {
            root.ok_or_else(|| f.reject("root", Data("require an ability or talent")))?;
            Ok(Self::Trait)
        }))
    }
}

pub(super) fn buffs(
    f: &Faults<'_>,
    ability: &Component<'_>,
    field: &'static str,
    place: Place,
) -> Checked<Vec<Request>> {
    let f = &f.below(&format!("{}.", short(ability.name)));
    let list = || f.reject(field, Data("require a list"));
    let buffs = ability.data.get(field).map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    every(buffs.map(|(i, d)| {
        let at = f.below(&format!("{field}[{i}]."));
        if field == "_deckBuffs" {
            request(
                &at.below("buff."),
                &d.get("buff").map_err(|_| list())?,
                place,
            )
        } else {
            request(&at, &d, place)
        }
    }))
}

impl TalentPrefab {
    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, talent: &Talent) -> Checked<Self> {
        let component = &h.components[&h.ids[&talent.path_id]];
        let d = &component.data;
        let read = crate::parts::find(crate::parts::TALENTS, short(&talent.class))
            .ok_or_else(|| f.reject(&talent.class, Skills("no registered talent component")))?;
        let own = f.below(&format!("{}.", short(component.name)));
        let mut grants = Vec::new();
        let class = read(&mut Raw(&own, d), &mut grants)?;
        // Only a Talent attaches buffs, and has the switch.
        let dummy = d.declares("_attachInDummy") && Raw(&own, d).truth("_attachInDummy")?;
        let trigger = if d.declares("_trigger") {
            let t = d
                .get("_trigger")
                .and_then(|v| v.trigger(h))
                .map_err(|_| own.reject("_trigger", Data("require local talent trigger")))?;
            t.map(|t| search::any_trigger(&own, h, t.path_id))
                .transpose()?
        } else {
            None
        };
        if d.declares("_deckBuffs") {
            grants.push(buffs(f, component, "_deckBuffs", anywhere)?);
        }
        d.close(&own);
        Ok(Self {
            dummy,
            class,
            trigger,
            grants,
        })
    }
}

pub(super) fn anywhere(_: &Faults<'_>, _: &BuffData) {}
