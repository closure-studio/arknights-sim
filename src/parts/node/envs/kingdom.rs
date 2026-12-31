//! What asks Act55SideBossManager for zones, fireballs and burning cards.
use super::{ALL, ActionNode, B, BoardRef, Node, NodeRef, Snapshot, SourceType, Target, box_of};
use crate::engine::action::{ActionList, BUFF, FROM_ABILITY, FROM_PROJECTILE};
use crate::engine::projectile::{Launch, Origin};
use crate::entity::{Aim, ProjectileEvent};
use crate::parts::ability::listener::kingdom::named;
use crate::parts::node::{Site, list, one_of, optional_key, projectile, target};
use crate::read::{Object, Rule::Data, Unused};

#[derive(Debug)]
enum Act {
    /// Act55SideSummonKingdomZone 317EF00
    Summon {
        of: Target,
        ability: String,
        count: i32,
        count_key: String,
        anchor: String,
    },
    /// Act55SideRemoveKingdomZonesInRange 317F348. None removes all.
    Remove(Option<(Target, String)>),
    /// Act55SideSetHandPermanentlyIgnited 317F860
    Ignite(bool),
}
pub(in crate::parts) fn summon(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Act::Summon {
        of: target(o, "_ownerType")?,
        ability: optional_key(o, "_abilityName")?.unwrap_or_default(),
        count: o.int("_zoneCount")?,
        count_key: o.string("_zoneCountKey")?.into(),
        anchor: optional_key(o, "_anchorKey")?.unwrap_or_default(),
    }))
}
pub(in crate::parts) fn remove(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if o.bool("_removeAll")? {
        o.ignore(Unused::Native, &["_centerType", "_rangeId"]);
        return Ok(Box::new(Act::Remove(None)));
    }
    let range = optional_key(o, "_rangeId")?.unwrap_or_default();
    Ok(Box::new(Act::Remove(Some((
        target(o, "_centerType")?,
        range,
    )))))
}
pub(in crate::parts) fn ignite(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Act::Ignite(o.bool("_ignited")?)))
}
impl ActionNode for Act {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::Summon {
                of,
                ability,
                count,
                count_key,
                anchor,
            } => {
                let of = b.action_target(s, *of).filter(|&id| b.alive(id));
                let Some(id) = of.filter(|_| b.kingdom_fire().is_some()) else {
                    return false;
                };
                let own = b.board(board);
                let Some(a) = named(b, id, own.text("ability_name").unwrap_or(ability)) else {
                    return false;
                };
                let count = own.int(count_key).unwrap_or(*count);
                let anchor = own.text("key").unwrap_or(anchor).to_owned();
                b.cast_kingdom(&a, count, &anchor);
                true
            }
            Self::Remove(None) => b.remove_kingdom(None),
            Self::Remove(Some((of, range))) => {
                if b.kingdom_fire().is_none() {
                    return false;
                }
                let of = b.action_target(s, *of);
                let Some((id, at)) = of.and_then(|id| Some((id, b.root_tile(id)?))) else {
                    return false;
                };
                let own = b.board(board);
                let range = own.text("range_id").unwrap_or(range);
                let tiles = box_of(b, (at, b.unit(id).direction), range);
                b.remove_kingdom(Some(&tiles))
            }
            Self::Ignite(on) => b.ignite_hand(*on),
        }
    }
}

/// Act55SideEmitHorizontalFireballs 317E450
#[derive(Debug)]
struct Fireballs {
    from: Target,
    key: Option<String>,
    height: f32,
    event: ProjectileEvent,
    actions: ActionList,
    edge: ActionList,
    /// `_reachedEdgeActionsOnlyInFinalPhase`
    last_phase: bool,
}
pub(in crate::parts) fn fireballs(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    Ok(Box::new(Fireballs {
        from: target(o, "_sourceType")?,
        key: projectile::key(o, site, false)?,
        height: o.float("_heightOverHighland")?,
        event: one_of(
            o,
            "_hitEvent",
            &events,
            Data("require an event of a projectile"),
        )?,
        actions: list(o.get("_actions")?, &mut site.nested(false))?,
        edge: list(o.get("_reachedEdgeActions")?, &mut site.nested(false))?,
        last_phase: o.bool("_reachedEdgeActionsOnlyInFinalPhase")?,
    }))
}
impl ActionNode for Fireballs {
    fn allowed_source(&self) -> SourceType {
        BUFF | FROM_ABILITY | FROM_PROJECTILE
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let of = b.action_target(s, self.from);
        let Some((id, at)) = of.and_then(|id| Some((id, b.root_tile(id)?))) else {
            return false;
        };
        let Some(data) = projectile::data(b, board, self.key.as_ref()) else {
            return false;
        };
        // 317E650: with the manager only the boss itself shoots.
        let (source, last_phase) = match b.kingdom_fire() {
            None => (id, None),
            Some(None) => return false,
            Some(Some(fire)) => (fire.source, Some(fire.last_phase)),
        };
        let own = projectile::ability(b, by, s, false);
        let Some(ability) = own.or_else(|| b.kingdom_ability(source)) else {
            return false;
        };
        // 317E898
        let edge = !self.edge.is_empty() && (!self.last_phase || last_phase == Some(true));
        let height = b.game().unwrap().run.highland + self.height;
        let (x, y) = at.center();
        let mut any = false;
        for step in [1, -1] {
            let explodes = b.explode_col(at.col, step).filter(|_| edge);
            let last = if step < 1 {
                0
            } else {
                b.map().width as i32 - 1
            };
            let steps = (explodes.unwrap_or(last) - at.col).abs().max(1) as f32;
            let way = step as f32;
            let place = |far: f32| Aim::Directed([x + way * far, y, -height], (way, 0.));
            let Some(shot) = b.launch(Launch {
                data: &data,
                from: Origin::Unit(source, ability.clone()),
                start: place(0.5),
                target: place(steps),
            }) else {
                continue;
            };
            if let Some(board) = board {
                b.register_board(shot, board, true);
            }
            b.register_actions(shot, self.event, &self.actions, true, false);
            if explodes.is_some() {
                let reached = ProjectileEvent::Reached;
                b.register_actions(shot, reached, &self.edge, true, false);
            }
            any = true;
        }
        any
    }
}
