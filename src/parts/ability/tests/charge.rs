use super::casts::strike;
use super::*;
use crate::entity::ComponentKey;

// Isolate the shipped logic components: the presentation sibling is a separate, unregistered part.
fn caster(key: &str, root: &str, emitters: usize) -> (BattleController, AbilityRef, InstanceId) {
    let mut shipped = Shipped::open();
    let main = "MultiChargeRangedAttack";
    for _ in 0..emitters {
        shipped.drop(Character, key, "MultiChargeUberEffectEmitter");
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
        op.combat.assigned.push((own, data(&[("times", 2.)])));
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

// 302C150, 302C4E4, 3022300. Only reaching the spell earns a shot, not starting the cast.
#[test]
fn charge_spell_and_release_use_the_trait_and_its_reactor() {
    for (key, root, emitters) in [
        ("char_469_indigo", "AbilityChargeableGroup", 10),
        ("char_338_iris", "ChargeRangedAttack", 3),
    ] {
        let (mut b, a, target) = caster(key, root, emitters);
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
