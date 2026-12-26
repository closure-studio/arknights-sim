//! Resource discovery. Construction and validation belong to the ability and behaviour readers.
use super::*;

pub(super) fn short(class: &str) -> &str {
    class.rsplit('.').next().expect("a class has a name")
}

/// The component's descendants, in hierarchy order. A nested talent owns its own subtree.
pub(super) fn subtree<'h, 'a>(
    h: &'h Hierarchy<'a>,
    owner: usize,
) -> impl Iterator<Item = &'h Component<'a>> {
    h.components
        .values()
        .filter(move |c| h.chain(c.owner).any(|p| p == owner))
}

pub(super) fn requests(f: &Faults<'_>, c: &Component<'_>) -> Checked<Vec<Request>> {
    let mut found = Vec::new();
    if short(c.name) == "Svash2DeckAuraBehaviour" {
        found.extend(talent::buffs(f, c, "_deckBuffs", talent::anywhere)?);
    }
    for key in [
        "_additiveActiveBuffs",
        "_buffsToBlockee",
        "_passiveBuffs",
        "_activeBuffs",
        "_buffs",
        "_buffsWhenCasted",
        "_unmanagedBuffsWhenToggleOn",
        "_buffsWhenToggleOff",
        "_buffsWhenDiscard",
    ] {
        // Validators and selectors also have `_buffs`, but theirs are strings (2B4E36C, 2AC1358).
        if c.data.node[3].as_array().is_some_and(|fields| {
            fields
                .iter()
                .any(|field| field[1] == key && field[3][0][3][1][0] == "BuffData")
        }) {
            found.extend(talent::buffs(f, c, key, talent::anywhere)?);
        }
    }
    Ok(found)
}

pub(in crate::stage) struct ActivePrefab {
    pub animations: Vec<String>,
    requests: Vec<Request>,
}

impl ActivePrefab {
    pub fn buffs(&self) -> impl Iterator<Item = &Request> {
        self.requests.iter()
    }

    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Self> {
        let mut animations = Vec::new();
        let mut found = Vec::new();
        for part in subtree(h, c.owner) {
            found.extend(requests(f, part)?);
            if !modes::is_ability(part) {
                continue;
            }
            if let Some(key) = part
                .data
                .value("_animKey")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                animations.push(key.to_owned());
            }
        }
        Ok(Self {
            animations,
            requests: found,
        })
    }
}

/// PhysicsMaterial2D of a collider. Without one it has the default of the settings (570094).
pub(super) fn material(
    f: &Faults<'_>,
    collider: &Slot<'_, '_>,
) -> Checked<crate::entity::Material> {
    let name = "m_Material";
    let missing = |_| f.reject(name, Data("require a material or a reference to one"));
    let own = collider.get(name).map_err(missing)?;
    if own.declares("bounciness") {
        let read = |name| Ok(f32::from_bits(own.bits(name)?));
        let both = || -> Result<_> { Ok((read("friction")?, read("bounciness")?)) };
        let (friction, bounce) = both().map_err(missing)?;
        return Ok(crate::entity::Material { friction, bounce });
    }
    match own.pointer().map_err(missing)? {
        (0, 0) => Ok(crate::entity::Material::default()),
        (_, id) => {
            let rule = Rule::Enemies("require the export of this PhysicsMaterial2D");
            Err(f.reject(&format!("{name} {id}"), rule))
        }
    }
}
