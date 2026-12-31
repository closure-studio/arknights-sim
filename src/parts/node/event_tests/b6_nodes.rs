use super::*;
use crate::engine::{Attribute, CardRef};
use crate::entity::card::{CardBuff, CardState, Lifetime};
use crate::entity::{AbilityBuff, BuffData, Searches};
use crate::parts::behaviour::counter::Count;
use b1_nodes::{advance, hosted};
use std::sync::Arc;

pub(super) fn another(b: &mut Battle, first: InstanceId) -> InstanceId {
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let main = crate::engine::scheduler::MAIN;
    b.spawn_with_route(main, "enemy_1000_gopro_2", route, &Default::default())
        .unwrap()
}

/// A buff whose masks bring the SLEEPING combination or the immunity to it.
fn sleep(b: &mut Battle, id: InstanceId, immune: bool) {
    let plain = crate::engine::Buff {
        key: "sleep".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let mut data: BuffData = plain.into();
    if immune {
        data.masks.combo_immunes = 1;
    } else {
        data.masks.combos = 1;
    }
    let given = AbilityBuff {
        data: Arc::new(data),
        board: Default::default(),
    };
    b.new_buff(id, Some(id), &given, None).unwrap();
}

#[test]
fn titi_links_the_next_enemy_awake_and_none_that_cannot_sleep() {
    let line = "titi_s_3[effect_line]";
    let raw = BTreeMap::from([(line.to_owned(), template(line))]);
    let (list, loaded) = load_among(
        &raw,
        json!([row("titi_s_3[dmg_ticker]", "CreateBuffInCircleRange")]),
        &mut None,
    );
    let list = list.unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    let anchor = moving_enemy(&mut b);
    let (one, two) = (another(&mut b, anchor), another(&mut b, anchor));
    // The circle finds the new ones once they have left their birth.
    for _ in 0..30 {
        let at = b.ability_position(anchor);
        for id in [one, two] {
            b.set_position(id, at);
        }
        b.on_tick(|_, _| {});
    }
    b.unit_mut(two)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    s.buff = Some(attach(&mut b, anchor, id));
    let linked = |mut b: Battle| {
        let mut s = s.clone();
        let h = b.boards.insert(Blackboard::default());
        let from = b.trace().unwrap().len();
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        // Its own first event may already end it.
        let given: Vec<_> = b.trace().unwrap()[from..]
            .iter()
            .filter_map(|r| match &r.event {
                crate::trace::Event::BuffNew { key, uid, .. } if key == line => Some(*uid),
                _ => None,
            })
            .collect();
        [anchor, one, two].map(|id| given.contains(&b.instance_uid(id)))
    };
    assert_eq!(linked(b.clone()), [false, false, true]);
    // Asleep it comes last, whatever its hatred.
    let mut asleep = b.clone();
    sleep(&mut asleep, two, false);
    assert_eq!(linked(asleep.clone()), [false, true, false]);
    // Immune, the other is no candidate, and the sleeper is.
    sleep(&mut asleep, one, true);
    assert_eq!(linked(asleep), [false, false, true]);
}

#[test]
fn an_affecting_magazine_with_a_spent_round_comes_before_the_newest() {
    use crate::stage::prefab::shipped::shipped_selector;
    let (mut b, id, _) = w3_r3::deployed("char_402_tuye", 1, 4);
    let first = moving_enemy(&mut b);
    let newest = another(&mut b, first);
    let mut searches = Searches::default();
    let slot = shipped_selector("skill/skchr_rmixer_1", -2442329197482112262, &mut searches);
    b.unit_mut(first).searches = searches.into();
    b.set_up_searches(first);
    let sel = b.unit(first).selectors[slot.0].clone();
    b.selector_mut(&sel).given.most = 1;
    let pick = |b: &Battle| {
        let mut b = b.clone();
        let mut found = vec![id, newest];
        let class = b.selector(&sel).class.clone();
        class.post_filter(&mut b, &sel, &mut found);
        found[0]
    };
    let cost = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(cost);
    assert!(b.cast_skill(id, false));
    advance(&mut b, 3);
    assert!(b.skill_affecting(id));
    let a = b.unit(id).parts[b.skill(id).extra[0].0].clone();
    let i = b.behaviour_index::<Count>(&a).unwrap();
    // A full magazine has nothing to take back.
    b.behaviour_mut::<Count>(&a, i).used = 0;
    assert_eq!(pick(&b), newest);
    b.behaviour_mut::<Count>(&a, i).used = 1;
    assert_eq!(pick(&b), id);
    let mut other = b.clone();
    other.behaviour_mut::<Count>(&a, i).ready_to_reset = true;
    assert_eq!(pick(&other), newest);
    let mut other = b.clone();
    other.behaviour_mut::<Count>(&a, i).recover_limit = Some(0);
    assert_eq!(pick(&other), newest);
    let main = b.main_skill(id);
    b.stop_affect(&main);
    b.behaviour_mut::<Count>(&a, i).used = 1;
    assert_eq!(pick(&b), newest);
}

fn give(b: &mut Battle, c: CardRef, keys: [&str; 2]) {
    for key in keys {
        b.add_card_buff(
            c,
            CardBuff {
                checker: None,
                key: key.into(),
                board: Blackboard::default(),
                ratio: false,
                owner: ObjectPtr::NULL,
                stack_key: String::new(),
                advance: 0,
                uid: None,
                source: None,
                life: Lifetime::Permanent,
            },
        );
    }
}

#[test]
fn a_buff_key_ends_on_the_card_of_the_other_one() {
    let key = "svash2_s[token_cost_reduce]";
    let list = node(key, "FinishTokenCardBuffByKey", "_sourceType");
    for linked in [true, false] {
        let (mut b, token, host, mut s) = hosted(("char_400_weedy", 2), linked);
        let cards = [host, token].map(|id| b.card_of(id).unwrap());
        for c in cards {
            b.card_mut(c).buffs.clear();
            give(&mut b, c, [key, "other"]);
        }
        let keys = |b: &Battle| cards.map(|c| b.card(c).buffs.len());
        // The token without its host finds no card.
        s.buff = Some(attach(&mut b, token, token));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), linked);
        assert_eq!(keys(&b), if linked { [1, 2] } else { [2, 2] });
        s.buff = Some(attach(&mut b, host, host));
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.card(cards[1]).buffs.len(), 1);
        assert_eq!(b.card(cards[1]).buffs[0].key, "other");
        let enemy = moving_enemy(&mut b);
        s.buff = Some(attach(&mut b, enemy, host));
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}

#[test]
fn a_card_state_is_that_of_the_unit_or_of_the_other_one() {
    let other = node("kalts2_s_3[indicator]", "FilterCardState", "_target");
    let own = node(
        "phatom_e_003_trait[token][remaining]",
        "FilterCardState",
        "_cardState",
    );
    let (mut b, token, host, mut s) = hosted(("char_400_weedy", 2), true);
    let (mine, its) = (b.card_of(host).unwrap(), b.card_of(token).unwrap());
    for (mine_is, its_is, by_own, by_other) in [
        (CardState::Respawning, CardState::Using, true, false),
        (CardState::Using, CardState::Respawning, false, true),
    ] {
        b.card_mut(mine).state = mine_is;
        b.card_mut(its).state = its_is;
        assert_eq!(b.run_actions(&own, None, BUFF, &mut s), by_own);
        assert_eq!(b.run_actions(&other, None, BUFF, &mut s), by_other);
    }
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, host));
    assert!(!b.run_actions(&own, None, BUFF, &mut s));
}

#[test]
fn phatom_casts_one_of_three_by_one_draw() {
    use crate::stage::AssetKind::Skill;
    let raw = token_projectile::prefab_node(Skill, "skchr_phatom_3", "RandomCastAbility");
    let mut single = raw.clone();
    single["_abilities"].as_array_mut().unwrap().truncate(1);
    let mut none = raw.clone();
    none["_abilities"] = json!([]);
    let [all, single, none] = [raw, single, none].map(|raw| load(json!([raw])).unwrap());
    let (mut b, id, _) = token_projectile::deploy("char_250_phatom", 2);
    advance(&mut b, 45);
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    let names = ["sluggish", "stun", "root"];
    let cast = |b: &mut Battle, list: &ActionList| {
        let before = b.random_imp().drawn;
        let mut own = b.clone();
        let h = own.boards.insert(Blackboard::default());
        let ran = own.run_actions(list, Some(&h), BUFF, &mut s.clone());
        let drawn = own.random_imp().drawn - before;
        let cast = names.map(|name| {
            let a = own.named_ability(id, name).unwrap();
            own.ability(&a).cast.active || own.cooldown(&a) > b.cooldown(&a)
        });
        b.random_imp().range_int(0, 100);
        (ran, drawn, cast)
    };
    let mut seen = [0; 3];
    for _ in 0..40 {
        let (ran, drawn, cast) = cast(&mut b, &all);
        assert!(ran);
        assert_eq!((drawn, cast.iter().filter(|&&on| on).count()), (1, 1));
        seen[cast.iter().position(|&on| on).unwrap()] += 1;
    }
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
    assert_eq!(cast(&mut b, &single), (true, 0, [true, false, false]));
    assert_eq!(cast(&mut b, &none), (false, 0, [false; 3]));
}
