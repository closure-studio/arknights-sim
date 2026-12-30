use super::*;
use crate::entity::Element;

#[test]
fn coldshot_trait_blackboard_assign_calculate_and_check() {
    let assign = checked_node(
        row("coldst_attack[set_reload_1]", "AssignValueToTraitBB"),
        "_targetType",
    );
    let calc_trait = checked_node(
        row("coldst_tr_add", "CalculateTraitAbilityBlackboard"),
        "_targetType",
    );
    let calc_node = checked_node(
        row("coldst_s_2[reload]", "CalculateTraitAbilityBlackboard"),
        "_targetType",
    );
    let check = checked_node(
        row("coldst_attack[flag_reset]", "CheckTraitAbilityBlackboard"),
        "_targetType",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_445_wscoot", 0, 3);
    let a = b.own_trait_ability(id).unwrap();
    let trait_bb = b.ability(&a).board.clone();
    // AssignValueToTraitBB writes RELOAD_FLAG = 1.0 onto the trait ability board.
    assert!(b.run_actions(&assign, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&trait_bb)).number("RELOAD_FLAG"), Some(1.));
    // Counterexample: non-character target fails without modifying the trait board.
    let enemy = moving_enemy(&mut b);
    let mut enemy_snap = s.clone();
    enemy_snap.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&assign, None, BUFF, &mut enemy_snap));
    // CalculateTraitAbilityBlackboard: trait + trait (cnt + extra_add) and CheckTraitAbilityBlackboard (cnt <= max_cnt).
    b.write(Some(&trait_bb), "cnt", V::Number(2.));
    b.write(Some(&trait_bb), "max_cnt", V::Number(3.));
    b.write(Some(&trait_bb), "extra_add", V::Number(2.));
    let node_bb = b.boards.insert(Blackboard::default());
    b.write(Some(&node_bb), "reload_interval", V::Number(-0.5));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    assert!(b.run_actions(&calc_trait, Some(&node_bb), BUFF, &mut s));
    assert_eq!(b.board(Some(&trait_bb)).number("cnt"), Some(4.));
    // Counterexample: cnt (4) > max_cnt (3) fails the LE check.
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    // Node-board subtraction (ON_BUFF_FINISH has _isSub: true: 1.0 - (-0.5) = 1.5).
    b.write(Some(&trait_bb), "reload_interval", V::Number(1.0));
    assert!(b.run_actions(&calc_node, Some(&node_bb), BUFF, &mut s));
    assert_eq!(
        b.board(Some(&trait_bb)).number("reload_interval"),
        Some(1.5)
    );
}

#[test]
fn botany_check_target_ep_is_full_specific_and_any() {
    let mut raw = row("botany_s1_extra", "CheckTargetEpIsFull");
    let specific = checked_node(raw.clone(), "_elementType");
    raw["_elementType"] = json!("NONE");
    let any = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let max = b.max_ep(enemy);
    // All elements start full -> both specific and NONE pass.
    assert!(b.run_actions(&specific, None, BUFF, &mut s));
    assert!(b.run_actions(&any, None, BUFF, &mut s));
    // Counterexample: depleting Water by 1 fails both Water and NONE.
    b.unit_mut(enemy).ep.set(Element::Water, max - Fp::from(1));
    assert!(!b.run_actions(&specific, None, BUFF, &mut s));
    assert!(!b.run_actions(&any, None, BUFF, &mut s));
    // Restoring Water while depleting Fire: specific Water passes, NONE still fails.
    b.unit_mut(enemy).ep.set(Element::Water, max);
    b.unit_mut(enemy).ep.set(Element::Fire, max - Fp::from(1));
    assert!(b.run_actions(&specific, None, BUFF, &mut s));
    assert!(!b.run_actions(&any, None, BUFF, &mut s));
}

#[test]
fn snhunt_check_enemy_is_stay_still_states() {
    use crate::engine::EnemyState;
    let list = checked_node(row("snhunt_2[atk_up]", "CheckEnemyIsStayStill"), "_target");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    // Moving enemy (not hanging) -> false.
    b.request_state(enemy, EnemyState::Move as i32);
    b.enemy_mut(enemy).hanging = false;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    // Counterexample: same Move state with hanging = true -> true.
    b.enemy_mut(enemy).hanging = true;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    // Non-moving stun state -> true; Born/Unbalance/Blink/Reborn -> false.
    b.enemy_mut(enemy).hanging = false;
    b.request_state(enemy, EnemyState::Stun as i32);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    for state in [EnemyState::Blink, EnemyState::Unbalance, EnemyState::Born] {
        b.request_state(enemy, state as i32);
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
    // Character (non-Enemy, non-Trap) -> false.
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn coldshot_deploys_reload_cooldown_and_hunter_bullet_trigger() {
    let (mut b, id, _) = w3_r3::deployed("char_4104_coldst", 0, 4);
    let ta =
        crate::parts::node::calculation::trait_ability(&b, id).expect("coldshot has trait ability");
    let trait_bb = b.ability(&ta).board.clone();
    // Find Coldshot's ReloadAnimatedAbility among her parts.
    let reload = b
        .unit(id)
        .parts
        .iter()
        .find(|a| b.ability(a).name == "ReloadAnimatedAbility")
        .cloned()
        .expect("coldshot has ReloadAnimatedAbility");
    let raw_bat = b
        .unit(id)
        .attributes
        .raw
        .get(crate::engine::Attribute::BaseAttackTime);
    b.write(Some(&trait_bb), "reload_interval", V::Number(0.5));
    b.cast_start(&reload);
    assert_eq!(
        b.cooldown(&reload),
        Fp::from_float(raw_bat.as_float()) + Fp::from_float(0.5)
    );
    // Counterexample: changing reload_interval changes ReloadAnimatedAbility cooldown at cast_start.
    b.write(Some(&trait_bb), "reload_interval", V::Number(-0.25));
    b.cast_start(&reload);
    assert_eq!(
        b.cooldown(&reload),
        Fp::from_float(raw_bat.as_float()) + Fp::from_float(-0.25)
    );
    // Coldshot's mode trigger is a GroupTrigger over HunterBulletTriggers; test the
    // HunterBulletTrigger directly (attack trigger: FULL/HAS_BULLET_BUT_NOT_FULL, RELOAD_FLAG == 0).
    let trigger = b
        .unit(id)
        .triggers
        .iter()
        .find(|t| {
            let dbg = format!("{:?}", b.trigger(t).class);
            dbg.contains("HunterBullet")
                && dbg.contains("check_reload: true")
                && dbg.contains("reload_flag: 0")
        })
        .cloned()
        .expect("coldshot has HunterBulletTrigger with reload_flag 0");
    let enemy = moving_enemy(&mut b);
    let pos = b.ability_position(id);
    b.enemy_mut(enemy).place((pos.0 + 1., pos.1));
    b.write(Some(&trait_bb), "RELOAD_FLAG", V::Number(0.));
    b.write(Some(&trait_bb), "max_cnt", V::Number(6.));
    b.write(Some(&trait_bb), "cnt", V::Number(0.));
    assert!(!b.search_trigger(&trigger, true));
    // Counterexample: with ammo > 0 and RELOAD_FLAG == 0, HunterBulletTrigger finds the enemy;
    // setting RELOAD_FLAG = 1 blocks it again.
    b.write(Some(&trait_bb), "cnt", V::Number(1.));
    assert!(b.search_trigger(&trigger, true));
    b.write(Some(&trait_bb), "RELOAD_FLAG", V::Number(1.));
    assert!(!b.search_trigger(&trigger, true));

    // 2B47C60: replacing the trait slot only affects a new lookup after Reset.
    let index = b.unit(id).parts.iter().position(|a| a == &ta).unwrap();
    let other = b.ability(&reload).board.clone();
    b.write(Some(&other), "cnt", V::Number(1.));
    b.write(Some(&other), "max_cnt", V::Number(6.));
    b.write(Some(&other), "RELOAD_FLAG", V::Number(0.));
    b.unit_mut(id).parts[index] = reload.clone();
    assert!(!b.search_trigger(&trigger, true));
    b.bind_trigger(&trigger, &b.targeting(&reload));
    assert!(b.search_trigger(&trigger, true));
}

#[test]
fn snhunt_projectiles_share_the_last_launch_attack_only_without_a_source() {
    use crate::engine::{Attribute, action::FROM_ABILITY, context::AttackInfo};
    use crate::entity::{AbilityEvent, DamageType, ProjectileEvent};

    let (mut b, owner, mut s) = w3_r3::deployed("char_4211_snhunt", 0, 4);
    let target = moving_enemy(&mut b);
    let a = b
        .unit(owner)
        .parts
        .iter()
        .find(|a| b.ability(a).name == "AnimatedActionToTargetAbility")
        .unwrap()
        .clone();
    let actions = b.event_actions(&a, AbilityEvent::SpellOn).unwrap();
    let board = b.ability(&a).board.clone();
    s.ability = Some(a);
    s.target = Some(target);
    let shots = [100, 200].map(|atk| {
        b.unit_mut(owner).overwrite(Attribute::Atk, Fp::from(atk));
        let before = b.shots();
        let emit = actions.node(1);
        assert!(emit.execute(&mut b, Some(&board), FROM_ABILITY, &mut s));
        let shot = b.shots().into_iter().find(|p| !before.contains(p)).unwrap();
        (shot.lock(&b).unwrap(), b.unit(owner).atk())
    });
    assert_ne!(shots[0].1, shots[1].1);
    b.unit_mut(owner).overwrite(Attribute::Atk, Fp::from(300));
    let shot = shots[0].0;
    let event = ProjectileEvent::HitObject;
    for (by, atk) in [(Some(owner), b.unit(owner).atk()), (None, shots[1].1)] {
        let mut fork = b.clone();
        if by.is_none() {
            fork.shot_mut(shot).source = ObjectPtr::NULL;
        }
        let scale = fork.fp(Some(&fork.shot(shot).payload.board), "atk_scale", 1.);
        let info = AttackInfo::new(atk, DamageType::Physical, scale);
        let expected = b.unit(target).calculate(&info, by.map(|id| b.unit(id)));
        assert!(expected > Fp::from(0));
        let before = fork.unit(target).hp;
        fork.run_shot_actions(shot, event, Some(target));
        assert_eq!(before - fork.unit(target).hp, expected);
    }
}

#[test]
fn fuze_skill2_trigger_and_ranged_attack() {
    let (mut b, id, _) = w3_r3::deployed("char_4126_fuze", 1, 3);
    // Fuze S2 trigger is loaded from skchr_fuze_2 through the real skill loader.
    let trigger = b
        .unit(id)
        .triggers
        .iter()
        .find(|t| format!("{:?}", b.trigger(t).class).contains("FuzeSkill2"))
        .cloned()
        .expect("fuze S2 has FuzeSkill2Trigger");
    // Facing DOWN (direction 2) from (3, 5): tile 1 ahead is (2, 5) (lowland, no shelter trap),
    // tile 2 ahead is (1, 5) (WALK-passable) -> trigger must return false.
    assert!(!b.search_trigger(&trigger, true));
    // Counterexample: marking tile (2, 5) as highland makes the exact same search succeed.
    let p1 = crate::stage::GridPosition { row: 2, col: 5 };
    let mut tile = b.tile(p1).clone();
    tile.highland = true;
    b.try_tile(p1, tile, true);
    assert!(b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), Some(id));
    // FuzeSkill2RangedAttack: cast_start builds 5 targets across WALK-passable tiles 2 ahead;
    // cast_on_targets launches a projectile on each hit.
    let attack = b
        .unit(id)
        .parts
        .iter()
        .find(|a| b.ability(a).name == "FuzeSkill2RangedAttack")
        .cloned()
        .expect("fuze S2 has FuzeSkill2RangedAttack");
    b.cast_start(&attack);
    let before = b.shots().len();
    for i in 0..5 {
        assert!(b.cast_on_targets(&attack, &crate::entity::Effects::default()));
        let shots = b.shots();
        assert_eq!(shots.len(), before + i + 1);
        let projectile = shots.last().unwrap().lock(&b).unwrap();
        let index = b.shot(projectile).movement.unwrap();
        let motion: &crate::parts::projectile::movement::Motion =
            b.shot_part(crate::entity::PartRef { projectile, index });
        assert_eq!(motion.origin, [5., 1.5, -0.2]);
        assert_eq!(motion.target, [4.5 + 0.25 * i as f32, 1., 0.]);
    }
}
