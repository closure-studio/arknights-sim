//! act55side_ex08 when both bosses have come, 92 s after its start. Nobody stands on the map.
use super::*;
use crate::engine::scheduler::summon::{RouteSpawn, RuntimeSpawn};
use crate::engine::{By, FIXED_DELTA_TIME_FP, PlayerSide::Default as Own};
use crate::entity::card::CardState;
use crate::parts::ability::listener::kingdom::{Zones, named};
use crate::parts::env::tests::{DATA, frames, node, run};
use crate::stage::{Input, Member, Run, map::MotionMode, prefab::shipped::LEVEL_INPUTS};

const IGNITED: &str = "act55side_boss_ignite[born]";
const PROTECTED: &str = "act55side_boss[bat_protection]";
const ALONE: &str = "act55side_boss[partner_finished]";

fn at(row: i32, col: i32) -> Grid {
    Grid { row, col }
}
fn battle(edit: impl FnOnce(&mut Run)) -> (B, [Id; 2]) {
    let member = |(card, name): (u32, &str)| Member {
        card,
        character: name.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let squad = [(101, "char_284_spot"), (102, "char_240_wyvern")].map(member);
    let input = Input {
        squad: squad.into(),
        operations: vec![],
    };
    let mut level = Run::load(&DATA, "act55side_ex08", &LEVEL_INPUTS, &input).unwrap();
    level.stage.max_life_point = 999;
    edit(&mut level);
    let mut b = B::new(0);
    b.start_game(level.into());
    while b.fixed_frame_cnt() < 3000 {
        if let (Some(snake), Some(sword)) = (boss(&b, BLKSNK), boss(&b, HLYSTP)) {
            return (b, [snake, sword]);
        }
        b.on_tick(|_, _| {});
    }
    panic!("the bosses did not come")
}
fn has(b: &B, id: Id, key: &str) -> bool {
    b.enabled_buffs(id, key, By::Anyone).count() > 0
}
fn burning(b: &B) -> Vec<bool> {
    let given = |card| b.card(card).grants.iter().any(|own| own.key == IGNITED);
    let cards = b.hand(Own).filter(|&card| !b.card_data(card).is_token());
    cards.map(given).collect()
}
fn bat(b: &mut B) -> Id {
    let request = RuntimeSpawn {
        host: None,
        start: at(3, 2),
        end: at(3, 2),
        mode: MotionMode::Walk,
        wait: 999.,
        offset: 0.,
        avoid_highland: false,
        custom: None,
        grant: None,
        spawn: RouteSpawn::default(),
    };
    let main = crate::engine::scheduler::MAIN;
    b.spawn_runtime(main, "enemy_10262_dsjred", request)
        .unwrap()
}

#[test]
fn the_bosses_share_one_skill_clock_that_waits_while_one_of_them_affects() {
    let (mut b, both) = battle(|_| {});
    let own = state(&mut b).unwrap();
    assert!(own.last_phase);
    // `_sharedSkillFirstInterval`, of which the second boss does not begin a new one.
    let left = own.left.as_float();
    assert!((11.9..=12.).contains(&left), "{left}");
    let (interval, once) = (own.interval, FIXED_DELTA_TIME_FP);
    assert_eq!(interval, Fp::from(25));
    let busy = |b: &B| {
        both.iter()
            .any(|&id| b.enemy(id).skills.iter().any(|s| b.affecting(&s.ability)))
    };
    let from = b.fixed_frame_cnt();
    while state(&mut b).unwrap().left < Fp::from(20) {
        assert!(b.fixed_frame_cnt() < from + 400);
        frames(&mut b, 1);
    }
    // Both of them cast the skill of that name.
    while !busy(&b) {
        assert!(b.fixed_frame_cnt() < from + 700);
        frames(&mut b, 1);
    }
    state(&mut b).unwrap().left = once;
    share_skill(&mut b, once);
    assert_eq!(state(&mut b).unwrap().left, Fp::default());
}

#[test]
fn a_bat_on_the_field_protects_both_bosses() {
    let (mut b, both) = battle(|_| {});
    let shown = |b: &B| both.map(|id| has(b, id, PROTECTED));
    assert_eq!(shown(&b), [false; 2]);
    let (first, second) = (bat(&mut b), bat(&mut b));
    assert_eq!(shown(&b), [true; 2]);
    b.finish_me(first, Reason::HpZero);
    assert_eq!(shown(&b), [true; 2]);
    b.finish_me(second, Reason::HpZero);
    assert_eq!(shown(&b), [false; 2]);
}

#[test]
fn a_boss_hears_of_its_partner_only_if_that_one_was_killed() {
    let (mut b, [snake, sword]) = battle(|_| {});
    let mut gone = b.clone();
    b.finish_me(sword, Reason::HpZero);
    assert!(has(&b, snake, ALONE));
    assert!(boss(&b, HLYSTP).is_none() && boss(&b, BLKSNK) == Some(snake));
    gone.finish_me(sword, Reason::ReachExit);
    assert!(!has(&gone, snake, ALONE) && boss(&gone, HLYSTP).is_none());
}

#[test]
fn the_cards_in_the_hand_burn_until_the_snake_is_gone() {
    let (mut b, [snake, sword]) = battle(|_| {});
    let class = "Act55SideSetHandPermanentlyIgnited";
    let on = node("enemy_blksnk[s3]", class, &[]).unwrap();
    let off = node("enemy_blksnk[s3]", class, &[("_ignited", false.into())]).unwrap();
    let cards: Vec<_> = b.hand(Own).collect();
    let mut own = cards
        .iter()
        .copied()
        .filter(|&card| !b.card_data(card).is_token());
    let first = own.next().unwrap();
    b.card_mut(first).state = CardState::Using;
    assert_eq!(burning(&b), [false; 2]);
    assert!(run(&mut b, snake, &on, &[]).0);
    let traps = cards.iter().filter(|&&card| b.card_data(card).is_token());
    assert!(traps.clone().count() > 0);
    assert!(
        traps
            .into_iter()
            .all(|&card| b.card(card).grants.is_empty())
    );
    assert_eq!(burning(&b).iter().filter(|&&own| own).count(), 1);
    // Half a second later it looks at the hand again.
    b.card_mut(first).state = CardState::Ready;
    frames(&mut b, 13);
    let mut stopped = b.clone();
    assert_eq!(burning(&b).iter().filter(|&&own| own).count(), 1);
    assert!(run(&mut stopped, snake, &off, &[]).0);
    frames(&mut stopped, 5);
    assert_eq!(burning(&stopped).iter().filter(|&&own| own).count(), 1);
    frames(&mut b, 5);
    assert_eq!(burning(&b), [true; 2]);
    stopped.remove_env(BOSSES);
    assert!(!run(&mut stopped, snake, &on, &[]).0);
    b.finish_me(sword, Reason::Other);
    assert_eq!(burning(&b), [true; 2]);
    b.finish_me(snake, Reason::Other);
    assert_eq!(burning(&b), [false; 2]);
    frames(&mut b, 20);
    assert_eq!(burning(&b), [false; 2]);
}

/// 28D3D6C, 3049598 and 3049A78. Range x-1 is the 13 tiles within two steps.
#[test]
fn zones_come_at_the_anchors_in_turn_and_go_tile_by_tile() {
    let (mut b, [_, sword]) = battle(|_| {});
    let summon = |key: &str| {
        let fields = [("_anchorKey", key.into())];
        node("enemy_hlystp[s3]", "Act55SideSummonKingdomZone", &fields).unwrap()
    };
    let six = summon("DSJKINGDOM2");
    let zone = named(&b, sword, "KingdomZone").unwrap();
    let zones = |b: &B| b.ability(&zone).own.find::<Zones>().unwrap().all.clone();
    let covered = |b: &B| zones(b).concat();
    assert!(b.remove_kingdom(None) && zones(&b).is_empty());
    let anchors = &state(&mut b).unwrap().anchors;
    let order = [(1, 2), (3, 2), (1, 6), (3, 6), (6, 5), (6, 7)].map(|(row, col)| at(row, col));
    assert_eq!((anchors.len(), &*anchors[0].tiles), (1, &order[..]));
    state(&mut b).unwrap().anchors[0].next = 0;

    // An unknown key is no failure, and no zone either.
    assert!(run(&mut b, sword, &summon("dsjkingdom1"), &[]).0);
    assert!(zones(&b).is_empty());
    let count = |n: f32| [("zone_cnt", BlackboardValue::Number(n))];
    assert!(run(&mut b, sword, &six, &count(1.)).0);
    let first = zones(&b);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains(&at(1, 2)) && first[0].contains(&at(1, 4)));
    assert!(!first[0].contains(&at(1, 5)) && !first[0].contains(&at(2, 4)));
    assert!(run(&mut b, sword, &six, &count(1.)).0);
    let two = zones(&b);
    // The second one has only what the first one left.
    assert!(two[1].contains(&at(4, 2)) && !two[1].contains(&at(3, 2)));
    assert!(two[1].iter().all(|at| !two[0].contains(at)));
    assert_eq!(state(&mut b).unwrap().anchors[0].next, 2);

    let mut limited = b.clone();
    let most = &mut limited.ability_mut(&zone).own.get_mut::<Zones>().most;
    *most = 2;
    assert!(run(&mut limited, sword, &six, &count(1.)).0);
    assert_eq!((zones(&limited).len(), &zones(&limited)[0]), (2, &two[1]));

    let remove = |all: bool| {
        let fields = [("_removeAll", all.into()), ("_rangeId", "0-1".into())];
        node(IGNITED, "Act55SideRemoveKingdomZonesInRange", &fields).unwrap()
    };
    b.enemy_mut(sword).registered = Some(at(1, 2));
    let before = covered(&b);
    assert!(run(&mut b, sword, &remove(false), &[]).0);
    let left: Vec<_> = before.into_iter().filter(|&g| g != at(1, 2)).collect();
    assert_eq!(covered(&b), left);
    assert!(run(&mut b, sword, &remove(true), &[]).0 && zones(&b).is_empty());
    b.remove_env(BOSSES);
    assert!(!run(&mut b, sword, &remove(true), &[]).0);
    assert!(!run(&mut b, sword, &six, &[]).0);
}

/// 317E450. From column 5 the columns 0 to 11 explode at -1 and 12, and without them it flies to 0 and 11.
#[test]
fn a_fire_flies_both_ways_to_the_edge_that_explodes_only_in_the_last_phase() {
    let (mut b, [snake, sword]) = battle(|_| {});
    let fire = node(IGNITED, "Act55SideEmitHorizontalFireballs", &[]).unwrap();
    b.enemy_mut(sword).registered = Some(at(3, 5));
    let shots = |b: &mut B| {
        let before = b.shots();
        let done = run(b, sword, &fire, &[]).0;
        let mut new = b.shots();
        new.retain(|id| !before.contains(id));
        let edge = crate::entity::ProjectileEvent::Reached as usize;
        let of = |shot: ObjectPtr| {
            let id = shot.lock(b).unwrap();
            let shot = b.shot(id);
            assert_eq!(shot.source.lock(b), Some(snake));
            (shot.start_at, !shot.payload.actions[edge].is_empty())
        };
        (done, new.into_iter().map(of).collect::<Vec<_>>())
    };
    let both = |edge| {
        (
            true,
            vec![((5.5, 3.).into(), edge), ((4.5, 3.).into(), edge)],
        )
    };
    assert_eq!(shots(&mut b), both(true));
    state(&mut b).unwrap().last_phase = false;
    assert_eq!(shots(&mut b), both(false));
    state(&mut b).unwrap().last_phase = true;
    state(&mut b).unwrap().cols = vec![(0, 4)];
    assert_eq!(shots(&mut b), both(false));
    b.finish_me(snake, Reason::Other);
    assert_eq!(shots(&mut b), (false, vec![]));
}

#[test]
fn unreadable_columns_are_left_out() {
    assert_eq!(col_ranges("1-9|x-3|36 - 48|7"), [(1, 9), (36, 48)]);
}
