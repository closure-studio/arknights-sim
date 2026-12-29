//! What a token does to its host, or in its place.
use super::super::ability_tests::input;
use super::super::buff_service_tests::alone;
use super::super::node_tests::run;
use super::super::side_tests::DATA;
use super::*;
use crate::entity::card::Policy;

/// 31D1124, the mirror of CreateCardBuffToMyToken; and 32D7C44.
#[test]
fn only_a_token_reaches_the_card_and_the_buffs_of_its_host() {
    let mut b = start(linked(Policy::Default));
    let host = deploy(&mut b, 1, ROAD);
    let token = deploy(&mut b, 2, WALL);
    let mark = shipped_act("phatom_e_003_trait[token]", "CreateCardBuffToMyHost");
    let ask = shipped_act("wisdel_token_t_1[bomb]", "CheckHostContainsBuff");
    let some = |all: bool| {
        let act = shipped_act("aphris_pc_t[with-draw]", "CheckHostContainsBuff");
        act.but("isAND", json!(all))
    };
    let [of_host, of_token] = [host, token].map(|id| b.put(id, Some(id), alone("mark")));
    assert!(!run(&mut b, host, of_host, std::slice::from_ref(&mark)));
    assert!(run(&mut b, token, of_token, &[mark]));
    let kept = [1, 2].map(|uid| {
        let buffs = &b.card(b.find_card(LOCAL, uid).unwrap()).buffs;
        buffs
            .iter()
            .map(|buff| buff.key.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(kept, [vec!["mark".to_owned()], vec![]]);

    let asks = std::slice::from_ref(&ask);
    assert!(!run(&mut b, token, of_token, asks));
    b.put(host, Some(host), alone("wisdel_t_1"));
    assert!(run(&mut b, token, of_token, asks));
    assert!(!run(&mut b, host, of_host, asks));
    b.put(host, Some(host), alone("aphris_sk1"));
    assert!(run(&mut b, token, of_token, &[some(false)]));
    assert!(!run(&mut b, token, of_token, &[some(true)]));
    // One without any key finds none, not all of them.
    let none = some(true).but("_buffKeys", json!([]));
    assert!(!run(&mut b, token, of_token, &[none]));
}

/// 336DE2C: the first base of Nasti has the next one built on a free tile beside it.
#[test]
fn a_base_of_nasti_builds_the_next_one_on_a_free_tile_beside_it() {
    let mut party = input(&[("char_4212_nasti", 1, (4, 5), 1)]);
    party.operations.clear();
    let m = &mut party.squad[0];
    (m.card, m.phase, m.skill, m.skill_level) = (0x8000_0003, 1, 1, 7);
    let mut r = Run::load(&DATA.0, "main_00-01", &DATA.1, &party).unwrap_or_else(|e| panic!("{e}"));
    r.initial = r.cap;
    r.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(r);
    let c = b.find_card(LOCAL, 0x4000_0003).unwrap();
    deploy(&mut b, 0x8000_0003, WALL);
    let before = (b.card(c).stock, b.card(c).state, b.card(c).deployed);
    eprintln!("{before:?} {:?}", b.card_data(c).member);
    let p = Spawn {
        free: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(first)) = b.spawn_card(c, ROAD, 3, p) else {
        panic!("no base");
    };
    for _ in 0..20 {
        b.on_tick(|_, _| {});
        let all: Vec<_> = b
            .tokens(b.fetch_host(first).unwrap())
            .map(|id| (id, b.root_tile(id), b.unit(id).mode_index()))
            .collect();
        eprintln!(
            "{} {all:?} {:?}",
            b.fixed_frame_cnt(),
            (b.card(c).stock, b.card(c).state, b.card(c).deployed)
        );
    }
    panic!("look");
}
