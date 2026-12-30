use super::*;
use crate::stage::route::CheckpointData;

#[derive(Debug)]
struct Insert {
    source: Option<ActionTargetType>,
    target: ActionTargetType,
    clear: bool,
    insert: Option<usize>,
    reassign: Option<usize>,
    registered: bool,
    check: bool,
    point: CheckpointData,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = if o.bool("_toMapPosition")? {
        o.ignore(Unused::Native, &["_source"]);
        None
    } else {
        Some(target(o, "_source")?)
    };
    let mut index = |flag, key| -> Result<_> {
        if !o.bool(flag)? {
            o.ignore(Unused::Native, &[key]);
            return Ok(None);
        }
        usize::try_from(o.int(key)?)
            .map(Some)
            .map_err(|_| o.reject(key, Data("require a nonnegative checkpoint index")))
    };
    let insert = index("_manuallySpecifyInsertIndex", "_insertIndex")?;
    let reassign = index("_manuallySpecifyReassignIndex", "_reassignIndex")?;
    let mut offset = o.get("_reachOffset")?.object()?;
    let reach_offset = (offset.float("x")?, offset.float("y")?);
    offset.close();
    Ok(Box::new(Insert {
        source,
        target: target(o, "_target")?,
        clear: o.bool("_clearRouteBeforeInsert")?,
        insert,
        reassign,
        registered: o.bool("_addIntoRuntimeRoute")?,
        check: o.bool("_checkReachable")?,
        point: CheckpointData {
            kind: one_of(
                o,
                "_type",
                &[
                    ("MOVE", CheckpointData::MOVE),
                    ("WAIT_FOR_SECONDS", 1),
                    ("DISAPPEAR", 5),
                    ("APPEAR_AT_POS", CheckpointData::APPEAR_AT_POS),
                ],
                Data("require MOVE, WAIT_FOR_SECONDS, DISAPPEAR or APPEAR_AT_POS"),
            )?,
            time: o.float("_time")?,
            position: GridPosition { row: 0, col: 0 },
            random_offset: o.bool("_randomizeReachOffset")?,
            reach_offset,
            reach_distance: 0., // 4435384
        },
    }))
}

impl ActionNode for Insert {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 3361D1C: resolve the destination before testing the enemy's main cursor.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let position = match self.source {
            Some(who) => b
                .action_target(s, who)
                .filter(|&id| b.any_unit(id).is_some())
                .map(|id| b.grid(id)),
            None => board
                .and_then(|_| b.board(board).text("location"))
                .and_then(location),
        };
        let Some(position) = position else {
            return false;
        };
        let Some(id) = b.action_target(s, self.target).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let at = b.main_cursor(id);
        if !b.has_cursor(at) {
            return true;
        }
        let cursor = b.cursor(at);
        let old = cursor.data.clone();
        let index = self
            .insert
            .unwrap_or(if self.clear { 0 } else { cursor.index });
        // 3362058–3362224: even a manual index beyond the cleared array does not grow it.
        let len = if self.clear {
            1
        } else {
            old.checkpoints.len() + 1
        };
        let mut points = Vec::with_capacity(len);
        let mut previous = old.checkpoints.iter();
        for i in 0..len {
            if i == index {
                points.push(CheckpointData {
                    position,
                    ..self.point
                });
            } else if let Some(&point) = previous.next() {
                points.push(point);
            } else {
                return false;
            }
        }
        let generate = |b: &mut BattleController, data| {
            if self.registered {
                b.runtime_route(b.enemy(id).options.serial, data)
            } else {
                b.generate_route(data)
            }
        };
        let route = generate(
            b,
            crate::stage::route::RouteData {
                checkpoints: points,
                ..(*old).clone()
            },
        );
        b.reassign_route(id, route, self.reassign.unwrap_or(index));
        if self.check && !b.route_leads(&b.cursor(at).route, b.grid(id)) {
            // 33623A8–336240C: rollback uses the insert index, not the reassign override.
            let restored = generate(b, (*old).clone());
            b.reassign_route(id, restored, index);
            return false;
        }
        true
    }
}
