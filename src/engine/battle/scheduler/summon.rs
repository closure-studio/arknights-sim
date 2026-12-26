//! Direct scheduler spawns. The overload determines the gate, lists, and callbacks, not the presence of a host.
use super::{B, Fp, I, Options, Pick, Routine, Sid, Step};
use crate::engine::{BoardRef, wait_for_fixed_seconds_fp};
use crate::entity::{
    AbilityBuff, BuffData,
    cursor::{At, Slot},
};
use crate::math::Vec2;
use crate::stage::{
    GridPosition as Grid,
    map::MotionMode,
    route::{CheckpointData, RouteData, RouteRef},
};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct RouteSpawn {
    pub harmless: bool,
    pub always_killed: bool,
    pub managed: bool,
    pub dont_block_wave: bool,
    pub summon: bool,
    pub disable_color: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct Grant {
    pub data: Arc<BuffData>,
    pub board: Option<BoardRef>,
}
impl Grant {
    fn apply(&self, b: &mut B, id: I, needs_board: bool) {
        if let Some(board) = &self.board {
            b.new_buff_from_boards(id, None, &self.data, board, None, None);
        } else if !needs_board {
            b.new_buff(
                id,
                None,
                &AbilityBuff {
                    data: self.data.clone(),
                    board: Arc::default(),
                },
                None,
            );
        }
    }
}

pub(crate) struct RuntimeSpawn {
    pub host: Option<I>,
    pub start: Grid,
    pub end: Grid,
    pub mode: MotionMode,
    pub wait: f32,
    pub offset: f32,
    pub avoid_highland: bool,
    pub custom: Option<Vec<CheckpointData>>,
    pub grant: Option<Grant>,
    pub spawn: RouteSpawn,
}

pub(crate) struct FixedSpawn {
    pub host: I,
    pub mode: MotionMode,
    pub harmless: bool,
    pub always_killed: bool,
    pub offset: f32,
    pub angles: (f32, f32),
    pub count: i32,
}

pub(crate) struct Npc<'a> {
    pub alias: Option<&'a str>,
    pub start: Grid,
    pub end: Grid,
    pub mode: MotionMode,
    pub harmless: bool,
    pub always_killed: bool,
    pub random_offset: bool,
}

impl B {
    /// 2A33C08 rotates Vector3.left about forward, then normalizes the projection.
    pub(crate) fn spawn_fixed(&mut self, s: Sid, key: &str, p: FixedSpawn) {
        let (start, end) = p.angles;
        let stride = (end - start) / (p.count - 1) as f32;
        for i in 0..p.count {
            let (z, w) = ((start + stride * i as f32).to_radians() * 0.5).sin_cos();
            let direction = crate::math::norm((2. * z * z - 1., -2. * w * z));
            let serial = self.next_serial(s);
            let offset = self.map_random().vector2((p.offset, p.offset));
            let mut data = RouteData::new(
                p.mode,
                self.root_tile(p.host),
                self.cursor(At {
                    id: p.host,
                    slot: Slot::Main,
                })
                .data
                .end,
            );
            data.spawn_offset = offset;
            let route = self.runtime_route(serial, data);
            let options = Options {
                serial,
                summon: true,
                always_killed: p.always_killed,
                ..Default::default()
            };
            let Some(id) = self.spawn_enemy(s, key, Some(route), p.harmless, options) else {
                continue;
            };
            if !self.unit(id).class.fixed_direction() {
                continue;
            }
            self.unit_mut(id)
                .own
                .add(crate::parts::unit::followers::Direction(direction));
            self.set_position(id, self.enemy(p.host).map_position());
        }
    }
    /// 2A341C8: the dialog or preview supplies the database binding, not a second level reference.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "T14 dialog and AVG at 2DEB490 and 2E27454")
    )]
    pub(crate) fn spawn_npc(
        &mut self,
        s: Sid,
        key: &str,
        p: Npc<'_>,
        lookup: impl FnOnce(
            &str,
            i32,
        ) -> Option<(
            crate::stage::enemy::EnemyEntry,
            crate::stage::squad::EnemySpec,
        )>,
    ) -> Option<I> {
        if !self.scheduler(s).allow_summon {
            return None;
        }
        let serial = self.next_serial(s);
        let mut data = RouteData::new(p.mode, p.start, p.end);
        data.every_checkpoint = true;
        if p.random_offset {
            data.spawn_random_range = self.random_imp().vector2((0.5, 0.5));
        }
        data.move_and_wait(f32::from_bits(0x4f000000));
        let route = self.runtime_route(serial, data);
        let alias = p.alias.filter(|k| !k.is_empty()).unwrap_or(key);
        if self.scheduler(s).enemy(alias).is_none() {
            let (entry, spec) = lookup(key, 0)?;
            let mut item = self.enemy_item(self.scheduler(s).enemies.len(), entry, spec);
            item.entry.level_key = alias.into();
            self.scheduler_mut(s).enemies.push(item);
        }
        let options = Options {
            serial,
            summon: true,
            always_killed: p.always_killed,
            ..Default::default()
        };
        self.spawn_enemy(s, alias, Some(route), p.harmless, options)
    }
    fn spawn_direct(
        &mut self,
        s: Sid,
        key: &str,
        route: RouteRef,
        serial: u32,
        p: &RouteSpawn,
    ) -> Option<I> {
        let options = Options {
            serial,
            summon: p.summon,
            always_killed: p.always_killed,
            disable_born_tween_color: p.disable_color,
            ..Options::default()
        };
        let id = self.spawn_enemy(s, key, Some(route), p.harmless, options)?;
        if p.managed {
            self.list_enemy(s, id, !p.dont_block_wave);
        }
        Some(id)
    }
    /// 2A2FC6C.
    pub(crate) fn spawn_with_route(
        &mut self,
        s: Sid,
        key: &str,
        route: RouteRef,
        p: &RouteSpawn,
    ) -> Option<I> {
        let serial = self.next_serial(s);
        self.spawn_direct(s, key, route, serial, p)
    }
    /// 2A33050, 2A331FC and 2A2FA48. The misleadingly named second one picks sequentially.
    pub(crate) fn spawn_branch_route(
        &mut self,
        s: Sid,
        key: &str,
        index: i32,
        pick: Pick,
        replace: Option<&str>,
        p: &RouteSpawn,
    ) -> Option<I> {
        let picked = match pick {
            Pick::Next(true) if !self.scheduler(s).allow_summon => return None,
            Pick::Next(_) => self.branch_route(s, key, index),
            Pick::Random(_) => self
                .pick_phase(s, key, Pick::Random(false))
                .and_then(|phase| self.extra_route(phase.actions.get(index as usize)?)),
        };
        let Some((route, original)) = picked else {
            if matches!(pick, Pick::Next(false)) {
                self.spawn_error(key);
            }
            return None;
        };
        self.spawn_with_route(
            s,
            replace.filter(|k| !k.is_empty()).unwrap_or(&original),
            route,
            p,
        )
    }
    /// 2A329F0 keeps the first successful births on a later failure. All share one serial.
    pub(crate) fn spawn_branch_phase(
        &mut self,
        s: Sid,
        key: &str,
        replace: Option<&str>,
        p: &RouteSpawn,
    ) -> Option<Vec<I>> {
        let phase = self.pick_phase(s, key, Pick::Next(true))?;
        if phase.actions.is_empty() {
            return None;
        }
        let routes: Vec<_> = phase
            .actions
            .iter()
            .filter_map(|a| self.extra_route(a))
            .collect();
        let serial = self.next_serial(s);
        routes
            .into_iter()
            .map(|(route, original)| {
                self.spawn_direct(
                    s,
                    replace.filter(|k| !k.is_empty()).unwrap_or(&original),
                    route,
                    serial,
                    p,
                )
            })
            .collect()
    }
    /// 2A33420: even a null host uses the final list only.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "T14 Lhship and Prts route managers at 2920620 and 2933684"
        )
    )]
    pub(crate) fn spawn_with_host_route(
        &mut self,
        s: Sid,
        key: &str,
        route: RouteRef,
        host: Option<I>,
        p: &RouteSpawn,
        grant: Option<&Grant>,
    ) -> Option<I> {
        let options = Options {
            serial: self.next_serial(s),
            summon: true,
            always_killed: p.always_killed,
            ..Options::default()
        };
        let id = self.spawn_enemy(s, key, Some(route), p.harmless, options)?;
        if let Some(host) = host {
            let [x, y, _] = self.root_position(host);
            self.set_position(id, (x, y));
            self.enemy_mut(id).host_uid = self.instance_uid(host);
        }
        if p.managed {
            self.list_enemy(s, id, false);
        }
        if let Some(grant) = grant {
            grant.apply(self, id, false);
        }
        self.mode.clone().on_summoned_enemy_spawned(self, host, id);
        Some(id)
    }
    /// 2A32034: spend the serial and the map draw before the inner summon gate.
    pub(crate) fn spawn_runtime(&mut self, s: Sid, key: &str, p: RuntimeSpawn) -> Option<I> {
        let serial = self.next_serial(s);
        let mut data = RouteData::new(p.mode, p.start, p.end);
        let (x, y) = self.map_random().vector2((p.offset, p.offset));
        let (a, b) = p.start.center();
        let tile = Grid::from_vector_position(a + x, b + y);
        if !p.avoid_highland || (self.on_map(tile) && !self.tile(tile).highland) {
            data.spawn_offset = (x, y);
        }
        data.every_checkpoint = true;
        if let Some(points) = p.custom {
            data.checkpoints = points;
        } else {
            data.move_and_wait(p.wait);
        }
        self.runtime_enemy(s, key, (serial, data), p.host, &p.spawn, p.grant.as_ref())
    }
    /// 2A337BC has its own checkpoint array and no offset draw or registration.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "T14 LevelScriptNodes.SummonEnemyWithRuntimeRoute at 2E0F1B0"
        )
    )]
    pub(crate) fn spawn_array(
        &mut self,
        s: Sid,
        key: &str,
        host: Option<I>,
        data: RouteData,
        p: &RouteSpawn,
        grant: Option<&Grant>,
    ) {
        let serial = self.next_serial(s);
        let spawn = RouteSpawn {
            harmless: p.harmless,
            always_killed: p.always_killed,
            summon: true,
            ..RouteSpawn::default()
        };
        self.runtime_enemy(s, key, (serial, data), host, &spawn, grant);
    }
    fn runtime_enemy(
        &mut self,
        s: Sid,
        key: &str,
        (serial, data): (u32, RouteData),
        host: Option<I>,
        p: &RouteSpawn,
        grant: Option<&Grant>,
    ) -> Option<I> {
        let route = self.runtime_route(serial, data);
        let options = Options {
            serial,
            summon: p.summon,
            always_killed: p.always_killed,
            ..Options::default()
        };
        let id = self.spawn_enemy(s, key, Some(route), p.harmless, options)?;
        if let Some(host) = host {
            self.enemy_mut(id).host_uid = self.instance_uid(host);
        }
        if p.managed {
            self.list_enemy(s, id, false);
        }
        if let Some(grant) = grant {
            grant.apply(self, id, true);
        }
        self.mode.clone().on_summoned_enemy_spawned(self, host, id);
        Some(id)
    }
}

pub(crate) type Spawned = crate::engine::tween::Callback<I>;
#[derive(Clone)]
pub(crate) enum Path {
    Parameters {
        mask: u8,
    },
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "GameCity and FollowMyRoute pass the parameter record at 3056168 and 32AEDC8"
        )
    )]
    Follow {
        mask: u8,
        skip: bool,
        index: Option<usize>,
        callback: Option<Spawned>,
    },
    Runtime {
        mode: MotionMode,
        start: Grid,
        end: Grid,
        wait: f32,
    },
}
#[derive(Clone)]
pub(crate) struct Delayed {
    pub key: Arc<str>,
    pub host: I,
    pub path: Path,
    pub position: Vec2,
    pub offset: Option<Fp>,
    pub delay: Fp,
    pub stop_on_death: bool,
    pub harmless: bool,
    pub managed: bool,
    pub dont_block_wave: bool,
    pub grant: Option<Grant>,
}

/// First push captures the naked host, UID and origin, not a weak reference to be locked on every wake.
pub(crate) fn delayed(s: Sid, p: Delayed) -> Routine {
    let mut uid = None;
    let mut origin = None;
    Routine::new(move |b| {
        let host = p.host;
        let Some(saved) = uid else {
            if !b.scheduler(s).allow_summon {
                return Step::Done;
            }
            uid = Some(b.instance_uid(host));
            if !matches!(p.path, Path::Runtime { .. }) {
                let c = b.cursor(At {
                    id: host,
                    slot: Slot::Main,
                });
                let index = match p.path {
                    Path::Follow { index: Some(i), .. } => i,
                    _ => c.index,
                };
                origin = Some((c.route.clone(), index, b.enemy(host).motion()));
            }
            b.mode.clone().on_spawn_summoned_enemy(b);
            return Step::Child(wait_for_fixed_seconds_fp(p.delay));
        };
        let stopped = |b: &B| p.stop_on_death && (b.instance_uid(host) != saved || !b.alive(host));
        // 2A3D95C: a lost host stops silently; the gate is checked only after generating the route.
        if origin.is_none() {
            if stopped(b) {
                return Step::Done;
            }
        } else if !b.scheduler(s).allow_summon || stopped(b) {
            b.mode.clone().on_spawn_summoned_enemy_finished(b);
            return Step::Done;
        }
        let serial = b.next_serial(s);
        let route = match p.path {
            Path::Runtime {
                mode,
                start,
                end,
                wait,
            } => {
                let mut data = RouteData::new(mode, start, end);
                data.every_checkpoint = true;
                data.move_and_wait(wait);
                b.runtime_route(serial, data)
            }
            // 2A3CCC8 tests the captured mode, 2A3E1CC the current one. Only the former can reuse the handle.
            Path::Parameters { mask } | Path::Follow { mask, .. } => {
                let (route, _, mode) = origin.as_ref().unwrap();
                let parameters = matches!(p.path, Path::Parameters { .. });
                let mode = if parameters {
                    *mode
                } else {
                    b.enemy(host).motion()
                };
                let skip = matches!(p.path, Path::Follow { skip: true, .. });
                if parameters && mode.bit() & mask != 0 {
                    route.clone()
                } else {
                    let old = &b.stage().routes.get(route).data;
                    let mut data = if parameters {
                        let mut data = RouteData::new(mode, old.start, old.end);
                        data.checkpoints.clone_from(&old.checkpoints);
                        data
                    } else {
                        (**old).clone()
                    };
                    if skip || mode.bit() & mask == 0 {
                        data.mode = if mode == MotionMode::Walk {
                            MotionMode::Fly
                        } else {
                            MotionMode::Walk
                        };
                        data.spawn_offset = (0., 0.);
                        data.every_checkpoint = !skip;
                        if skip {
                            data.checkpoints.clear();
                        }
                    }
                    b.runtime_route(serial, data)
                }
            }
        };
        let options = Options {
            serial,
            summon: true,
            dont_count: true,
            ..Options::default()
        };
        let Some(id) = b.spawn_enemy(s, &p.key, Some(route), p.harmless, options) else {
            return Step::Done;
        };
        let mut position = p.position;
        if let Some((_, index, _)) = &origin {
            // AssignHostRouteProgress 297A08C writes only m_cursor, even when checkpoints were removed.
            b.cursor_mut(b.move_cursor(id)).index = *index;
            if let Some(bound) = p.offset {
                let mut draw =
                    |v| (Fp::from_float(v) + b.random_imp().range_fp(-bound, bound)).as_float();
                let (x, y) = (draw(position.0), draw(position.1));
                let current = &b.cursor(b.move_cursor(id)).route;
                if b.route_leads(current, Grid::from_vector_position(x, y)) {
                    position = (x, y);
                }
            }
        }
        b.enemy_mut(id).host_uid = saved;
        if p.managed {
            b.list_enemy(s, id, !p.dont_block_wave);
        }
        if origin.is_some() {
            b.set_position(id, position);
            b.init_enemy_face(id);
        }
        if let Some(grant) = &p.grant {
            grant.apply(b, id, true);
        }
        if let Path::Follow {
            callback: Some(f), ..
        } = &p.path
        {
            f(b, id);
        }
        b.mode.clone().on_summoned_enemy_spawned(b, Some(host), id);
        b.mode.clone().on_spawn_summoned_enemy_finished(b);
        Step::Done
    })
}
