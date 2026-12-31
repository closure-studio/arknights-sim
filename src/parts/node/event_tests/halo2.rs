//! char_1047_halo2: the link of her third skill, and the nodes and the order that come with it.
use super::*;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{Given, SelectorClass, SelectorRef};
use crate::entity::Aim;

#[test]
fn a_modifier_gives_the_value_that_it_began_with() {
    let list = node(
        "halo2_s_3_link",
        "AssignModifierOriginAtkToBB",
        "_blackboardKey",
    );
    let (mut b, id, _, mut s) = owner();
    s.modifier = Modifier::hp(Fp::from(70), ObjectPtr::new(&b, id));
    s.modifier.set_value(Fp::from(5));
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).number("value"), Some(70.));
}

#[test]
fn a_projectile_gives_its_row_before_its_column() {
    let raw = token_projectile::prefab_node(
        crate::stage::AssetKind::Projectile,
        "projectile_chr_halo2_s2",
        "AssignProjectileMapPosToBB",
    );
    let (row_key, col_key) = (raw["_rowKey"].clone(), raw["_colKey"].clone());
    let list = checked_node(raw, "_rowKey");
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let shot = crate::stage::prefab::shipped::Shipped::open();
    let shot = { shot }.projectile("projectile_crossbow").unwrap();
    s.projectile = b.launch(Launch {
        data: &shot,
        from: Origin::Ability(b.unit(id).modes[0].attack.clone().unwrap()),
        start: Aim::Fixed([4.25, 1.5, 0.]),
        target: Aim::Fixed([8., 1.5, 0.]),
    });
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    let at = |key: &Value| b.board(Some(&board)).number(key.as_str().unwrap());
    assert_eq!((at(&row_key), at(&col_key)), (Some(1.5), Some(4.25)));
}

#[derive(Debug)]
struct Found(Option<InstanceId>);
impl SelectorClass for Found {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 99,
            options: None,
            ratios: (None, None),
        }
    }
    fn find_targets(
        &self,
        _: &mut Battle,
        _: &SelectorRef,
        _: crate::math::Vec2,
    ) -> Option<Vec<InstanceId>> {
        Some(self.0.into_iter().collect())
    }
}

/// 3081540: whoever is found again keeps the buff, whoever is not loses it at the next interval.
#[test]
fn a_lock_follows_the_selector_from_interval_to_interval() {
    let (mut b, id, _) = w3_r3::deployed("char_1047_halo2", 2, 4);
    let mut parts = b.unit(id).parts.iter();
    let a = parts.find(|a| &*b.ability(a).meta.name == "LinkEnemy");
    let a = a.unwrap().clone();
    let linked = |b: &Battle, id| {
        let mut all = b.enabled_buffs(id, "halo2_s_3_link", By::Anyone);
        all.next().is_some()
    };
    let enemy = svash2::walker(&mut b, |_, _| true);
    let selector = b.ability(&a).selector.clone().unwrap();
    let targeting = b.targeting(&a);
    b.reset_selector(&selector, &targeting, None);
    let finds = |b: &mut Battle, who| {
        b.selector_mut(&selector).class = std::sync::Arc::new(Found(who));
    };
    finds(&mut b, Some(enemy));
    // Her second mode brings it; attached only now, its timer has not run yet.
    b.attach_ability(&a, id, false);
    let (none, step) = (Fp::from(0), Fp::from_float(0.04));
    b.tick_ability(&a, none);
    assert!(linked(&b, enemy));
    finds(&mut b, None);
    let mut gone = b.clone();
    for held in [true, true, false] {
        b.tick_ability(&a, step);
        assert_eq!(linked(&b, enemy), held);
    }
    assert!(linked(&gone, enemy));
    gone.detach_ability(&a);
    assert!(!linked(&gone, enemy));
}
