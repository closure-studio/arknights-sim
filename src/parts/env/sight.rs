use super::*;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

// TileInfoMask (cs 1110835).
pub(crate) const TILE_INFO: &[(&str, i32)] = &[
    ("DEFAULT", 1),
    ("PROJECTILE_TRAP_VALID", 2),
    ("FIRST_REVEALED", 4),
    ("KEEP_REVEALED", 8),
];

struct Maker(Vec<(String, i32, bool)>);
pub(crate) fn maker(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    Ok(Arc::new(Maker(every(
        o.get("_maskSettings")?.indexed()?.map(|f| {
            let mut row = f.object()?;
            row.serialized();
            let entry = (
                row.string("statusKey")?.into(),
                row.get("tileInfoMask")?.masks(TILE_INFO)?,
                row.truth("isEnable")?,
            );
            row.close();
            Ok(entry)
        }),
    )?)))
}
impl Component for Maker {}
impl Executor for Maker {
    // 280A760 / 299A2DC: all matching rows, in order, even when the status repeats.
    fn changed(&self, b: &mut B, _: Part, event: Change<'_>) {
        let Some(tile) = event.tile else { return };
        for (name, mask, enable) in &self.0 {
            if name == event.name {
                if *enable {
                    b.mark_grid(tile, *mask);
                } else {
                    b.unmark_grid(tile, *mask);
                }
            }
        }
    }
}

#[derive(Clone)]
struct Sight {
    inside: String,
    outside: String,
    unseen: String,
}

pub(crate) fn sight_manager(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Sight {
        inside: o.string("_inSight")?.into(),
        outside: o.string("_outOfSight")?.into(),
        unseen: o.string("_notViewed")?.into(),
    }))
}

#[derive(Clone)]
struct Coverage {
    by_unit: BTreeMap<u32, Vec<usize>>,
    // (current, last notified), indexed in Map.TryGetTiles order.
    counts: Vec<(i32, i32)>,
}

impl Component for Sight {
    // 2926034 / 2925D28: the initial status is a prefab string, not outOfSight.
    fn init(&self, b: &mut B, me: Part) {
        use BattleEvent::{RallypointDead, RallypointReborn, UnitBorn, UnitFinish};
        let counts = vec![(0, 0); b.map().height * b.map().width];
        b.env_state(me).add(Coverage {
            by_unit: BTreeMap::new(),
            counts,
        });
        for event in [UnitBorn, RallypointReborn, RallypointDead, UnitFinish] {
            let sight = self.clone();
            b.env_listen(
                me.uid,
                event,
                Arc::new(move |b, (target, _)| {
                    let Some(id) = target.filter(|&id| b.is_character(id)) else {
                        return;
                    };
                    let uid = b.instance_uid(id);
                    if matches!(event, UnitBorn | RallypointReborn) {
                        // 2926268: birth only registers; a second birth preserves the old range.
                        b.env_state(me)
                            .get_mut::<Coverage>()
                            .by_unit
                            .entry(uid)
                            .or_default();
                    } else {
                        sight.update(b, me, uid, None);
                    }
                }),
            );
        }
        for tile in b.all_tiles() {
            b.change_env(
                me.uid,
                Change {
                    tile: Some(tile),
                    name: &self.unseen,
                    ..Default::default()
                },
            );
        }
    }
}

impl Manager for Sight {
    fn trigger(
        &self,
        b: &mut B,
        me: Part,
        name: Option<&str>,
        target: Option<Id>,
        _: Option<&BoardRef>,
    ) {
        // 334E9B0 / 2926AB0: an EnvEvent wrapper is not a Character.
        let Some(id) = target.filter(|&id| name.is_none() && b.is_character(id)) else {
            return;
        };
        // 2BC71DC / 29704A0: the primary display only, visiting each map tile once.
        let u = b.unit(id);
        let selector = u
            .combat
            .modes
            .get(u.mode)
            .and_then(|mode| mode.display)
            .map(|key| u.selectors[key.0].clone())
            .or_else(|| b.mode_selector(id));
        let mut next = Vec::new();
        if let Some(selector) = selector {
            for (i, tile) in b.all_tiles().enumerate() {
                if b.selector_contains(&selector, tile.center(), false) {
                    next.push(i);
                }
            }
        }
        self.update(b, me, b.instance_uid(id), Some(next));
    }
}

impl Sight {
    // 2926488 / 2926764 / 2926858: subtract and add before reporting even a 2 -> 1 change.
    fn update(&self, b: &mut B, me: Part, uid: u32, next: Option<Vec<usize>>) {
        let map = b.all_tiles();
        let mut state = b.env_state(me).get_mut::<Coverage>();
        if let Some(old) = state.by_unit.remove(&uid) {
            for i in old {
                state.counts[i].0 -= 1;
            }
        } else if next.is_none() {
            return;
        }
        if let Some(tiles) = next {
            for &i in &tiles {
                state.counts[i].0 += 1;
            }
            state.by_unit.insert(uid, tiles);
        }
        for (i, tile) in map.enumerate() {
            let (now, last) = state.counts[i];
            if now == last {
                continue;
            }
            let name = if now > 0 { &self.inside } else { &self.outside };
            b.change_env(
                me.uid,
                Change {
                    name,
                    tile: Some(tile),
                    ..Default::default()
                },
            );
            // 2926A64: callbacks may remove the manager or change coverage recursively.
            if b.environment(me.uid).is_none() {
                return;
            }
            state = b.env_state(me).get_mut::<Coverage>();
            state.counts[i].1 = state.counts[i].0;
        }
    }
}
