use super::*;

#[test]
fn b4_cnnon_checks_its_named_bus_and_kills_only_the_last_hidden_passenger() {
    use crate::parts::ability::read::durbus::cannon;
    use crate::stage::{AssetKind::Projectile, prefab::shipped::Shipped};
    let (mut b, owner, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    cannon(&mut b, owner, id, &Shipped::open());
    let check = node(
        "cnnon_t[death]",
        "DurBusAbilityCheckPassengers",
        "_abilityName",
    );
    let board = b.boards.insert(Blackboard::default());
    let mut wrong = b.clone();
    wrong.write(Some(&board), "ability_name", V::String("missing".into()));
    assert!(!wrong.run_actions(&check, Some(&board), BUFF, &mut s));
    assert!(b.run_actions(&check, Some(&board), BUFF, &mut s));
    let mut raw = token_projectile::prefab_node(
        Projectile,
        "projectile_trap_cnnon_small_death",
        "DurBusAbilityKillPassengers",
    );
    let kill = checked_node(raw.clone(), "_killLastPassenger");
    raw["_killLastPassenger"] = json!(false);
    let skip = load(json!([raw])).unwrap();
    assert!(b.run_actions(&skip, Some(&board), BUFF, &mut s));
    assert!(b.alive(id));
    assert!(b.run_actions(&kill, Some(&board), BUFF, &mut s));
    assert!(!b.alive(id));
    assert!(!b.run_actions(&check, Some(&board), BUFF, &mut s));
    assert!(b.run_actions(&kill, Some(&board), BUFF, &mut s));
}

#[test]
fn b4_quicksand_shadow_requires_a_unit() {
    let list = node(
        "tile_quicksand[trigger_falldown]",
        "DynamicChangeUnitShadow",
        "_enableShadow",
    );
    let (mut b, _, _, mut s) = owner();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.target = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b4_parrot_checks_nearest_center_not_the_cached_tile() {
    let list = node(
        "parrot_m1_t[ThrowTrigger]",
        "CheckDistanceToTileCenter",
        "_condType",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    for (y, pass) in [(2.8, true), (2.7, false)] {
        b.set_position(enemy, (3.7, y));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
}

#[test]
fn b4_dsdevr_effect_needs_the_target_transform_even_when_disabled() {
    use crate::stage::prefab::colliders::enemy_tree;
    let (mut b, id, _, mut s) = owner();
    let mut raw = row("enemy_dsdevr_effect_controller", "EnableEffectTransform");
    for enabled in [true, false] {
        raw["_enabled"] = json!(enabled);
        let list = checked_node(raw.clone(), "_enabled");
        let combat = std::sync::Arc::make_mut(&mut b.unit_mut(id).combat);
        combat.tree = enemy_tree("enemy_1529_dsdevr");
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        std::sync::Arc::make_mut(&mut b.unit_mut(id).combat).tree = Default::default();
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}

#[test]
fn b4_dsdevr_refreshes_the_attack_limit_only_on_addressed_modes() {
    let (mut b, id, _, mut s) = owner();
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let mut searches = crate::entity::Searches::default();
    let slot = crate::stage::prefab::shipped::shipped_selector(
        "enemy/enemy_1529_dsdevr",
        6289596774412883492,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    b.ability_mut(&attack).selector = Some(sel.clone());
    let board = b.boards.insert(Blackboard::default());
    let mut raw = row("enemy_dsdevr_dsshtr_t", "ModifyAttackMaxTarget");
    let list = checked_node(raw.clone(), "_maxTarget");
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.selector(&sel).given.most, 1);
    b.write(Some(&board), "max_target", V::Number(3.));
    for (mode, expected) in [(99, 1), (0, 3)] {
        raw["_modeIndex"] = json!(mode);
        let list = load(json!([raw])).unwrap();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.selector(&sel).given.most, expected);
        let own = b.board(Some(&b.ability(&attack).board));
        assert_eq!(own.int("max_target"), Some(expected as i32));
    }
}
