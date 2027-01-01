//! Chapter 14 of P5_BATTLE_FRAMEWORK.md: how a unit leaves.
use super::ability_tests::{SPOT, load};
use super::buff_tests::{buff, crowd, keys, run_for, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::{gives, masked};
use super::lifecycle::Reason;
use super::modifier::HpSwitches;
use super::modifier_tests::{Log, brought, does, doing};
use super::node_tests::{Act, act, learn, run, run_as, with};
use super::push_tests::hound;
use super::sequence_tests::plain;
use super::side_tests::{advance_until, start};
use super::talent_tests::neighbours;
use super::{BattleController, GameResult};
use crate::engine::action::ALL;
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::modifier::{CancelReason, Modifier};
use crate::engine::{
    Arg, BattleEvent, BuffEvent, EnemyState, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, Listener,
    ObjectPtr, Operation, PeriodicTimer, UnitClass, UnitEvent,
};
use crate::entity::Attribute::{MaxHp, RespawnTime};
use crate::entity::Recovery;
use crate::entity::{BattleSide, Character, DamageType, Element, Masks, Trigger};
use crate::parts::unit::enemy::EnemyClass;
use crate::stage::squad::OpLog;
use crate::trace::Event;
use serde_json::json;
use std::sync::Arc;

pub(super) fn finish(
    b: &mut BattleController,
    id: InstanceId,
    reason: Reason,
    killer: Option<InstanceId>,
) {
    let source = killer.map(|killer| ObjectPtr::new(b, killer));
    b.within(|top| top.source = source, |b| b.finish_me(id, reason));
}

const ENDS: [(BuffEvent, i32); 5] = [
    (BuffEvent::OwnerFinish, 4),
    (BuffEvent::OwnerKilled, 3),
    (BuffEvent::OwnerKilledByMainTarget, 29),
    (BuffEvent::OwnerReachExit, 34),
    (BuffEvent::OwnerDying, 50),
];

fn recycled_operator() -> (BattleController, InstanceId) {
    let mut b = super::skill_tests::alone(SPOT, &[(60, 1), (130, 0)], |run| {
        let op = &mut run.squad[0];
        op.panel.set(RespawnTime, Fp::from(1));
        let data = with(buff("kept-talent", &[]), &[]);
        op.talents = vec![op.combat.passive_talent(None, false, vec![data])];
    });
    super::skill_tests::run_to(&mut b, 40);
    let id = super::skill_tests::only(&b);
    (b, id)
}

fn mesh_enemies(key: &str) -> BattleController {
    use crate::stage::prefab::shipped::Shipped;
    let mut run = load("main_00-01", &[]);
    let clips = Shipped::clips_without_legacy(key);
    for enemy in &mut run.enemies {
        enemy.combat.clips = (*clips).clone();
    }
    for enemy in &mut run.stage.enemies.0 {
        let prefab = Arc::make_mut(&mut enemy.prefab);
        prefab.soles.clear();
        prefab.holder = (0., 0.); // Both mesh graphics are at the root, unlike the slime's skeleton.
    }
    start(run)
}

fn predefined_mesh(key: &str) -> (BattleController, InstanceId) {
    use crate::stage::prefab::shipped::Shipped;
    let mut run = load("act5d0_02", &[]);
    let trap = run.squad.iter_mut().find(|c| c.placed.is_some()).unwrap();
    trap.combat.clips = (*Shipped::clips(key)).clone();
    let b = start(run);
    let id = b.predefined_character("trap_008_farm#1").unwrap();
    (b, id)
}

// 110-p5x-uncounted.0: both ristar births read the original foot before Unity samples the clip.

#[derive(Debug)]
struct Asked(Log);

impl UnitClass for Asked {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn init_unit(&self, b: &mut BattleController, id: InstanceId, _: bool) {
        self.0
            .say(b.unit(id).ep.left(Element::Fire).as_int().to_string());
    }
    fn max_ep(&self, b: &BattleController, id: InstanceId) -> Fp {
        let unit = b.unit(id);
        if !unit.machine.is_running() {
            self.0.say(format!("{}:{}", unit.hp.as_int(), unit.inited));
        }
        Fp::from(100)
    }
}

pub(super) fn instant_kill() -> Act {
    let fields = json!({
        "_targetType": "TARGET",
        "_killSource": false,
        "_noSource": false,
        "_withdrawIfRallyPoint": false,
        "_resultIfInRallyPointMode": false,
        "_skipReborn": false,
        "_noReason": false,
        "_markReachExit": false,
        "_switchState": false,
    });
    act("InstantKill", fields)
}

#[test]
fn a_unit_that_changes_its_side_is_registered_anew() {
    let node = act(
        "SwitchSide",
        json!({
            "_targetType": "TARGET",
            "_sideType": "ALLY",
            "_alwaysShowEnemyHp": false,
            "_markEnemyKilled": false,
        }),
    );
    let (mut b, spot) = crowd();
    let enemy = b.enemies().next().unwrap().0;
    let log = Log::default();
    let listener = |name: &'static str| -> Listener {
        let own = log.clone();
        Arc::new(move |b: &mut BattleController, _| {
            let held = b.tables().all().contains(&enemy);
            own.say(format!("{name} {:?} {held}", b.unit(enemy).side));
        })
    };
    let own = listener("unit");
    let all = listener("battle");
    let pool = &mut b.unit_mut(enemy).events;
    pool.listen(UnitEvent::SideSwitch, false, &own);
    b.events.listen(BattleEvent::UnitSwitchSide, false, &all);
    assert!(run(&mut b, enemy, 0, &[node.clone()]));
    assert_eq!(log.take(), "unit Ally false battle Ally false");
    assert_eq!(b.tables().all().last(), Some(&enemy));
    assert_eq!(b.tables().of_side(BattleSide::Ally), [spot, enemy]);
    assert!(!b.tables().of_side(BattleSide::Enemy).contains(&enemy));
    assert!(b.tables().of_type(true).contains(&enemy));
    assert!(run(&mut b, enemy, 0, &[node.with("value", 4.)]));
    assert_eq!(b.tables().of_side(BattleSide::Neutral), [enemy]);
}
