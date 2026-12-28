use super::{ActionRef, Arg, B, BattleEvent, Done, Event, Fp, I, Sid};
use crate::engine::{ObjectPtr, PlayerSide};
use crate::entity::cursor::{At, Cursor, CursorOptions, Slot};
use crate::math::{Vec2, is_zero, norm};

#[derive(Clone)]
pub(crate) struct Preview {
    pub cursor: Cursor,
    pub position: Vec2,
    pub disappeared: bool,
    completion: Option<(ActionRef, Done)>,
    ending: bool,
}
impl B {
    /// PreviewCursor.Init 2C04948. Both shipped previews move at 8, run once and recycle after .5
    /// (win #3553, wave #544790). Their height and facing only affect rendering.
    pub(crate) fn create_preview(&mut self, s: Sid, a: &ActionRef, done: Option<Done>) -> bool {
        let Some(route) = self.action_route(a) else {
            return false;
        };
        self.spawn_preview(s, route, done.map(|finish| (a.clone(), finish)), None);
        true
    }
    pub(crate) fn spawn_preview(
        &mut self,
        s: Sid,
        route: crate::stage::route::RouteRef,
        completion: Option<(ActionRef, Done)>,
        from: Option<crate::stage::GridPosition>,
    ) {
        let old = from.map(|p| self.routes_mut().set_start(&route, p));
        let id = self.allocate(PlayerSide::Default, None);
        self.record(Event::Allocate {
            uid: self.instance_uid(id),
        });
        let data = &self.stage().routes.get(&route).data;
        let position = data.start.center();
        let mut cursor = Cursor::new(
            self.stage(),
            Self::direction_cursor(),
            route.clone(),
            (0., 0.),
            CursorOptions {
                moves_only: true,
                always: false,
            },
            position,
            0,
        );
        cursor.snapshot = self.scheduler(s).snapshot;
        cursor.node_centers |= !data.checkpoints.iter().any(|p| !is_zero(p.reach_offset));
        self.place_preview(
            id,
            Preview {
                cursor,
                position,
                disappeared: false,
                completion,
                ending: false,
            },
        );
        self.reset_cursor(At {
            id,
            slot: Slot::Main,
        });
        self.born(id, |_, _| {});
        self.emit(BattleEvent::PreviewCreated, id, Arg::Nothing);
        // 335EA58: synchronous listeners still see the temporary start.
        if let Some(old) = old {
            self.routes_mut().set_start(&route, old);
            let data = self.stage().routes.get(&route).data.clone();
            self.preview_mut(id).cursor.data = data;
        }
    }
    /// 2C04CB4–2C05170. Reaching the destination starts a pool wait, not a queue wait.
    pub(in crate::engine) fn tick_preview(&mut self, id: I, dt: Fp) {
        if self.route_preview(id).ending {
            return;
        }
        let at = At {
            id,
            slot: Slot::Main,
        };
        self.tick_cursor(at, dt, true);
        if self.is_at_exit(at) {
            self.preview_mut(id).ending = true;
            let object = ObjectPtr::new(self, id);
            let host = self.running_game().pool_host;
            self.invoke_async_fixed_seconds(
                Some(host),
                move |b| {
                    let Some(id) = object.lock(b) else {
                        return;
                    };
                    if let Some((action, done)) = b.preview_mut(id).completion.take() {
                        done(b, action);
                    }
                    b.recycle_preview(id);
                },
                0.5,
            );
            return;
        }
        let step = 8. * dt.as_float();
        let (x, y) = self.route_preview(id).position;
        let (u, v) = self.next_target(at);
        let diff = (u - x, v - y);
        // 2C05060–6C passes the target itself to SetPosition, not the normalized direction.
        if diff.0 * diff.0 + diff.1 * diff.1 <= step * step {
            self.preview_mut(id).position = (u, v);
            return;
        }
        let direction = self.next_direction(at);
        if !is_zero(direction) {
            let (dx, dy) = norm(direction);
            // 2C050B0: direction may have entered an AppearAtPos checkpoint.
            let preview = self.preview_mut(id);
            let (x, y) = preview.position;
            preview.position = (x + (dx * 8.) * dt.as_float(), y + (dy * 8.) * dt.as_float());
        }
    }
}
