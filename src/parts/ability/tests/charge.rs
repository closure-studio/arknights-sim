use super::casts::strike;
use super::*;
use crate::entity::ComponentKey;

fn caster(
    key: &str,
    root: &str,
    remove_emitter: bool,
) -> (BattleController, AbilityRef, InstanceId) {
    let mut shipped = Shipped::open();
    let main = "MultiChargeRangedAttack";
    if remove_emitter {
        let emitter = if root == "AbilityExChargeGroup" {
            "MultiExChargeUberEffectEmitter"
        } else {
            "MultiChargeUberEffectEmitter"
        };
        shipped.drop(Character, key, emitter);
    }
    let mut specs = shipped.ability(Character, key, root).unwrap().specs;
    let (mut b, id, _) = edited_neighbours(|run| {
        let op = &mut run.squad[0];
        let base = op.combat.abilities.len();
        for spec in &mut specs {
            for (child, _) in &mut spec.children {
                child.0 += base;
            }
        }
        let own = ComponentKey(base + specs.len() - 1);
        op.combat.abilities.extend(specs);
        op.combat
            .assigned
            .push((own, data(&[("times", 2.), ("times_2", 1.)])));
        op.own_trait = vec![own];
    });
    let target = b.enemies().next().unwrap().0;
    let a = attach_of(
        &shipped,
        &mut b,
        id,
        (Character, key, main),
        &[("atk_scale", 2.)],
    );
    (b, a, target)
}

#[test]
fn ex_charge_group_moves_both_reserves_and_checks_the_tag_at_release() {
    use crate::parts::ability::charge::consume_charge_times;
    for remove in [false, true] {
        let (mut b, a, target) = caster("char_4110_delphn", "AbilityExChargeGroup", remove);
        let id = b.ability_owner(&a);
        let group = b.own_trait_ability(id).unwrap();
        let children = &b.ability(&group).children;
        let child = children[0].0.clone();
        let other = children[1].0.clone();
        assert!(b.ability(&child).attached);
        assert!(!b.ability(&other).attached);
        for _ in 0..3 {
            b.ability_mut(&a).cooldown.make_ready();
            assert!(b.cast_on(&a, None, None, true));
            b.emit(UnitEvent::Attack, id, Arg::Nothing);
            frames(&mut b, 1);
            b.interrupt_ability(&a);
        }
        assert!(!b.always_trigger(&a));
        b.detach_ability(&a);
        assert!(!consume_charge_times(&mut b, &child));
        b.attach_ability(&other, id, false);
        assert!(consume_charge_times(&mut b, &other));
        b.detach_ability(&other);
        b.attach_ability(&a, id, false);
        assert!(b.always_trigger(&a));
        b.ability_mut(&a).cooldown.make_ready();
        assert!(b.cast_on(&a, None, None, true));
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 1);
        b.interrupt_ability(&a);
        for tagged in [false, true] {
            let mut fired = b.clone();
            if tagged {
                fired.enemy_mut(target).tags = vec!["sarkaz".into()].into();
            }
            let from = fired.trace().unwrap().len();
            strike(&mut fired, &a, target);
            let rows = &fired.trace().unwrap()[from..];
            let shots = rows.iter().filter(|r| matches!(r.event, Event::Launch { source, .. } if source == fired.instance_uid(id)));
            assert_eq!(shots.count(), 3 + usize::from(tagged));
            assert_eq!(consume_charge_times(&mut fired, &child), !tagged);
            assert!(!consume_charge_times(&mut fired, &child));
        }
    }
}

#[test]
fn b2_ebnhlz_first_token_attempt_is_free_each_cast() {
    use crate::parts::ability::charge::consume_charge_times;
    let (mut b, a, _) = caster("char_4046_ebnhlz", "AbilityExChargeGroup", false);
    let owner = b.ability_owner(&a);
    let charged = b.named_ability(owner, "ExChargeAttackDefault").unwrap();
    b.ability_mut(&a).cooldown.make_ready();
    assert!(b.cast_on(&a, None, None, true));
    b.emit(UnitEvent::Attack, owner, Arg::Nothing);
    frames(&mut b, 1);
    b.interrupt_ability(&a);
    let token = attach(
        &mut b,
        owner,
        (Skill, "skchr_ebnhlz_2", "EbnhlzS2SpawnTokenAbility"),
        &[],
    );
    let at = b.grid(owner);
    let effects = b.ability_effects(&token);
    b.cast_start(&token);
    b.cast_on_tile(&token, at, &effects);
    assert!(consume_charge_times(&mut b.clone(), &charged));
    for reset in [false, true] {
        let mut next = b.clone();
        if reset {
            next.cast_start(&token);
        }
        next.cast_on_tile(&token, at, &effects);
        assert_eq!(consume_charge_times(&mut next, &charged), reset);
    }
}

#[test]
fn ex_charge_rejects_a_link_to_the_group_instead_of_its_reactor() {
    let mut shipped = Shipped::open();
    let key = "char_4110_delphn";
    let main = "MultiChargeRangedAttack";
    shipped.ability(Character, key, main).unwrap();
    shipped.set(
        Character,
        key,
        (main, "_chargeAbility"),
        serde_json::json!([0, 2416990502198958835_i64]),
    );
    let err = shipped
        .ability(Character, key, main)
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("_chargeAbility"), "{err}");
}

// 302C150, 302C4E4, 3022300. Only reaching the spell earns a shot, not starting the cast.
#[test]
fn charge_spell_and_release_use_the_trait_and_its_reactor() {
    for (key, root, remove_emitter) in [
        ("char_469_indigo", "AbilityChargeableGroup", false),
        ("char_469_indigo", "AbilityChargeableGroup", true),
        ("char_338_iris", "ChargeRangedAttack", false),
    ] {
        let (mut b, a, target) = caster(key, root, remove_emitter);
        let id = b.ability_owner(&a);
        let store = b.own_trait_ability(id).unwrap();
        let child = b
            .ability(&store)
            .children
            .first()
            .map_or_else(|| store.clone(), |c| c.0.clone());
        let scale = |b: &BattleController| b.hit_state(&b.damage_node(&child).unwrap()).scale;
        assert_eq!(scale(&b), Fp::from(2));
        for count in 0..=2 {
            b.ability_mut(&a).cooldown.make_ready();
            assert_eq!(b.always_trigger(&a), count < 2);
            let mut fired = b.clone();
            let from = fired.trace().unwrap().len();
            strike(&mut fired, &a, target);
            let rows = &fired.trace().unwrap()[from..];
            let launched = rows.iter().filter(|r| matches!(r.event, Event::Launch { source, .. } if source == fired.instance_uid(id)));
            assert_eq!(launched.count(), 1 + count, "{key}");
            assert!(fired.always_trigger(&a));
            assert_eq!(b.cast_on(&a, None, None, true), count < 2);
            if count < 2 {
                assert_eq!(b.input_target(&a), Some(id));
                assert_eq!(b.anim_key(&a).as_deref(), Some("Attack_Charge"));
                assert!(b.always_trigger(&a));
                b.emit(UnitEvent::Attack, id, Arg::Nothing);
                frames(&mut b, 1);
                b.interrupt_ability(&a);
            }
        }
        b.detach_ability(&a);
        assert_eq!(scale(&b), Fp::from(1));
        b.attach_ability(&a, id, false);
        assert!(!b.always_trigger(&a));
    }
}
