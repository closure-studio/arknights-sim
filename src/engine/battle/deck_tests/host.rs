//! What a token does to its host, or in its place.
use super::super::buff_service_tests::alone;
use super::super::node_tests::run;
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
