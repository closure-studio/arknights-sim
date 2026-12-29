//! What a token does to its host, or in its place.
use super::super::ability_tests::input;
use super::super::buff_service_tests::alone;
use super::super::buff_tests::run_for;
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

/// 279AA00 starts the time of a card buff below zero, where it does not run out (279B2AC): only other nodes set one.
#[test]
fn a_limited_buff_on_the_card_of_the_host_has_no_time() {
    let mut b = start(linked(Policy::Default));
    deploy(&mut b, 1, ROAD);
    let token = deploy(&mut b, 2, WALL);
    let mark = shipped_act("phatom_e_003_trait[token]", "CreateCardBuffToMyHost");
    let own = b.put(token, Some(token), alone("mark"));
    assert!(run(
        &mut b,
        token,
        own,
        &[mark.but("_lifeType", json!("LIMITED"))]
    ));
    let host = b.find_card(LOCAL, 1).unwrap();
    assert_eq!(b.card(host).buffs.len(), 1);
    run_for(&mut b, 5);
    assert_eq!(b.card(host).buffs.len(), 1);
}

/// SpawnTokenByIdUseAbilitySelector.Execute 336DE2C, which a base of Nasti runs as soon as its first buff ends.
#[test]
fn a_base_of_nasti_builds_one_more_beside_it() {
    let mut party = input(&[("char_4212_nasti", 1, (3, 5), 1)]);
    party.operations.clear();
    let m = &mut party.squad[0];
    (m.card, m.phase, m.skill, m.skill_level) = (0x8000_0003, 2, 2, 7);
    let mut r = Run::load(&DATA.0, "main_00-01", &DATA.1, &party).unwrap();
    r.initial = r.cap;
    r.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(r);
    let host = deploy(&mut b, 0x8000_0003, ROAD);
    let first = GridPosition { row: 3, col: 6 };
    deploy(&mut b, 0x4000_0003, first);
    let bases = |b: &BattleController| {
        let all = b.tokens(host);
        all.map(|id| (b.root_tile(id).unwrap(), b.unit(id).mode_index()))
            .collect::<Vec<_>>()
    };
    assert_eq!(bases(&b), [(first, 0)]);
    // 336E3AC, 336E4B8: `_force` skips the look at what stands there, not the rules of the card.
    let base = b.tokens(host).next().unwrap();
    let c = b.find_card(LOCAL, 0x4000_0003).unwrap();
    let build = shipped_act(
        "nasti_nstbld[create_m3]",
        "SpawnTokenByIdUseAbilitySelector",
    );
    for fits in [true, false] {
        let mut b = b.clone();
        b.card_mut(c).condition.needs_target = !fits;
        let own = b.put(base, Some(base), alone("own"));
        let act = build.clone().but("_force", json!(true));
        let act = act.but("_checkTokenMaxDeployCnt", json!(false));
        run(&mut b, base, own, &[act.but("_addBuff", json!(false))]);
        assert_eq!(bases(&b).len(), 1 + usize::from(fits));
    }
    run_for(&mut b, 3);
    let [one, (at, mode)] = bases(&b)[..] else {
        panic!("{:?}", bases(&b));
    };
    assert!(b.game().unwrap().error.get().is_none());
    assert_eq!((one, mode), ((first, 0), 2));
    assert_eq!((at.row - first.row).abs() + (at.col - first.col).abs(), 1);
    assert_ne!(at, ROAD);
    // The new one starts in another mode and builds no third.
    run_for(&mut b, 30);
    assert_eq!(bases(&b).len(), 2);
}
