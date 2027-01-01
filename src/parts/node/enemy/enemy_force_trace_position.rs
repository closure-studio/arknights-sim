use super::super::{require, unit::parent_ability, wants};
use super::{
    Action, ActionTargetType, BattleController, Command, Node, Object, Site, Snapshot, target,
};
use crate::engine::InstanceId;
use crate::entity::parse_direction;
use crate::math::{DIRECTIONS, Vec2};
use crate::read::{Rule::Scope, Unused};

#[derive(Debug)]
pub(super) struct Trace {
    grant: Option<super::super::grants::Grant>,
    source: Option<ActionTargetType>,
    stop: bool,
    reach: Vec2,
    random: bool,
    along: f32,
    max: f32,
}

pub(in crate::parts) fn read(v: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    require(
        v,
        Scope,
        wants!(
            "_loadMapPosFromBlackboard": "false",
            "_loadPosFromBlackboard": "false",
            "_traceFarthestTile": "false",
            "_assignTraceTargetPosToBlackboard": "false"
        ),
    );
    v.ignore(
        Unused::Native,
        &[
            "_loadMapPosXKey",
            "_loadMapPosYKey",
            "_loadPosColKey",
            "_loadPosRowKey",
            "_traceTargetRowKey",
            "_traceTargetColKey",
        ],
    );
    let grant = if v.bool("_createBuffToTraceTarget")? {
        let buff = v.get("_buffToTraceTarget")?.object()?;
        let ends = if v.bool("_isTraceTargetBuffDerived")? {
            Some(v.bool("_finishTraceTargetBuffIfParentFinish")?)
        } else {
            v.ignore(Unused::Native, &["_finishTraceTargetBuffIfParentFinish"]);
            None
        };
        Some(super::super::grants::Grant {
            data: super::super::buff::new_buff(v, buff, None, site)?,
            ends,
        })
    } else {
        v.ignore(
            Unused::Native,
            &[
                "_buffToTraceTarget",
                "_isTraceTargetBuffDerived",
                "_finishTraceTargetBuffIfParentFinish",
            ],
        );
        None
    };
    let source = if v.bool("_useSelectorPosition")? {
        v.ignore(Unused::Native, &["_source"]);
        None
    } else {
        Some(target(v, "_source")?)
    };
    let mut offset = v.get("_reachOffset")?.object()?;
    let reach = (offset.float("x")?, offset.float("y")?);
    offset.close();
    Ok(Box::new(Command(
        target(v, "_target")?,
        Action::ForceTrace(Trace {
            grant,
            source,
            stop: v.bool("_stopTraceWhenNoTarget")?,
            reach,
            random: v.bool("_randomOffset")?,
            along: v.float("_endPosOffsetAlongDirection")?,
            max: v.float("_maxTraceDist")?,
        }),
    )))
}

impl Trace {
    // 335FB20/335FC20: check candidates against the main cursor (2B7D79C), not the active trace.
    fn destination(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        s: &Snapshot,
    ) -> Option<InstanceId> {
        if let Some(source) = self.source {
            return b.action_target(s, source);
        }
        let selector = b.ability_selector(&parent_ability(b, s)?)?;
        let input = b
            .selector(&selector)
            .ability
            .as_ref()
            .and_then(|a| b.input_target(a));
        let found = b.find_targets_at(&selector, b.ability_position(id), input)?;
        let route = &b.cursor(b.main_cursor(id)).route;
        found
            .into_iter()
            .find(|&to| b.route_leads(route, b.grid(to)))
    }

    // EnemyForceTracePosition.Execute 335F6BC.
    pub(super) fn execute(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        s: &Snapshot,
        board: Option<&super::BoardRef>,
    ) -> bool {
        let missing = |b: &mut BattleController| {
            if self.stop {
                super::clear_trace(b, id);
            }
            false
        };
        let Some(to) = self.destination(b, id, s) else {
            return missing(b);
        };
        // 335FDB8: grant even if the subsequent route check fails.
        if let Some(grant) = &self.grant {
            let ability = s.buff.and_then(|parent| b.buff_ability(parent));
            grant.give(b, to, id, b.board(board).clone(), ability.as_ref(), s.buff);
        }
        let tile = b.grid(to);
        let route = b.trace_route(tile, b.enemy(id).motion(), false);
        if self.max > 0. {
            let distance = b.stage().routes.get(&route).node(
                b.map(),
                0,
                crate::stage::RouteMap::Target,
                b.grid(id),
            );
            if distance.is_none_or(|n| n.to_final < 0 || n.to_final as f32 > self.max) {
                return false;
            }
        }
        if !b.route_leads(&route, tile) {
            return missing(b);
        }
        // 3360094 precedes lazy cursor creation. ResetReachedOffset may draw again (297CDA0).
        let reach = if self.random {
            b.map_random().vector2(self.reach)
        } else {
            self.reach
        };
        let at = b.trace_cursor_of(id);
        if self.along >= 0. {
            let (x, y) = DIRECTIONS[usize::from(parse_direction(b.enemy(id).last_direction, 0.))];
            b.set_reached_offset(at, (x * self.along, y * self.along));
        } else {
            b.reset_reached_offset(at, reach);
        }
        b.change_route(at, route);
        true
    }
}
