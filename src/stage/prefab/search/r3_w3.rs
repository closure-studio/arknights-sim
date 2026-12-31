use super::{Faults, shipped::Shipped};
use crate::engine::{
    Attribute, BattleController, Buff, Flag, Fp, InstanceId, RangeOptions, SelectorRef,
    TargetOptions, Validator, edited_neighbours,
};
use crate::entity::{Searches, Targeting};

mod b5;
mod filters;
mod order;

fn targeting() -> Targeting {
    Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: Some("0-1".into()),
            radius: 1.,
        },
    }
}

fn selector(b: &mut BattleController, owner: InstanceId, key: &str, path: i64) -> SelectorRef {
    selector_with(b, owner, key, path, &[])
}

fn selector_with(
    b: &mut BattleController,
    owner: InstanceId,
    key: &str,
    path: i64,
    changes: &[(&str, serde_json::Value)],
) -> SelectorRef {
    let mut searches = Searches::default();
    let slot = Shipped::sample(key, changes, |_, _, h| {
        let tiles = h.components[&h.ids[&path]].name.ends_with("TileSelector");
        Faults::read(|f| Ok(super::selector(f, h, Some(path), tiles)?.set_up(&mut searches)))
            .unwrap()
    });
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let s = b.unit(owner).selectors[slot.0].clone();
    b.reset_selector(&s, &targeting(), None);
    s
}

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}

fn crowd() -> (BattleController, InstanceId, InstanceId, InstanceId) {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let a = enemy(&b);
    let route = b.cursor(b.main_cursor(a)).route.clone();
    let c = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    for id in [a, c] {
        b.release_from_blocker(id);
        b.set_position(id, b.ability_position(owner));
        b.update_current_tile(id, false);
    }
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(2));
    (b, owner, a, c)
}

fn mark(b: &mut BattleController, id: InstanceId, key: &str, flags: Vec<Flag>) {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            flags,
            modifiers: vec![],
            lifetime: None,
        },
    )
    .unwrap()
    .unwrap();
}

fn pick(b: &mut BattleController, s: &SelectorRef, ids: &[InstanceId]) -> Vec<InstanceId> {
    let mut found = ids.to_vec();
    b.selector(s).class.clone().post_filter(b, s, &mut found);
    found
}

fn validator(key: &str, path: i64) -> Validator {
    Shipped::sample(key, &[], |_, _, h| {
        Faults::read(|f| {
            super::ability::read_validator(
                f,
                h,
                &h.components[&h.ids[&path]],
                None,
                &mut Vec::new(),
            )
        })
        .unwrap()
    })
}

#[test]
fn nasti_checks_the_first_attack_only_with_a_trigger() {
    let v = validator("token/token_10059_nasti_nstdef", -8420481283525163645);
    let (mut b, owner, target) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    b.ability_mut(&attack).range.id = Some("x-5".into());
    b.character_mut(target).category = 2;
    let mut checks = vec![];
    v.set_data(&Default::default(), &mut checks);
    let mut takes = |b: &mut BattleController| {
        b.checks_take(
            &v,
            &mut checks,
            &|b, o| Some(TargetOptions::bind(o, b, owner)),
            Some(owner),
            target,
            false,
        )
    };
    assert!(takes(&mut b));
    std::sync::Arc::make_mut(&mut b.unit_mut(owner).combat).modes[0].trigger = None;
    assert!(!takes(&mut b));
}

#[test]
fn mgcshp_requires_its_enable_buff_but_searches_without_it() {
    super::shipped::LEVEL_INPUTS
        .admit_enemy("enemy_1350_mgcshp")
        .unwrap();
    let (mut b, a, _) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    b.set_position(owner, b.ability_position(a));
    let mut searches = Searches::default();
    let slot = Shipped::sample("enemy/enemy_1350_mgcshp", &[], |_, _, h| {
        Faults::read(|f| Ok(super::any_trigger(f, h, 1895182204892208679)?.set_up(&mut searches)))
            .unwrap()
    });
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let t = b.unit(owner).triggers[slot.0].clone();
    b.reset_trigger(&t, &targeting());
    assert!(!b.search_trigger(&t, true));
    assert!(b.trigger_target(&t).is_some());
    mark(&mut b, owner, "enemy_mgcshp_enable_skill", vec![]);
    assert!(b.search_trigger(&t, true));
}

#[test]
fn oxi_failed_condition_still_searches_and_advances_the_ticker() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    b.set_position(id, b.ability_position(owner));
    let mut searches = Searches::default();
    let slot = Shipped::sample("character/char_4247_oxi", &[], |_, _, h| {
        Faults::read(|f| Ok(super::any_trigger(f, h, 3544113600965534359)?.set_up(&mut searches)))
            .unwrap()
    });
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let t = b.unit(owner).triggers[slot.0].clone();
    b.reset_trigger(&t, &targeting());
    assert!(!b.search_trigger(&t, true));
    assert_eq!(b.trigger_target(&t), Some(id));
    mark(&mut b, owner, "oxi_s_2_stack", vec![]);
    assert!(!b.search_trigger(&t, false));
    assert!(b.search_trigger(&t, true));
}

#[test]
fn haak_prefers_the_axis_even_behind_the_owner() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    b.set_position(owner, (5., 5.));
    b.unit_mut(owner).direction = 1;
    b.character_mut(a).tile = crate::stage::GridPosition { row: 5, col: 3 };
    b.character_mut(c).tile = crate::stage::GridPosition { row: 6, col: 5 };
    let s = selector(&mut b, owner, "skill/skchr_haak_3", -1090656356389232445);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.character_mut(a).tile.row += 1;
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
}

#[test]
fn cqbw_and_amiya_choose_by_current_hp_not_ratio() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    b.unit_mut(a).overwrite(Attribute::MaxHp, Fp::from(200));
    b.unit_mut(a).hp = Fp::from(200);
    b.unit_mut(c).hp = Fp::from(400);
    let high = selector(&mut b, owner, "skill/skchr_cqbw_3", -430861647055740508);
    let low = selector(&mut b, owner, "skill/skchr_amiya2_2", 1510359335885535221);
    assert_eq!(pick(&mut b, &high, &[c, a]), [c, a]);
    assert_eq!(pick(&mut b, &low, &[c, a]), [a]);
    b.unit_mut(c).hp = Fp::from(100);
    assert_eq!(pick(&mut b, &high, &[c, a]), [a, c]);
    assert_eq!(pick(&mut b, &low, &[c, a]), [c]);
}

#[test]
fn stmgun_launches_at_max_hp_but_the_projectile_takes_the_largest_ratio() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let launch = selector(
        &mut b,
        owner,
        "enemy/enemy_1273_stmgun",
        -977456806655086628,
    );
    let hit = selector(
        &mut b,
        owner,
        "projectile/projectile_enemy_stmgun_s",
        -2619586676952458298,
    );
    b.unit_mut(a).overwrite(Attribute::MaxHp, Fp::from(3000));
    b.unit_mut(c).overwrite(Attribute::MaxHp, Fp::from(1000));
    b.unit_mut(a).hp = Fp::from(100);
    b.unit_mut(c).hp = Fp::from(900);
    assert_eq!(pick(&mut b, &launch, &[a, c]), [a]);
    assert_eq!(pick(&mut b, &hit, &[a, c]), [c]);
    b.unit_mut(a).overwrite(Attribute::MaxHp, Fp::from(950));
    assert_eq!(pick(&mut b, &launch, &[a, c]), [c]);
    b.unit_mut(a).hp = Fp::from(950);
    assert_eq!(pick(&mut b, &hit, &[a, c]), [a]);
}
