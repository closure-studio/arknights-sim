use super::*;
use crate::engine::{
    Arg, BattleEvent,
    env::{Change, Component, Executor, Part},
};
use crate::entity::SelectorId;
use crate::parts::env::Env;
use crate::stage::{GameData, effects::Effects};
use std::sync::Arc;

const KEY: &str = "env_005_mainline12_sightSystem";
fn neighbours(extra: Option<Arc<dyn Executor>>) -> (Battle, InstanceId, InstanceId) {
    let data = GameData::open(Path::new("data")).unwrap();
    let mut env = Log::load(|log| {
        Env::read(
            (&data, &LEVEL_INPUTS, &mut Effects::default()),
            log,
            KEY,
            Blackboard::default(),
        )
    })
    .unwrap();
    if let Some(executor) = extra {
        env.executors.push((false, executor));
    }
    edited_neighbours(|run| {
        Arc::make_mut(&mut run.stage.effects)
            .env
            .push(Arc::new(env))
    })
}

#[test]
fn detection_needs_every_requested_bit_and_only_loses_keep_on_exit() {
    let (mut b, id, _) = neighbours(None);
    let at = b.grid(id);
    let uid = b.env(KEY).unwrap().uid;
    let mut s = b.snapshot();
    s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
    let mut node = row(
        "civilian_mainline12[detect_p2]",
        "CheckTargetRootTileInfoMask",
    );
    rejects(node.clone(), "_infoMask", json!(16));
    let keep = load(&[node.clone()]).unwrap();
    node["_infoMask"] = json!("FIRST_REVEALED, KEEP_REVEALED");
    let both = load(&[node]).unwrap();
    let h = buff_board(&b, &s);
    let changed = |b: &mut Battle, name: &str| {
        b.change_env(
            uid,
            Change {
                name,
                tile: Some(at),
                ..Default::default()
            },
        )
    };
    assert!(!b.tile_marked(at, 12));
    b.mark_grid(at, 2);
    for (name, lit) in [
        ("inSight", true),
        ("ontViewed", true),
        ("outOfSight", false),
        ("outOfSight", false),
    ] {
        changed(&mut b, name);
        assert!(b.tile_marked(at, 2));
        assert!(b.tile_marked(at, 4));
        for gate in [&keep, &both] {
            assert_eq!(b.run_actions(gate, Some(&h), BUFF, &mut s), lit);
        }
    }
}

#[test]
fn removing_sight_in_a_notification_stops_the_old_pass() {
    struct RemoveOnSight;
    impl Component for RemoveOnSight {}
    impl Executor for RemoveOnSight {
        fn changed(&self, b: &mut Battle, _: Part, event: Change<'_>) {
            if event.name == "inSight" {
                b.remove_env(KEY);
            }
        }
    }
    let (mut b, _, id) = neighbours(Some(Arc::new(RemoveOnSight)));
    b.trigger_unit_env(KEY, None, id, None);
    assert!(b.env(KEY).is_none());
    assert_eq!(
        b.all_tiles().filter(|&tile| b.tile_marked(tile, 8)).count(),
        1
    );
    b.emit(BattleEvent::UnitFinish, id, Arg::Nothing);
}

#[test]
fn triggers_use_primary_coverage_and_notify_only_on_count_changes() {
    let (mut b, a, c) = neighbours(None);
    let mut s = b.snapshot();
    s.buff = b.enabled_buffs(a, "moeshd_t_1[self]", By::Anyone).next();
    let trigger = load(&[row("[g]mainline12_sightManager", "TriggerEnvSystem")]).unwrap();
    let h = buff_board(&b, &s);
    let first = b.mode_selector(a).unwrap();
    let second = b.mode_selector(c).unwrap();
    let inside = |at: crate::stage::GridPosition| b.selector_contains(&first, at.center(), false);
    let at = b.all_tiles().find(|&at| inside(at)).unwrap();
    let extra = b
        .all_tiles()
        .find(|&at| !inside(at) && b.selector_contains(&second, at.center(), false))
        .unwrap();
    // Share a primary range, but retain the other selector solely as an extra display.
    for id in [a, c] {
        let u = b.unit_mut(id);
        let start = u.selectors.len();
        u.selectors.extend([first.clone(), second.clone()]);
        let mode = &mut Arc::make_mut(&mut u.combat).modes[u.mode];
        mode.display = Some(SelectorId(start));
        mode.extra_display = vec![SelectorId(start + 1)];
        b.range_changed(id);
    }
    assert!(b.attack_range_tiles(a, false).contains(&extra));
    assert!(!b.tile_marked(at, 8));
    b.trigger_unit_env(KEY, Some("wrapper"), a, None);
    assert!(!b.tile_marked(at, 8));
    assert!(b.run_actions(&trigger, Some(&h), BUFF, &mut s));
    assert!(b.tile_marked(at, 8));
    assert!(!b.tile_marked(extra, 8));
    for use_extra in [true, false] {
        let u = b.unit_mut(a);
        let index = u.selectors.len() - 2 + usize::from(use_extra);
        Arc::make_mut(&mut u.combat).modes[u.mode].display = Some(SelectorId(index));
        assert!(b.run_actions(&trigger, Some(&h), BUFF, &mut s));
        assert_eq!(b.tile_marked(extra, 8), use_extra);
    }
    b.unmark_grid(at, 8);
    assert!(b.run_actions(&trigger, Some(&h), BUFF, &mut s));
    assert!(!b.tile_marked(at, 8));
    b.trigger_unit_env(KEY, None, c, None);
    assert!(b.tile_marked(at, 8));
    b.unmark_grid(at, 8);
    let copy = b.clone();
    b.emit(BattleEvent::RallypointDead, c, Arg::Nothing);
    assert!(b.tile_marked(at, 8));
    assert!(!copy.tile_marked(at, 8));
    b.emit(BattleEvent::RallypointReborn, c, Arg::Nothing);
    b.emit(BattleEvent::UnitFinish, a, Arg::Nothing);
    assert!(!b.tile_marked(at, 8));
    assert!(b.tile_marked(at, 4));
    b.trigger_unit_env(KEY, None, c, None);
    assert!(b.tile_marked(at, 8));
    let old = b.env(KEY).unwrap();
    let (uid, def) = (old.uid, old.def.clone());
    b.remove_env(KEY);
    b.emit(BattleEvent::RallypointDead, c, Arg::Nothing);
    b.create_env(def, None);
    assert!(b.environment(uid).is_none());
    b.unmark_grid(at, 8);
    b.trigger_unit_env(KEY, None, c, None);
    assert!(b.tile_marked(at, 8));
    b.emit(BattleEvent::UnitFinish, c, Arg::Nothing);
    assert!(!b.tile_marked(at, 8));
}
