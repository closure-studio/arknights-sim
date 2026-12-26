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
        if c.data.declares(key) {
            found.extend(talent::buffs(f, c, key, talent::anywhere)?);
        }
    }
    Ok(found)
}

pub(in crate::stage) struct ActivePrefab {
    pub aliases: Vec<(String, bool)>,
    pub animations: Vec<String>,
    requests: Vec<Request>,
}

impl ActivePrefab {
    pub fn buffs(&self) -> impl Iterator<Item = &Request> {
        self.requests.iter()
    }

    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Self> {
        let mut aliases = Vec::new();
        let mut animations = Vec::new();
        let mut found = Vec::new();
        for part in subtree(h, c.owner) {
            found.extend(requests(f, part)?);
            if !modes::is_ability(part) {
                continue;
            }
            let meta = part
                .data
                .get("_metadata")
                .map_err(|_| f.reject("_metadata", Data("require ability metadata")))?;
            let alias = meta
                .value("namedAsAlias")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            aliases.push((
                alias.unwrap_or(h.nodes[part.owner].name).to_owned(),
                short(part.name) == "ActiveBuffAbility",
            ));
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
            aliases,
            animations,
            requests: found,
        })
    }
}
