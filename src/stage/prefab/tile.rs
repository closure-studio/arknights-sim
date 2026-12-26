//! What the prefab of a tile says of it.
use super::*;
use crate::read::Rule::Levels;

pub(super) fn read(key: &str, h: &Hierarchy<'_>) -> Judged<()> {
    Faults::read(|f| {
        let mut others = h.components.values().filter(|c| c.name != "Transform");
        let base = others.next().filter(|c| {
            matches!(
                c.kind,
                Kind::Tile { key: k, height: 0, offset: 0, forced_collider: 0 } if k == key
            )
        });
        let base = base.filter(|_| h.nodes.len() == 1 && others.next().is_none());
        let base = base.ok_or_else(|| {
            let rule =
                "require a single base Tile with matching key, zero heights and no forced collider";
            f.reject("", Levels(rule))
        })?;
        let own = &f.below(" Tile.");
        // Everyone is on the same layer (2994848).
        base.data.flags(own, Levels, &[("_mapLayer", 0)]);
        base.data.close(own);
        Ok(())
    })
}
