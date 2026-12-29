use super::*;
use crate::engine::battle::{
    ability_tests, buff_tests, reborn_tests,
    side_tests::{DATA, advance_until, start},
};
use crate::engine::{Blackboard, BlackboardValue as Value, GameMode, PlayerSide};
use crate::read::Log;
use crate::stage::{
    BattleInput, Run, StoryState,
    effects::{self, Effects},
    prefab::shipped::LEVEL_INPUTS,
};
use serde_json::json;
use std::path::Path;

const G: &str = "respawn_time_mul";
const STAGE: &str = "main_00-01";
fn run(runes: &[serde_json::Value]) -> Run {
    let mut player = ability_tests::input(&[("char_284_spot", 300, (2, 2), 1)]);
    player.operations.clear();
    let story = StoryState::cleared(STAGE);
    Run::load_with(
        &DATA.0,
        STAGE,
        &LEVEL_INPUTS,
        BattleInput {
            runes,
            ..BattleInput::replay(&player, &story)
        },
    )
    .unwrap()
}
fn rune(k: &str) -> serde_json::Value {
    json!({"key":k,"blackboard":[{"key":"key","valueStr":G}]})
}

#[test]
fn wiring_source_and_verifier_have_different_runtime_switches() {
    let file = Path::new("data/excel/activity_table.json");
    let table = Log::load(|log| log.json(file)).unwrap();
    let mut team = table["activity"]["BOSS_RUSH"]["act6bossrush"]["teamDataMap"]["act6bossrush_team02"]
        ["runeData"]["runes"][0].clone();
    team["blackboard"][0]["valueStr"] = json!(G);
    let mut b = start(run(&[team, rune("env_gbuff_new")]));
    let card = b.hand(PlayerSide::Default).next().unwrap();
    // The real row excludes Spot. Only the ordinary source grants a card and locks its switch.
    assert_eq!(b.card(card).grants.len(), 1);
    assert_eq!(b.globals.list.len(), 2);
    let uid = b.globals.list[0].uid;
    for (enabled, count, disabled) in [(false, 2, 1), (false, 2, 1), (true, 3, 0), (true, 3, 0)] {
        b.set_rune_runtime_enabled(enabled, &|bb| bb.text("key") == Some(G));
        assert_eq!(
            (b.globals.list.len(), b.globals.disabled.len()),
            (count, disabled)
        );
        assert!(b.global(uid).is_some());
    }
    let mut copy = b.clone();
    copy.set_rune_runtime_enabled(false, &|_| true);
    assert_eq!(
        (b.globals.disabled.len(), copy.globals.disabled.len()),
        (0, 1)
    );
}
struct Legion;
impl GameMode for Legion {
    fn kind(&self) -> i32 {
        4
    }
}
#[test]
fn wiring_legion_uses_out_of_hand_only_on_exit() {
    use crate::entity::card::CardState;
    let mut r = run(&[rune("env_gbuff_new")]);
    let effects = Arc::make_mut(&mut r.stage.effects);
    Arc::get_mut(&mut effects.globals[0]).unwrap().deck[0].off_hand = true;
    let r = Arc::new(r);
    for (mut b, delta) in [
        (B::new(0), 0),
        (B::with_game_mode(Arc::new(Legion), 0, 0), 1),
    ] {
        b.start_game(r.clone());
        let c = b.hand(PlayerSide::Default).next().unwrap();
        let grant = &b.card(c).grants[0];
        assert!(!grant.in_hand && grant.off_hand && !grant.next);
        let n = b.global_counter();
        b.transition(c, CardState::Using);
        assert_eq!(b.global_counter() - n, delta);
        b.transition(c, CardState::Using);
        b.transition(c, CardState::Ready);
        assert_eq!(b.global_counter() - n, delta);
    }
}

fn definition(b: &mut B, kind: &str) -> Arc<Global> {
    let mut effects = Effects::default();
    Log::load(|log| {
        if kind == "DynamicGlobalBuff" {
            let mut board = Blackboard::default();
            for (k, x) in [
                ("init_stack_cnt", 1.),
                ("max_stack_cnt", 2.),
                ("interval", 1.),
                ("delay", 1.),
                ("def", 3.),
            ] {
                board.put(k, Value::Number(x));
            }
            board.put("danger_level_step_limit", Value::String("1|2".into()));
            let input = effects::Input {
                key: "legion_mode_enemy_boost".into(),
                board: Some(board),
                ..Default::default()
            };
            return effects.load(log, &DATA.0, &DATA.1, input);
        }
        let key = "character_not_withdrawable";
        let (path, scripts) = DATA
            .1
            .scripts(log, crate::stage::AssetKind::GlobalBuff, key)?;
        let mut v = scripts[0].fields.clone();
        v["_options"]["targetSide"] = json!("ENEMY");
        v["_options"]["ignoreTargetFree"] = json!(true);
        v["_options"]["enableAdvancedOptions"] = json!(true);
        let mut board = Blackboard::default();
        board.put("add_times", Value::Number(1.));
        board.put("power", Value::Number(3.));
        let input = effects::Input {
            key: key.into(),
            board: Some(board),
            ..Default::default()
        };
        let script = crate::stage::prefab::Script {
            name: kind.into(),
            fields: v,
        };
        effects.component(&DATA.0, &DATA.1, input, kind, script.object(log, path)?)
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().run)
        .templates
        .extend(effects.templates);
    effects.globals.remove(0)
}
#[test]
fn wiring_legion_uses_the_shipped_heal_actions() {
    use crate::engine::{
        Modifier,
        action::BUFF,
        battle::node_tests::{run_as, shipped_act},
    };
    let (mut b, id) = buff_tests::crowd();
    let mut snapshot = b.snapshot();
    let node = |key| shipped_act("legion_mode_enemy_boost", key);
    let actions = [
        node("AssignValueToBB"),
        node("IsHeal"),
        node("CalculateBlackboardValueViaParams").with("heal_scale", 0.5),
        node("ModifierScaleUp"),
    ];
    assert!(!run_as(&mut b, &actions, BUFF, &mut snapshot));
    snapshot.modifier = Modifier::heal(Fp::from(4), None, ObjectPtr::new(&b, id));
    assert!(run_as(&mut b, &actions, BUFF, &mut snapshot));
    assert_eq!(snapshot.modifier.value(), Fp::from(6));
}
#[test]
fn wiring_legion_initial_board_caps_and_pauses_dynamic_stacks() {
    let mut b = start(run(&[]));
    let g = definition(&mut b, "DynamicGlobalBuff");
    let ordinary = b.add_global(g.clone(), false);
    b.mode = Arc::new(Legion);
    let legion = b.add_global(g, false);
    let power = |b: &B, uid| {
        let board = b.board(b.global(uid).unwrap().grant_board.as_ref());
        assert_eq!(board.text("danger_level_step_limit"), Some("1|2"));
        board.number("def").unwrap()
    };
    assert!(b.global(ordinary).unwrap().grant_board.is_none());
    let key = "legion_mode_enemy_boost";
    assert_eq!(b.first_global(key), Some(ordinary));
    b.remove_global(ordinary);
    assert_eq!(b.first_global(key), Some(legion));
    assert_eq!(power(&b, legion), 3.);
    b.emit(
        crate::engine::BattleEvent::WaveWillStart,
        None,
        crate::engine::Arg::Delay(0.),
    );
    b.tick_globals(Fp::from(1));
    assert_eq!(power(&b, legion), 3.);
    b.emit(
        crate::engine::BattleEvent::WaveWillStart,
        None,
        crate::engine::Arg::Delay(0.),
    );
    for (paused, value) in [(true, 3.), (false, 6.), (false, 6.)] {
        b.scheduler_mut(crate::engine::scheduler::MAIN).post_delay = paused;
        b.tick_globals(Fp::from(1));
        assert_eq!(power(&b, legion), value);
    }
}
#[track_caller]
fn own(b: &B, uid: u32) -> BuffId {
    let g = b.global(uid).unwrap();
    g.grants
        .iter()
        .next()
        .unwrap_or_else(|| panic!("uid {uid}, charges {:?}", g.counts))
        .1[0]
}
fn active(b: &B, id: BuffId) -> bool {
    !b.unit(id.target).buffs.is_finished(id.uid)
}
#[test]
fn a_reentrant_regrant_invalidates_the_global_enumerator_even_after_the_last_buff() {
    use crate::engine::BuffEvent;
    use crate::engine::battle::{buff_group_tests::looks, node_tests::learn};

    let (mut b, spot) = buff_tests::crowd();
    let id = b.unit(spot).block.list[0].enemy;
    let mut g = definition(&mut b, "GlobalBuff");
    let retry = looks("retry", BuffEvent::BuffDisable, |b, own| {
        b.retry_globals(own.target, false);
    });
    learn(Arc::make_mut(&mut b.running_game().run));
    Arc::get_mut(&mut g).unwrap().buffs[0] = retry.data;
    let uid = b.add_global(g, false);
    b.grant_globals(id);
    let given = own(&b, uid);
    b.remove_global(uid);
    assert!(!active(&b, given));
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    let frame = b.fixed_frame_cnt();
    assert!(error.contains(&format!("F{frame} GlobalBuff.OnRemoved uid {uid}")));
    assert!(error.contains("dictionary changed during enumeration"));
}

#[test]
fn wiring_regrant_quota_is_per_key_but_removal_is_per_instance() {
    let (mut b, spot) = buff_tests::crowd();
    let enemies = b.unit(spot).block.list.to_vec();
    let (a, c) = (enemies[0].enemy, enemies[1].enemy);
    let g = definition(&mut b, "GlobalBuff");
    let uid = b.add_global(g, false);
    b.grant_globals(a);
    let first = own(&b, uid);
    b.retry_globals(c, false);
    assert_eq!(b.global(uid).unwrap().grants.iter().count(), 1);
    assert!(active(&b, first));
    let board = b.global(uid).unwrap().board.clone().unwrap();
    b.boards
        .get_mut(&board)
        .put("set_owner_as_source", Value::Number(1.));
    b.boards.get_mut(&board).put("add_times", Value::Number(5.));
    b.retry_globals(a, false);
    let next = own(&b, uid);
    assert_ne!(first, next);
    assert!(!active(&b, first));
    assert_eq!(
        b.unit(a).buffs.source(next.uid).and_then(|p| p.lock(&b)),
        Some(a)
    );
    b.grant_globals(c);
    let g = b.global(uid).unwrap();
    assert_eq!(
        (g.quota, g.counts[b.unit_key(a)], g.grants.iter().count()),
        (1, 1, 1)
    );
}
#[test]
fn wiring_category_skips_target_not_extra_or_quota() {
    let (mut b, spot) = buff_tests::crowd();
    let id = b.unit(spot).block.list[0].enemy;
    let mut g = definition(&mut b, "GlobalBuff");
    let mut check = rune("env_gbuff_new_with_verify");
    check["blackboard"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"enemy","valueStr":b.enemy(id).level_key.as_ref()}));
    Arc::get_mut(&mut g).unwrap().selector =
        run(&[check]).stage.effects.globals[0].selector.clone();
    let uid = b.add_global(g, false);
    b.grant_globals(id);
    let given = own(&b, uid);
    let key = b.enemy(id).level_key.clone();
    b.enemy_mut(id).level_key = "other".into();
    b.retry_globals(id, true);
    assert!(active(&b, given));
    b.enemy_mut(id).level_key = key;
    b.unit_mut(id).side = crate::entity::BattleSide::Ally;
    b.retry_globals(id, false);
    assert!(active(&b, given));
    b.retry_globals(id, true);
    assert!(!active(&b, given));
    assert_eq!(b.global(uid).unwrap().counts[b.unit_key(id)], 0);
}
#[test]
fn wiring_rebirth_and_late_registration_use_the_same_two_passes() {
    let mut b = start(run(&[]));
    let g = definition(&mut b, "GlobalBuff");
    let uid = b.add_global(g.clone(), false);
    advance_until(&mut b, |b| b.enemies().any(|(id, _)| b.alive(id)));
    let first = own(&b, uid);
    let id = first.target;
    reborn_tests::grant(&mut b, id, false);
    b.suicide(id, false, false);
    assert!(b.is_reborning(id));
    b.tick_reborn(id, Fp::from(2));
    let next = own(&b, uid);
    assert_eq!(next.target, id);
    assert_ne!(first, next);
    assert!(active(&b, next));
    assert_eq!(b.global(uid).unwrap().counts[b.unit_key(id)], 1);
    b.remove_global(uid);
    let late = b.add_global(g, true);
    assert_eq!(own(&b, late).target, id);
}
#[test]
fn wiring_failed_grant_consumes_quota_without_creating_a_refund() {
    let (mut b, spot) = buff_tests::crowd();
    let id = b.unit(spot).block.list[0].enemy;
    let mut g = definition(&mut b, "GlobalBuff");
    let buff = Arc::make_mut(&mut Arc::get_mut(&mut g).unwrap().buffs[0]);
    buff.life = crate::entity::LifeType::Immediately;
    let uid = b.add_global(g, false);
    b.grant_globals(id);
    b.retry_globals(id, true);
    let g = b.global(uid).unwrap();
    assert_eq!((g.counts[b.unit_key(id)], g.grants.iter().count()), (1, 0));
}
#[test]
fn wiring_non_deck_source_removes_only_its_uid_and_grants_again() {
    let mut r = run(&[rune("env_gbuff_new")]);
    let effects = Arc::make_mut(&mut r.stage.effects);
    Arc::get_mut(&mut effects.globals[0]).unwrap().deck.clear();
    let mut b = start(r);
    let first = b.globals.list[0].uid;
    b.set_rune_runtime_enabled(false, &|_| true);
    assert!(b.global(first).is_none());
    b.set_rune_runtime_enabled(true, &|_| true);
    assert_eq!(
        (b.globals.list.len(), b.globals.list[0].uid),
        (1, first + 1)
    );
}
#[test]
fn wiring_unmapped_revoke_removes_by_key_without_a_grant() {
    let (mut b, spot) = buff_tests::crowd();
    let id = b.unit(spot).block.list[0].enemy;
    for (kind, kept) in [("GlobalBuff", true), ("DynamicGlobalBuff", false)] {
        let g = definition(&mut b, kind);
        let key = g.buffs[0].key.clone();
        let uid = b.add_global(g, false);
        let other = b
            .add_buff(id, None, buff_tests::buff(&key, &[]))
            .unwrap()
            .unwrap();
        b.revoke_global(uid, id, false);
        assert_eq!(active(&b, other), kept, "{kind}");
        b.remove_global(uid);
        b.remove_buff(other);
    }
}
