use super::common::{short, subtree};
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
    requests: Vec<Request>,
}

pub(in crate::stage) enum ModulePart {
    Trait(TraitPrefab),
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
            let a = root.ok_or_else(|| f.reject("root", Data("require an ability or talent")))?;
            TraitPrefab::read(f, h, a).map(Self::Trait)
        }))
    }
    pub fn buffs(&self) -> impl Iterator<Item = &Request> {
        let (requests, grants) = match self {
            Self::Trait(t) => (&t.requests, &[][..]),
            Self::Talent(t) => (&t.1.requests, t.1.grants.as_slice()),
        };
        requests.iter().chain(grants.iter().flatten())
    }
}

#[derive(Default)]
pub(in crate::stage) struct TraitPrefab {
    requests: Vec<Request>,
}
impl TraitPrefab {
    pub fn buffs(&self) -> impl Iterator<Item = &Request> {
        self.requests.iter()
    }
    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, a: &Component<'_>) -> Checked<Self> {
        let mut requests = Vec::new();
        for c in subtree(h, a.owner) {
            requests.extend(common::requests(f, c)?);
        }
        Ok(Self { requests })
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
    every(buffs.map(|(i, d)| request(&f.below(&format!("{field}[{i}].")), &d, place)))
}

impl TalentPrefab {
    pub fn buffs(&self) -> impl Iterator<Item = &Request> {
        self.requests.iter().chain(self.grants.iter().flatten())
    }
    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, talent: &Talent) -> Checked<Self> {
        let component = &h.components[&h.ids[&talent.path_id]];
        let d = &component.data;
        let read = crate::parts::find(crate::parts::TALENTS, short(&talent.class))
            .ok_or_else(|| f.reject(&talent.class, Skills("no registered talent component")))?;
        let own = f.below(&format!("{}.", short(component.name)));
        let class = read(&mut Raw(&own, d))?;
        // Only a Talent attaches buffs, and has the switch.
        let dummy = d.declares("_attachInDummy") && Raw(&own, d).truth("_attachInDummy")?;
        let mut requests = Vec::new();
        for part in subtree(h, component.owner) {
            requests.extend(common::requests(f, part)?);
        }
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
        let mut grants = Vec::new();
        if d.declares("_deckBuffs") {
            let bad = || own.reject("_deckBuffs", Data("require deck buff rows"));
            let list = d.get("_deckBuffs").map_err(|_| bad())?;
            let rows = list.elements().map_err(|_| bad())?;
            let buffs = every(rows.enumerate().map(|(i, row)| {
                let slot = row.get("buff").map_err(|_| bad())?;
                request(
                    &own.below(&format!("_deckBuffs[{i}].buff.")),
                    &slot,
                    anywhere,
                )
            }))?;
            grants.push(buffs);
        }
        if d.declares("_extraRebornDataPresets") {
            grants.push(buffs(f, component, "_buffs", anywhere)?);
            let bad = || own.reject("_extraRebornDataPresets", Data("require preset buff lists"));
            let presets = d.get("_extraRebornDataPresets").map_err(|_| bad())?;
            for (i, preset) in presets.elements().map_err(|_| bad())?.enumerate() {
                let path = own.below(&format!("_extraRebornDataPresets[{i}].buffs"));
                let buffs = preset.get("buffs").map_err(|_| bad())?;
                let list = buffs.elements().map_err(|_| bad())?;
                grants.push(every(list.enumerate().map(|(j, b)| {
                    request(&path.below(&format!("[{j}].")), &b, anywhere)
                }))?);
            }
        }
        d.close(&own);
        Ok(Self {
            dummy,
            class,
            requests,
            trigger,
            grants,
        })
    }
}

pub(super) fn anywhere(_: &Faults<'_>, _: &BuffData) {}
