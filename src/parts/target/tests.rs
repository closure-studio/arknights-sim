use crate::engine::{Attribute, BattleController, Fp, InstanceId, SelectorRef, edited_neighbours};
use crate::entity::Searches;
use crate::stage::prefab::shipped::shipped_selector;

fn selector(b: &mut BattleController, owner: InstanceId, key: &str, path: i64) -> SelectorRef {
    let mut searches = Searches::default();
    let slot = shipped_selector(key, path, &mut searches);
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    b.unit(owner).selectors[slot.0].clone()
}

#[test]
fn milu_prefers_lower_defence_before_hatred() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let a = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(a)).route.clone();
    let c = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    assert!(b.alive(c));
    let s = selector(
        &mut b,
        owner,
        "character/char_158_milu",
        -7823345818652210787,
    );
    let pick = |b: &mut BattleController| {
        let mut found = vec![c, a];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.unit_mut(c).overwrite(Attribute::Def, Fp::from(50));
    b.unit_mut(a).overwrite(Attribute::Def, Fp::from(49));
    assert!(b.hatred(c) > b.hatred(a));
    assert_eq!(pick(&mut b), [a]);
    b.unit_mut(a).overwrite(Attribute::Def, Fp::from(50));
    assert_eq!(pick(&mut b), [c]);
}

#[test]
fn mugnfu_approaches_the_nearest_character_with_block_capacity() {
    let (mut b, near, far) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    b.set_position(owner, (5., 2.));
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_4014_mugnfu",
        -557106199954827913,
    );
    let pick = |b: &mut BattleController| {
        let mut found = vec![owner, far, near];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(far).overwrite(Attribute::BlockCnt, Fp::from(1));
    assert_eq!(pick(&mut b), [near]);
    b.unit_mut(near).overwrite(Attribute::BlockCnt, Fp::from(0));
    assert_eq!(pick(&mut b), [far]);
    b.unit_mut(far).overwrite(Attribute::BlockCnt, Fp::from(0));
    assert!(pick(&mut b).is_empty());
}
