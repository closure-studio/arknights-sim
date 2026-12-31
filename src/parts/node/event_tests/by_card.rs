//! Card buffs that a card gives and takes back, and the units next to their source.
use super::*;
use crate::engine::CardRef;
use crate::entity::card::Lifetime;

const MARK: &str = "slent2_e_003_t2[mark]";

fn keys(b: &Battle, c: CardRef) -> Vec<&str> {
    b.card(c).buffs.iter().map(|x| x.key.as_str()).collect()
}

#[test]
fn a_card_marks_that_of_the_holder_and_takes_only_its_own_marks_back() {
    let raw = row("slent2_e_003_t2", "CreateCardBuffBySourceCard");
    let mark = checked_node(raw.clone(), "_cardBuffKey");
    let finish = node(
        "slent2_e_003_t2[self]",
        "FinishCardBuffByCard",
        "_exceptOwner",
    );
    let (mut b, id, other, mut s) = owner();
    let (mine, theirs) = (b.card_of(id).unwrap(), b.card_of(other).unwrap());
    let before = [mine, theirs].map(|c| b.card(c).buffs.len());
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "own", V::Number(3.));
    // It hangs on `other`, and `id` gave it.
    let given = attach(&mut b, other, id);
    let back = attach(&mut b, id, id);
    s.buff = Some(given);
    assert!(b.run_actions(&mark, Some(&h), BUFF, &mut s));
    assert_eq!(b.card(mine).buffs.len(), before[0]);
    let item = b.card(theirs).buffs.last().unwrap();
    assert_eq!(item.key, MARK);
    assert_eq!(item.uid, Some(b.character(id).card_uid));
    assert_eq!(item.stack_key, "char_201_moeshd");
    assert!(item.source.is_none() && item.life == Lifetime::Permanent);
    assert_eq!(item.board.number("own"), Some(3.));
    // The card of `other` gave none.
    assert!(b.run_actions(&finish, None, BUFF, &mut s));
    assert_eq!(keys(&b, theirs).last(), Some(&MARK));
    s.buff = Some(back);
    assert!(b.run_actions(&finish, None, BUFF, &mut s));
    assert_eq!(b.card(theirs).buffs.len(), before[1]);
    // The toggle, not the key, names the buff; without it the key is that of the source.
    let mut plain = raw.clone();
    plain["_useCardBuffKey"] = json!(false);
    s.buff = Some(given);
    let plain = load(json!([plain])).unwrap();
    assert!(b.run_actions(&plain, Some(&h), BUFF, &mut s));
    assert_eq!(keys(&b, theirs).last(), Some(&"char_201_moeshd"));
}

#[test]
fn the_owner_keeps_its_own_mark_when_it_is_left_out() {
    // Both are the holder, as for pepe.
    let own = node("pepe_e_003_tr", "CreateCardBuffBySourceCard", "_sourceType");
    let key = "legion_trap_cdshielda_card_buff";
    let raw = row(key, "FinishCardBuffByCard");
    let others = load(json!([raw])).unwrap();
    let mut raw = raw;
    raw["_exceptOwner"] = json!(false);
    let all = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let mine = b.card_of(id).unwrap();
    let before = b.card(mine).buffs.len();
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&own, Some(&h), BUFF, &mut s));
    assert!(b.card(mine).buffs.last().unwrap().life == Lifetime::Next);
    assert!(b.run_actions(&others, None, BUFF, &mut s));
    assert_eq!(b.card(mine).buffs.len(), before + 1);
    assert!(b.run_actions(&all, None, BUFF, &mut s));
    assert_eq!(b.card(mine).buffs.len(), before);
}

#[test]
fn a_deployed_card_fails_the_node_that_asks_for_one_in_the_hand() {
    let mut raw = row("slent2_e_003_t2", "CreateCardBuffBySourceCard");
    raw["_filterIsInHand"] = json!(true);
    let hand = load(json!([raw.clone()])).unwrap();
    let (mut b, id, other, mut s) = owner();
    let theirs = b.card_of(other).unwrap();
    let before = b.card(theirs).buffs.len();
    let h = b.boards.insert(Blackboard::default());
    s.buff = Some(attach(&mut b, other, id));
    assert!(!b.in_hand(theirs));
    assert!(!b.run_actions(&hand, Some(&h), BUFF, &mut s));
    assert_eq!(b.card(theirs).buffs.len(), before);
    raw["_lifeType"] = json!("HOLD_BY_BUFF");
    let error = load(json!([raw])).unwrap_err().to_string();
    assert!(error.contains("_lifeType"), "{error}");
}

#[test]
fn cerberus_needs_another_living_ally_beside_it() {
    let raw = row("cerber_e_003[t_2]", "CheckOtherCharacterInRange");
    let beside = checked_node(raw.clone(), "_rangeId");
    let (mut b, id, other, mut s) = owner();
    // They stand at (3, 5) and (4, 5), and x-5 is a cross of one tile.
    s.source = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    assert!(b.run_actions(&beside, None, BUFF, &mut s));
    let mut alone = raw.clone();
    alone["_rangeId"] = json!("0-1");
    let alone = load(json!([alone])).unwrap();
    assert!(!b.run_actions(&alone, None, BUFF, &mut s));
    let mut unnamed = raw;
    unnamed["_rangeId"] = json!("");
    let unnamed = load(json!([unnamed])).unwrap();
    assert!(!b.run_actions(&unnamed, None, BUFF, &mut s));
    // An enemy on the next tile is of another side.
    let enemy = moving_enemy(&mut b);
    b.set_position(enemy, b.grid(other).center());
    b.unit_mut(other).hp = Fp::from(0);
    assert!(b.alive(enemy) && !b.alive(other));
    assert!(!b.run_actions(&beside, None, BUFF, &mut s));
}
