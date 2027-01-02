//! DurbusAbility: carry validated passengers and optionally transfer the host's route.
use super::{Abilities, Class, Data, Row, passive::Passive};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{
    BattleController as B, EnemyState, Flag, Fp, InstanceId, ObjectPtr, Reason, Routine, Validator,
    wait_for_fixed_seconds,
};
use crate::entity::cursor::{At, Slot};
use crate::entity::{AbilityRef, Assignment, States, TargetSource};
use crate::read::{Result, Unused};
use std::sync::Arc;

type Effect = (Arc<crate::parts::effect::Index>, Arc<str>);

#[derive(Debug)]
struct Bus {
    validator: Validator,
    modes: Vec<i32>,
    carry: BuffList,
    board_effect: Option<Effect>,
    release: Arc<Release>,
}

#[derive(Debug)]
struct Release {
    effects: Vec<Effect>,
    empty: Option<Effect>,
    release_effect: Option<Effect>,
    buffs: BuffList,
    branch_route: bool,
    ignore_host: bool,
    host_route: bool,
    center_before_route: bool,
    center: bool,
    bound: f32,
    delay: f32,
}

#[derive(Clone)]
struct Passengers {
    release: Arc<Release>,
    limit: usize,
    aboard: Vec<ObjectPtr>,
    marked: Vec<ObjectPtr>,
    search: bool,
    first_tick_done: bool,
    effect_index: Option<usize>,
    effect: Option<crate::parts::effect::Effect>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    r.flags(
        Abilities,
        &[
            ("_killPassengersOnDetach", 0),
            ("_passengerToNearestEndPoint", 0),
            ("_assignPassengerCountToBb", 0),
            ("_passengerAsCarryBuffSource", 0),
            ("_excludeBossEnemy", 0),
        ],
    );
    r.ignore(Unused::Native, &["_finishPassengersWithNoReasonOnDetach"]);
    r.ignore(Unused::Battle, &["_disablePassengerAppearColor"]);
    let mut effects = Vec::new();
    for key in r.words("_passengerEffects")? {
        effects.push((r.unit_effect("_passengerEffects", &key)?, key.into()));
    }
    let buffs = r.buffs("_buffsToReleasedPassenger")?;
    let modes = if r.truth("_onlySearchPassengerInSpecifiedMode")? {
        let extra = r.numbers("_extraModeIndex")?;
        if extra.is_empty() {
            vec![r.whole("_modeIndex")?]
        } else {
            r.ignore(Unused::Native, &["_modeIndex"]);
            extra
        }
    } else {
        r.ignore(Unused::Native, &["_modeIndex", "_extraModeIndex"]);
        vec![]
    };
    let validator = r
        .validator("_targetValidator")?
        .ok_or_else(|| r.reject("_targetValidator", Data("require a passenger validator")))?;
    let passive = r.buffs("_passiveBuffs")?;
    r.passive(passive);
    let carry = r.buffs("_buffsWhenCarryPassenger")?;
    let mut effect = |name| -> Result<Option<Effect>> {
        let Some(key) = r.word(name)? else {
            return Ok(None);
        };
        Ok(Some((r.unit_effect(name, &key)?, key.into())))
    };
    let board_effect = effect("_effectWhenAddPassenger");
    let release_effect = effect("_effectOnPassengerWhenRelease");
    Ok(Arc::new(Bus {
        validator,
        modes,
        carry,
        board_effect: board_effect?,
        release: Arc::new(Release {
            effects,
            empty: effect("_noPassengerEffect")?,
            release_effect: release_effect?,
            buffs,
            branch_route: r.truth("_passengerUseBranchRoute")?,
            ignore_host: r.truth("_ignoreHost")?,
            host_route: r.truth("_useHostRoute")?,
            center_before_route: r.truth("_setToHostPosBeforeReassignRoute")?,
            center: r.truth("_appearOnTileCenter")?,
            bound: r.real("_randomOffsetBound")?,
            delay: r.real("_delayToReleasePassengers")?,
        }),
    }))
}

fn passengers<'a>(b: &'a B, a: &AbilityRef) -> &'a Passengers {
    b.ability(a).own.get()
}
fn aboard<'a>(b: &'a mut B, a: &AbilityRef) -> &'a mut Vec<ObjectPtr> {
    &mut b.ability_mut(a).own.get_mut::<Passengers>().aboard
}

impl AbilityClass for Bus {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Passengers {
            release: self.release.clone(),
            limit: 0,
            aboard: Vec::new(),
            marked: Vec::new(),
            search: true, // 308A1F0
            first_tick_done: false,
            effect_index: None,
            effect: None,
        });
    }
    fn target_source(&self, _: &B, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    // 308A308 / 308A3F4: one fixed update each.
    fn wait_predelay(&self, _: &mut B, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn wait_postdelay(&self, _: &mut B, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        b.common_set_ability_data(a, id, data);
        let n = b
            .board(Some(&b.ability(a).board))
            .int("max_cnt")
            .unwrap_or(0);
        b.ability_mut(a).own.get_mut::<Passengers>().limit = n.max(0) as usize;
    }
    // 3088290–8430: before even the passive grants of DoAttach.
    fn attach(&self, b: &mut B, a: &AbilityRef, id: InstanceId, dummy: bool) {
        let state = b.ability_mut(a).own.get_mut::<Passengers>();
        state.aboard.clear();
        state.marked.clear();
        state.effect = None;
        state.effect_index = None;
        b.set_validator(a, &self.validator);
        b.common_attach(a, id, dummy);
    }
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.release.run(b, a, false, DropOff::default());
        b.standard_detached(a);
    }
    fn tick_ability(&self, b: &mut B, a: &AbilityRef, dt: Fp) {
        b.standard_tick(a, dt);
        let Some(host) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) else {
            return;
        };
        // 3089BAC: first tick precedes the host and search gates.
        if !passengers(b, a).first_tick_done {
            b.ability_mut(a).own.get_mut::<Passengers>().first_tick_done = true;
            self.release.refresh(b, a, host);
        }
        let u = b.unit(host);
        // 3089FBC–A064: ignoring the host bypasses only the abnormal-state gates.
        if !self.release.ignore_host
            && !u.disappeared
            && (u.machine.current() == EnemyState::Unbalance as i32
                || u.stunned()
                || u.has(Flag::Frozen)
                || u.has(Flag::Levitate)
                || u.attributes.flags.combo(1, false)
                || u.attributes.flags.combo(4, false))
        {
            return;
        }
        if !passengers(b, a).search {
            return;
        }
        // 30871EC / 3087430: mode gating precedes even removal of dead passengers.
        if !self.modes.is_empty() && !self.modes.contains(&(u.mode_index() as i32)) {
            return;
        }
        let limit = passengers(b, a).limit;
        let mut changed = false;
        for i in (0..passengers(b, a).aboard.len()).rev() {
            if !passengers(b, a).aboard[i]
                .lock(b)
                .is_some_and(|id| b.alive(id))
            {
                aboard(b, a).remove(i);
                changed = true;
            }
        }
        if passengers(b, a).aboard.len() >= limit || !b.standard_targets(a, false) {
            if changed {
                self.release.refresh(b, a, host);
            }
            return;
        }
        for ptr in b.ability(a).cast.targets.clone() {
            if passengers(b, a).aboard.len() >= limit {
                break;
            }
            let Some(id) = ptr.lock(b) else { continue };
            // 3087548–759C, 27C0628: check switching out before changing either unit.
            if !b.validator_takes(&self.validator, a, id, false)
                || passengers(b, a).aboard.contains(&ptr)
                || b.unit(id).disappeared
                || !b.lets_out(
                    id,
                    b.unit(id).machine.current(),
                    EnemyState::Disappear as i32,
                )
            {
                continue;
            }
            changed = true;
            aboard(b, a).push(ptr);
            b.set_disappeared(id, true);
            if let Some((index, key)) = &self.board_effect {
                index.create(b, key, Some(id), None, false);
            }
            for buff in self.carry.iter() {
                b.give_ability_buff(a, host, buff);
            }
        }
        if !b.alive(host) {
            self.release.run(b, a, true, DropOff::default());
        } else if changed {
            self.release.refresh(b, a, host);
        }
    }
}

#[derive(Default)]
struct DropOff {
    last: bool,
    marked: bool,
    at: Option<crate::math::Vec2>,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::parts) enum PassengerAction {
    Release {
        last: bool,
        marked: bool,
        trace: bool,
    },
    Check,
    Mark,
    Search(bool),
    Kill(bool),
}

impl PassengerAction {
    pub(in crate::parts) fn run(
        self,
        b: &mut B,
        a: &AbilityRef,
        projectile: Option<InstanceId>,
    ) -> bool {
        let Some(state) = b.ability_mut(a).own.find_mut::<Passengers>() else {
            return false;
        };
        match self {
            // 32FE870–928: a missing projectile fails, a missing cached point does not.
            Self::Release {
                last,
                marked,
                trace,
            } => {
                let release = state.release.clone();
                let at = if trace {
                    let Some(id) = projectile else { return false };
                    b.shot(id).trace_at
                } else {
                    None
                };
                return release.run(b, a, true, DropOff { last, marked, at });
            }
            // 3089058 / 308917C / 3089240: neither check nor mark locks the pointers.
            Self::Check => return !state.aboard.is_empty(),
            Self::Mark => state.marked.clone_from(&state.aboard),
            Self::Search(on) => state.search = on,
            Self::Kill(false) => (),
            // 3088E48–9030: a miss does not change the node's success.
            Self::Kill(true) => {
                for i in (0..state.aboard.len()).rev() {
                    let Some(id) = passengers(b, a).aboard[i]
                        .lock(b)
                        .filter(|&id| b.is_enemy(id) && b.unit(id).disappeared)
                    else {
                        continue;
                    };
                    aboard(b, a).remove(i);
                    b.suicide(id, true, true);
                    if let Some(owner) = b.ability(a).owner.lock(b) {
                        passengers(b, a).release.clone().refresh(b, a, owner);
                    }
                    break;
                }
            }
        }
        true
    }
}

impl Release {
    // 3086E1C / 308701C: zero refreshes even the same effect. Dropping its key ends visual ownership.
    fn refresh(&self, b: &mut B, a: &AbilityRef, host: InstanceId) {
        if self.effects.is_empty() {
            return;
        }
        let state = b.ability_mut(a).own.get_mut::<Passengers>();
        let next = state.aboard.len().checked_sub(1);
        if next.is_some() && state.effect_index == next {
            return;
        }
        if state.effect.take().is_some() {
            state.effect_index = None;
        }
        let selected = match next {
            Some(i) => self.effects.get(i),
            None => self.empty.as_ref(),
        };
        if let Some((index, key)) = selected {
            state.effect_index = next;
            let effect = index.create(b, key, Some(host), Some(host), false);
            b.ability_mut(a).own.get_mut::<Passengers>().effect = effect;
        }
    }

    // 3087C50–80E4 / 3088BA4: only ReleaseAll requires a host or copies its route.
    fn run(&self, b: &mut B, a: &AbilityRef, immediately: bool, drop: DropOff) -> bool {
        let Some(host) = b.ability(a).owner.lock(b) else {
            return !drop.last;
        };
        let enemy_host = b.is_enemy(host);
        if !drop.last && !enemy_host && (!self.ignore_host || self.host_route) {
            return true;
        }
        let route = (!drop.last && self.host_route).then(|| {
            let cursor = b.cursor(b.main_cursor(host));
            (cursor.route.clone(), cursor.index)
        });
        for ptr in passengers(b, a).aboard.clone().into_iter().rev() {
            let Some(id) = ptr
                .lock(b)
                .filter(|&id| b.is_enemy(id) && b.unit(id).disappeared)
            else {
                continue;
            };
            // 3087E50 / 30880A4 / 3088DD8: skip unmarked entries, don't consume marks.
            if drop.marked && !passengers(b, a).marked.contains(&ptr) {
                continue;
            }
            let center = b.root_tile(host).filter(|_| enemy_host).map(|g| g.center());
            if let Some((route, index)) = &route {
                if let Some(at) = center.filter(|_| self.center_before_route) {
                    b.set_position(id, at);
                }
                b.reassign_route(id, route.clone(), *index);
            }
            // 3088864–8914: the explicit point still takes both random offsets off center.
            let mut pos = drop.at.unwrap_or_else(|| {
                center
                    .filter(|_| self.center)
                    .unwrap_or_else(|| b.ability_position(host))
            });
            if !self.center {
                // 3088978 / 3088A50: even a zero bound consumes both draws.
                pos.0 += b.random_imp().range_float(-self.bound, self.bound);
                pos.1 += b.random_imp().range_float(-self.bound, self.bound);
            }
            let ability = a.clone();
            let effect = self.release_effect.clone();
            let branch = self.branch_route;
            let buffs = self.buffs.clone();
            let finish = move |b: &mut B| {
                let a = ability;
                let Some(id) = ptr.lock(b) else { return };
                // 3089874–9954: resolve at release, before moving the passenger.
                if branch {
                    let board = b.board(Some(&b.ability(&a).board));
                    let key = board.text("branch_id").unwrap_or_default().to_owned();
                    let index = board.int("action_index").unwrap_or_default();
                    if let Some((route, _)) = b.branch_route(b.current_sid(), &key, index) {
                        let data = (*b.stage().routes.get(&route).data).clone();
                        let route = b.generate_route(data);
                        b.reassign_route(id, route, 0);
                    }
                }
                // 308998C / 2B835E8: ClearTraceIfExist must not allocate a cursor.
                let trace = At {
                    id,
                    slot: Slot::Trace,
                };
                if b.has_cursor(trace) {
                    b.cursor_mut(trace).marked = true;
                }
                b.set_position(id, pos);
                b.set_disappeared(id, false);
                aboard(b, &a).retain(|p| *p != ptr);
                // 30899FC–9AC8: owner, ability and its board, after removing the pointer.
                for buff in buffs.iter() {
                    b.give_ability_buff(&a, id, buff);
                }
                if let Some((index, key)) = effect {
                    index.create(b, &key, Some(id), None, false);
                }
            };
            if self.delay <= 0.
                || immediately
                || b.unit(host).finish_reason == Some(Reason::ReachExit)
            {
                finish(b);
            } else {
                // 3088B78: the callback outlives the host.
                b.invoke_async_fixed_seconds(None, finish, self.delay);
            }
            if drop.last {
                self.refresh(b, a, host);
                return true;
            }
        }
        if drop.last {
            return false;
        }
        self.refresh(b, a, host);
        true
    }
}

#[cfg(test)]
pub(in crate::parts) fn cannon(
    b: &mut B,
    owner: InstanceId,
    id: InstanceId,
    shipped: &crate::stage::prefab::shipped::Shipped,
) -> AbilityRef {
    use crate::engine::{BlackboardValue as V, RangeOptions};
    use crate::stage::AssetKind::Token;
    let mut spec = shipped
        .ability(Token, "trap_196_cnnon", "DurbusAbility")
        .unwrap();
    b.unit_mut(owner).searches = Arc::new(spec.searches);
    b.set_up_searches(owner);
    spec.specs.last_mut().unwrap().active = true;
    let a = b.make_abilities(owner, &spec.specs).pop().unwrap();
    let board = [
        ("max_cnt".into(), V::Number(1.)),
        ("branch_id".into(), V::String("route_1".into())),
    ]
    .into_iter()
    .collect();
    b.give_ability(
        &a,
        owner,
        &Assignment {
            family: crate::entity::Family::General,
            signal: None,
            range: RangeOptions {
                id: None,
                radius: 1.,
            },
            board: Arc::new(board),
        },
    );
    b.attach_ability(&a, owner, false);
    let ptr = ObjectPtr::new(b, id);
    aboard(b, &a).push(ptr);
    b.set_disappeared(id, true);
    a
}

#[test]
fn b4_cnnon_mark_replaces_the_snapshot_without_locking() {
    use crate::engine::{Buff, action::BUFF, edited_neighbours};
    use crate::stage::prefab::shipped::{Shipped, scheduler_nodes};
    let mut list = Vec::new();
    let (mut b, owner, _) = edited_neighbours(|run| {
        list = scheduler_nodes(
            &[("DurBusAbilityCheckPassengers", "cnnon_t[mark_passenger]")],
            run,
        );
    });
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let a = cannon(&mut b, owner, id, &Shipped::open());
    let mut s = b.snapshot();
    s.buff = b
        .add_buff(
            owner,
            None,
            Buff {
                key: "test".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    let board = b.global_board(0);
    for pointers in [vec![ObjectPtr::new(&b, id), ObjectPtr::NULL], vec![]] {
        *aboard(&mut b, &a) = pointers.clone();
        assert!(b.run_actions(&list[0], Some(&board), BUFF, &mut s));
        assert_eq!(passengers(&b, &a).marked, pointers);
    }
}

#[test]
fn b4_cnnon_releases_from_a_non_enemy_with_a_fresh_route_and_buffs() {
    use crate::engine::{By, edited_neighbours};
    use crate::read::{Field, Log};
    use crate::stage::{
        AssetKind::Token,
        prefab::shipped::Shipped,
        schedule::{Fragment, read_action},
    };
    use serde_json::json;
    let file = std::path::Path::new("data/gamedata/levels/activities/act39side/level_act39side_02.json");
    let log = Log::default();
    let level = log.json(file).unwrap();
    let raw = &level["branches"]["route_1"]["phases"][0]["actions"][0];
    let action = read_action(Field::root(&log, file, raw)).unwrap();
    let (base, owner, _) = edited_neighbours(|run| {
        run.templates.insert("empty".into(), Default::default());
        run.stage.routes.extra = vec![run.stage.routes.level[1].clone()];
        run.stage.branches.insert(
            "route_1".into(),
            vec![Fragment {
                pre_delay: 0.,
                actions: vec![action],
            }],
        );
    });
    let id = base.enemies().find(|&(id, _)| base.alive(id)).unwrap().0;
    for (field, value) in [
        ("", json!(null)),
        ("_ignoreHost", json!(0)),
        ("_passengerUseBranchRoute", json!(0)),
        ("_buffsToReleasedPassenger", json!([])),
    ] {
        let mut shipped = Shipped::open();
        if !field.is_empty() {
            shipped.set(Token, "trap_196_cnnon", ("DurbusAbility", field), value);
        }
        let mut b = base.clone();
        let a = cannon(&mut b, owner, id, &shipped);
        let at = b.main_cursor(id);
        let old = b.cursor(at).route.clone();
        b.detach_ability(&a);
        let released = field != "_ignoreHost";
        assert_eq!(!b.unit(id).disappeared, released);
        assert_eq!(
            b.cursor(at).route != old,
            released && field != "_passengerUseBranchRoute"
        );
        let granted = b
            .enabled_buffs(id, "cnnon_projectile_arrive", By::Only(Some(owner)))
            .next();
        assert_eq!(
            granted.is_some(),
            released && field != "_buffsToReleasedPassenger"
        );
        if let Some(buff) = granted {
            assert_eq!(b.buff_ability(buff).unwrap().lock(&b), Some(&a));
        }
    }
}

#[test]
fn b1_ymtro_refreshes_count_and_preserves_the_passenger_route() {
    use crate::engine::{BlackboardValue, RangeOptions, edited_neighbours, scheduler::MAIN};
    use crate::entity::Family;
    use crate::stage::{AssetKind::Enemy, prefab::shipped::Shipped};
    let mut shipped = Shipped::open();
    let key = "enemy_1302_ymtro";
    let class = "DurbusAbility";
    for inherit in [false, true] {
        if inherit {
            shipped.set(Enemy, key, (class, "_useHostRoute"), serde_json::json!(1));
        }
        let mut spec = shipped.ability(Enemy, key, class).unwrap();
        let (mut b, _, _) = edited_neighbours(|_| {});
        let host = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
        let at = b.main_cursor(host);
        let route = b.cursor(at).route.clone();
        let id = b
            .spawn_with_route(MAIN, "enemy_1000_gopro_2", route, &Default::default())
            .unwrap();
        b.set_position(id, b.ability_position(host));
        b.update_current_tile(id, false);
        b.unit_mut(host).searches = Arc::new(spec.searches);
        b.set_up_searches(host);
        spec.specs.last_mut().unwrap().active = true;
        let a = b.make_abilities(host, &spec.specs).pop().unwrap();
        let board = [("max_cnt".into(), BlackboardValue::Number(1.))]
            .into_iter()
            .collect();
        b.give_ability(
            &a,
            host,
            &Assignment {
                family: Family::General,
                signal: None,
                board: Arc::new(board),
                range: RangeOptions {
                    id: None,
                    radius: 1.,
                },
            },
        );
        b.attach_ability(&a, host, false);
        assert!(passengers(&b, &a).effect.is_none());
        b.tick_ability(&a, Fp::default());
        assert!(b.unit(id).disappeared);
        assert_eq!(
            passengers(&b, &a).effect.as_deref(),
            Some("enemy_ymtro_buff_01")
        );
        b.cursor_mut(at).index = 1;
        let passenger = b.main_cursor(id);
        b.cursor_mut(passenger).index = 0;
        b.detach_ability(&a);
        assert!(!b.unit(id).disappeared);
        assert_eq!(b.cursor(passenger).index, usize::from(inherit));
        assert!(passengers(&b, &a).effect.is_none());
    }
}

#[test]
fn b1_fyshp_requires_the_named_bus_and_releases_immediately() {
    use crate::engine::{BlackboardValue, Buff, action::BUFF, scheduler::MAIN};
    use crate::stage::{
        GameData, Run,
        prefab::shipped::{LEVEL_INPUTS, scheduler_nodes},
    };
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let mut run = Run::load(&data, "act27side_05", &LEVEL_INPUTS, &Default::default()).unwrap();
    let actions = scheduler_nodes(
        &[("DurBusAbilityReleasePassenger", "enemy_fyshp_fly")],
        &mut run,
    );
    let mut b = B::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[2].clone().unwrap();
    let host = b
        .spawn_with_route(MAIN, "enemy_1347_fyshp", route.clone(), &Default::default())
        .unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1344_ddlamb", route, &Default::default())
        .unwrap();
    let a = b.named_ability(host, "Bus").unwrap();
    let ptr = ObjectPtr::new(&b, id);
    aboard(&mut b, &a).push(ptr);
    b.set_disappeared(id, true);
    let mut s = b.snapshot();
    s.buff = b
        .add_buff(
            host,
            Some(host),
            Buff {
                key: "test".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    let board = b.boards.insert(Default::default());
    let mut wrong = b.clone();
    wrong
        .boards
        .get_mut(&board)
        .put("ability_name", BlackboardValue::String("missing".into()));
    assert!(!wrong.run_actions(&actions[0], Some(&board), BUFF, &mut s));
    assert!(wrong.unit(id).disappeared);
    assert!(b.run_actions(&actions[0], Some(&board), BUFF, &mut s));
    assert!(!b.unit(id).disappeared);
    assert!(b.run_actions(&actions[0], Some(&board), BUFF, &mut s));
}
