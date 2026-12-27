use super::super::node_tests::{run, shipped_act};
use super::*;
use crate::engine::{
    GameMode, UnitClass,
    ability::Channel,
    scheduler::{MAIN, Options},
};
use crate::stage::prefab::shipped::{enemy_class, shipped_selector};
use crate::stage::route::RouteRef;

#[test]
fn host_and_token_selectors_follow_the_live_uid() {
    let (mut b, [owner, child]) = slimes(|_, _| {});
    b.enemy_mut(child).host_uid = b.instance_uid(owner);
    for (from, to, key, path) in [
        (owner, child, "enemy/enemy_1599_dctwch", 5672943029819523006),
        (
            child,
            owner,
            "enemy/enemy_1139_hologc",
            -6209654930211454624,
        ),
    ] {
        let mut searches = (*b.unit(from).searches).clone();
        let slot = shipped_selector("prefab_data", key, path, &mut searches);
        b.unit_mut(from).searches = Arc::new(searches);
        b.set_up_searches(from);
        let s = b.unit(from).selectors[slot.0].clone();
        assert_eq!(b.find_targets(&s).unwrap(), [to]);
        assert!(b.selector_holds(&s, to));
        assert!(!b.selector_holds(&s, from));
    }
}

struct Carnival(RouteRef);
impl GameMode for Carnival {
    fn environment_route(&self, _: &BattleController, key: &str) -> Option<RouteRef> {
        (key == "env_020_act38side").then(|| self.0.clone())
    }
}
#[test]
fn a_runtime_key_is_not_the_route_or_its_cursor() {
    let (mut b, [id, other]) = slimes(|_, _| {});
    let own = main_of(id);
    let source = (*b.cursor(own).data).clone();
    let serial = b.enemy(id).options.serial;
    let route = b.runtime_route(serial, source.clone());
    b.reassign_route(id, route.clone(), 0);
    b.reassign_route(other, route.clone(), 1);
    let uid = b
        .add_buff(id, None, buff("move", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let grid = b.grid(id);
    let go = shipped_act(
        "xb2cmp[trace_base]",
        "EnemyReconstructRouteToBlackboardGrid",
    )
    .with("row", grid.row as f32)
    .with("col", grid.col as f32);
    assert!(run(&mut b, id, uid, &[go]));
    assert_eq!(b.cursor(own).route, route);
    assert_eq!(b.cursor(own).data.checkpoints.len(), 2);
    assert_eq!(b.cursor(own).data.checkpoints[0].position, grid);
    assert_eq!(b.cursor(own).data.checkpoints[1].time, 999999.);
    assert_eq!(b.cursor(main_of(other)).index, 1);
    let mut fork = b.clone();
    for _ in 0..2 {
        let remove = shipped_act("trap_xbblure_attract", "TryRemoveRuntimeRoute");
        assert!(run(&mut b, id, uid, &[remove]));
    }
    assert_ne!(b.runtime_route(serial, source.clone()), route);
    assert_eq!(fork.runtime_route(serial, source), route);
    assert_eq!(b.stage().routes.get(&route).data.checkpoints.len(), 2);
    assert_eq!(b.cursor(main_of(other)).route, route);
}
#[test]
fn endpoint_preserves_progress_and_swap_consumes_its_cache() {
    let (mut b, [id, _]) = slimes(|_, _| {});
    let uid = b
        .add_buff(id, None, buff("swap", &[]))
        .unwrap()
        .unwrap()
        .uid;
    let own = main_of(id);
    let route = b.cursor(own).route.clone();
    let data = (*b.cursor(own).data).clone();
    let at = b.grid(id);
    b.cursor_mut(own).index = 3;
    let end = shipped_act("enemy_flgshp[end_point]", "AssignSpecialEndPointOrRevert")
        .but("_revertToDefault", json!(false))
        .with("row", at.row as f32)
        .with("col", at.col as f32);
    assert!(run(&mut b, id, uid, std::slice::from_ref(&end)));
    assert_eq!(b.cursor(own).index, 3);
    assert_eq!(b.cursor(own).data.end, at);
    assert!(!b.restore_route(id));
    assert!(run(
        &mut b,
        id,
        uid,
        &[end.but("_revertToDefault", json!(true))]
    ));
    assert_eq!(b.cursor(own).data.end, data.end);
    let alternate = b.generate_route(data.clone());
    b.mode = Arc::new(Carnival(alternate.clone()));
    let swap = shipped_act("trap_cnvfwks[route]", "Act38SideTryGetRouteAndCacheOrigin")
        .but("_restoreCache", json!(false));
    assert!(run(&mut b, id, uid, std::slice::from_ref(&swap)));
    assert_eq!(b.cursor(own).route, alternate);
    assert_eq!(b.cursor(own).index, 0);
    let mut fork = b.clone();
    let restore = swap.but("_restoreCache", json!(true));
    assert!(run(&mut fork, id, uid, std::slice::from_ref(&restore)));
    assert_eq!(fork.cursor(own).route, route);
    assert_eq!(fork.cursor(own).index, 3);
    assert!(!run(&mut fork, id, uid, &[restore]));
    assert_eq!(b.cursor(own).route, alternate);
    let mut blocked = data;
    blocked.end = fork
        .all_tiles()
        .find(|&p| !fork.map().passable(p, MotionMode::Walk))
        .unwrap();
    let bad = fork.generate_route(blocked);
    assert!(!fork.try_swap_route(id, bad));
    assert_eq!(fork.cursor(own).index, 3);
}
#[test]
fn combat_interruption_only_consumes_the_flag_while_disarmed() {
    let (mut b, _, id) = fight(|_, _| {});
    let a = b.raw_channel(id, Channel::Combat).unwrap();
    advance_until(&mut b, |b| b.ability(&a).cast.active);
    let interrupt = |b: &mut BattleController| {
        let mut s = b.snapshot();
        s.modifier.target = Some(ObjectPtr::new(b, id));
        let act = shipped_act("siege2_t_2", "InterruptEnemyCombat");
        run_as(b, &[act], BUFF, &mut s)
    };
    let mut other = b.clone();
    assert!(interrupt(&mut b));
    assert!(b.enemy(id).combat_interrupted);
    assert!(!b.ability(&a).cast.active);
    assert!(!other.enemy(id).combat_interrupted);
    other
        .add_buff(id, None, flagged("off", Flag::DisarmedCombat))
        .unwrap();
    assert!(interrupt(&mut other));
    assert!(!other.enemy(id).combat_interrupted);
    assert!(!interrupt(&mut other));
}

struct Aircraft([f32; 3]);
impl GameMode for Aircraft {
    fn kind(&self) -> i32 {
        3
    }
    fn aircraft_position(&self, _: &BattleController) -> Option<[f32; 3]> {
        Some(self.0)
    }
}
#[test]
fn hatred_order_changes_with_the_aircraft() {
    let (mut b, [first, second]) = pair("enemy_5010_catrdg");
    let rank = |b: &mut BattleController| {
        let mut candidates = vec![first, second];
        let reference = super::super::target::Reference {
            id: None,
            at: (0., 0.),
            side: b.unit(first).side,
        };
        b.rank(
            &mut candidates,
            crate::parts::sorts(4).unwrap(),
            &reference,
            2,
        );
        candidates
    };
    assert_eq!(rank(&mut b), [first, second]);
    b.mode = Arc::new(Aircraft(b.root_position(second)));
    assert_eq!(rank(&mut b), [second, first]);
    b.mode = Arc::new(Aircraft([0., 0., 100.]));
    assert_eq!(rank(&mut b), [first, second]);
}
fn class(name: &str) -> Arc<dyn UnitClass> {
    let (.., read) = UNITS.iter().find(|(key, ..)| *key == name).unwrap();
    super::super::search_tests::part(&json!({}), read)
}
#[test]
fn mode_radius_distinguishes_zero_from_missing() {
    let dex = enemy_class("enemy/enemy_19001_akshep");
    let mut board = Blackboard::default();
    assert_eq!(dex.mode_radius(0, &board, 2.), 2.);
    board.put("range_radius", BlackboardValue::Number(0.));
    assert_eq!(dex.mode_radius(1, &board, 2.), 0.);
    assert_eq!(class("Torappu.Battle.Enemy").mode_radius(1, &board, 2.), 2.);
}
#[test]
fn a_pooled_enemy_does_not_inherit_the_last_spawns_dynamic_rows() {
    use crate::{entity::card::DynamicAbility, parts::unit::modes::RacingData};
    let (mut b, [id, _]) =
        slimes(|run, i| run.enemies[i].class = enemy_class("enemy/enemy_7501_rmhslm"));
    let route = b.cursor(main_of(id)).route.clone();
    let key = b
        .scheduler(MAIN)
        .enemy(SLIME)
        .unwrap()
        .entry
        .level_key
        .clone();
    let row = |key: &str| {
        let mut data = super::super::ability_component_tests::assignment();
        Arc::make_mut(&mut data.board).put("key", BlackboardValue::String(key.into()));
        DynamicAbility {
            name: "ignored".into(),
            data,
            root: ComponentKey(0),
            graph: vec![spec(crate::parts::ability::passive::Passive)].into(),
            at_root: false,
        }
    };
    let extra = b
        .extra_data
        .insert(Box::new(RacingData(vec![row("talent"), row("item")])));
    let opts = Options {
        extra_meta: Some(extra),
        ..Options::default()
    };
    let car = b
        .spawn_enemy(MAIN, &key, Some(route.clone()), true, opts)
        .unwrap();
    let names = |b: &BattleController, id| {
        b.unit(id)
            .dynamics
            .iter()
            .map(|d| d.name.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&b, car), ["talent", "item"]);
    assert!(
        b.unit(car)
            .dynamics
            .iter()
            .all(|d| b.ability(&d.ability).attached)
    );
    let fork = b.clone();
    let old = ObjectPtr::new(&b, car);
    b.suicide(car, false, true);
    advance_until(&mut b, |b| old.lock(b).is_none());
    let next = b
        .spawn_enemy(MAIN, &key, Some(route), true, Options::default())
        .unwrap();
    assert!(b.unit(next).dynamics.is_empty());
    assert_eq!(names(&fork, car), ["talent", "item"]);
}
