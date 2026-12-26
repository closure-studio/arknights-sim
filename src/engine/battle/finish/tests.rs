use super::super::{modifier_tests::Log, side_tests::DATA};
use super::*;
use crate::engine::{Fp, GameMode, InstanceId, Listener, Modifier, Reason};
use crate::stage::{Input, Run};
use GameResult::{Lose, Win};

fn run() -> Run {
    Run::load(&DATA.0, "main_00-01", &DATA.1, &Input::default()).unwrap()
}

struct Reenter(Log);
impl GameMode for Reenter {
    fn install_modules(&self, b: &mut B, register: fn(&mut B, Tail)) {
        let log = self.0.clone();
        register(b, Arc::new(move |_| log.say("A".into())));
        b.add_module(|b, event| {
            if event == ModuleEvent::Start {
                assert!(!b.modify_life_point(None, 1, Side::Default, false));
            }
            if let ModuleEvent::Over(result) = event {
                assert_eq!(result, Lose);
            }
        });
    }
    fn common_ready(&self, b: &mut B) {
        let log = self.0.clone();
        b.when_ready(Arc::new(move |_| log.say("B".into())));
    }
    fn tick(&self, _: &mut B, _: fn(&mut B)) {
        self.0.say("fixed".into());
    }
    fn tile_event(&self, b: &mut B, p: GridPosition, event: ModuleEvent) {
        if p.row == 0 && p.col == 0 && event == ModuleEvent::Over(Win) {
            assert!(b.modify_life_point(None, -1, Side::Default, false));
            let log = self.0.clone();
            b.finish_game(Lose, false, Some(Arc::new(move |_| log.say("tail".into()))));
        } else if let ModuleEvent::Over(result) = event {
            assert_eq!(result, Lose);
        }
    }
    fn finish_audio(&self, _: &mut B, result: GameResult) {
        self.0.say(format!("audio{result:?}"));
    }
}

#[test]
fn a_nested_settlement_replaces_the_field_and_tail_but_not_the_outer_result() {
    let log = Log::default();
    let mut b = B::with_game_mode(Arc::new(Reenter(log.clone())), 0, 0);
    b.start_game(Arc::new(run()));
    b.fixed_update(false, false);
    b.fixed_update(true, false);
    assert_eq!(b.fixed_frame_cnt(), 0);
    assert_eq!(log.take(), "B A fixed");
    for event in [BattleEvent::GameOver, BattleEvent::StateChanged] {
        let log = log.clone();
        let listener: Listener = Arc::new(move |_, (_, arg)| log.say(format!("{arg:?}")));
        b.events.listen(event, false, &listener);
    }
    b.finish_game(Win, false, Some(Arc::new(|_| panic!("overwritten"))));
    assert_eq!(b.game().unwrap().result(), Some(Lose));
    assert_eq!(
        log.take(),
        "State(Finished) GameResult(Some(Lose)) audioLose tail GameResult(Some(Win)) audioWin tail"
    );
    assert!(!b.modify_life_point(None, 1, Side::Default, false));
}

#[test]
fn giving_up_keeps_the_result_unset_and_stops_writes_but_not_manual_ticks() {
    let mut b = B::new(0);
    b.start_game(Arc::new(run()));
    b.give_up_game();
    b.finish_game(Win, false, None);
    assert!(!b.modify_life_point(None, 1, Side::Default, false));
    b.set_temp_life_point(Side::Default, 4);
    b.set_life_point(Side::Default, 1, true);
    b.on_tick(|_, _| {});
    assert_eq!(b.fixed_frame_cnt(), 1);
    assert_eq!(b.game().unwrap().result(), None);
    assert_eq!(b.game().unwrap().life_point(), 1);
    assert_eq!(b.game().unwrap().player(Side::Default).temp_life_point, 0);
    let (rank, shown, losses, ..) = b.evaluate(Side::Default);
    assert_eq!((rank, shown, losses), (Rank::Failed, 1, [0, 0]));
    b.running_game().stage.campaign = true;
    assert_eq!(b.mode.complete_rank(&b), Rank::Pass);
}

struct Life(Log);
impl GameMode for Life {
    fn on_applying_global_modifier(&self, _: &mut B, m: &mut Modifier) {
        m.set_value(m.value() + Fp::from_float(0.5));
    }
    fn on_modify_life_point(&self, _: &mut B, m: &mut Modifier) {
        m.set_value(Fp::from(6));
    }
    fn on_player_life_to_zero(&self, _: &mut B, side: Side) {
        self.0.say(format!("{side:?}"));
    }
}
#[test]
fn loss_uses_the_raw_side_but_zero_uses_the_written_side() {
    let log = Log::default();
    let mut b = B::with_game_mode(Arc::new(Life(log.clone())), 0, 0);
    let mut r = run();
    r.current = Side::SideA;
    b.start_game(Arc::new(r));
    let changed: Listener = Arc::new(|_, (_, arg)| assert_eq!(arg, Arg::LifeDelta(Fp::from(-6))));
    b.events
        .listen(BattleEvent::LifePointChanged, false, &changed);
    b.set_life_point(Side::SideA, 5, false);
    assert!(b.modify_life_point(None, -2, Side::Default, true));
    assert_eq!(b.game().unwrap().life_point(), 3);
    assert!(b.modify_life_point(None, -3, Side::SideA, false));
    b.set_temp_life_point(Side::SideA, 3);
    assert!(b.modify_life_point(None, -2, Side::Default, false));
    assert_eq!(log.take(), "SideA SideA");
    let losses = &b.game().unwrap().players.losses;
    assert_eq!(losses[&Side::Default], [0, 2]);
    assert_eq!(losses[&Side::SideA], [3, 0]);
    let (rank, shown, losses, ..) = b.evaluate(Side::Default);
    assert_eq!((rank, shown, losses), (Rank::Failed, 1, [3, 0]));
}

struct Exit;
impl GameMode for Exit {
    fn on_any_enemy_die(&self, b: &mut B, id: InstanceId) {
        assert_eq!(b.game().unwrap().counts().finished_enemies_cnt, 1);
        b.enemy_mut(id).unharmful = true;
    }
    fn destroy_entity(&self, b: &mut B, id: InstanceId, why: Reason) {
        assert_eq!(why, Reason::ReachExit);
        b.recycle_unit(id);
    }
    fn on_enemy_finished(&self, b: &mut B, id: InstanceId, _: Reason) {
        assert_eq!(b.instance_uid(id), 0);
    }
}
#[test]
fn the_script_can_make_an_exit_harmless_after_accounting() {
    let mut b = B::with_game_mode(Arc::new(Exit), 0, 0);
    b.start_game(Arc::new(run()));
    super::super::side_tests::advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let before = b.game().unwrap().life_point();
    b.reach_exit(id, false);
    assert_eq!(b.game().unwrap().life_point(), before);
    assert_eq!(b.game().unwrap().counts().final_enemies, 0);
}
