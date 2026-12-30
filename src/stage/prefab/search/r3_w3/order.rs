use super::*;
use crate::entity::{Masks, Provider};

#[test]
fn rope_uses_the_square_and_panda_the_forward_projection() {
    let (mut b, owner, a, c) = crowd();
    let (x, y) = b.ability_position(owner);
    b.unit_mut(owner).direction = 1;
    let rope = selector(&mut b, owner, "skill/skchr_rope_2", -88442289347173376);
    let panda = selector(&mut b, owner, "skill/skchr_panda_2", -7266491257859745050);
    b.set_position(a, (x + 1., y));
    b.set_position(c, (x, y + 2.));
    assert_eq!(pick(&mut b, &rope, &[a, c]), [c]);
    assert_eq!(pick(&mut b, &panda, &[a, c]), [c]);
    b.set_position(c, (x - 1., y + 2.));
    assert_eq!(pick(&mut b, &panda, &[a, c]), [a]);
    b.set_position(c, (x - 0.5, y));
    assert_eq!(pick(&mut b, &rope, &[a, c]), [a]);
}

#[test]
fn agoat_prioritizes_hp_then_lowest_ep_but_skips_recovery_at_full_hp() {
    use crate::entity::Element;
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "character/char_1016_agoat2", 7078754999802390403);
    for id in [a, c] {
        b.unit_mut(id).hp = b.unit(id).max_hp();
        let max = b.max_ep(id);
        b.unit_mut(id).ep.left.fill(max);
    }
    let max = b.max_ep(c);
    b.unit_mut(c).ep.set(Element::Fire, max / Fp::from(2));
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.unit_mut(a).hp = b.unit(a).max_hp();
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
    b.unit_mut(c).ep.recovering = true;
    assert!(pick(&mut b, &s, &[a, c]).is_empty());
    b.unit_mut(a).ep.left[0] = b.max_ep(a) - Fp::from(1);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.unit_mut(c).ep.recovering = false;
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn finlpp_rolls_before_discarding_the_full_health_candidates() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "character/char_385_finlpp", -4221965400094556943);
    let mut random = b.random_imp().clone();
    b.unit_mut(a).hp = b.unit(a).max_hp();
    b.unit_mut(c).hp = Fp::from(1);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    assert!(pick(&mut b, &s, &[a, c]).is_empty());
    for _ in 0..4 {
        random.value();
    }
    assert_eq!(b.random_imp().next(), random.next());
}

#[test]
fn nowell_prefers_a_resistable_buff_without_excluding_full_health() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_nowell_2", -3323107940199800840);
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    assert_eq!(pick(&mut b, &s, &[c]), [c]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    mark(&mut b, c, "frozen", vec![Flag::Frozen]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
}

#[test]
fn whispr_prefers_a_resistable_buff_even_at_full_health() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_whispr_1", -3560029752054722970);
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    assert!(pick(&mut b, &s, &[c]).is_empty());
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    mark(&mut b, c, "frozen", vec![Flag::Frozen]);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c, a]);
    mark(&mut b, a, "stun", vec![Flag::Stunned]);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a, c]);
}

#[test]
fn lfkght_checks_live_attack_and_lumen_checks_resistable_buffs() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1104_lfkght",
        -3104957843651994074,
    );
    b.unit_mut(a).overwrite(Attribute::Atk, Fp::from(800));
    b.unit_mut(c).overwrite(Attribute::Atk, Fp::from(700));
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.unit_mut(c).overwrite(Attribute::Atk, Fp::from(900));
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
    let s = selector(
        &mut b,
        owner,
        "character/char_4042_lumen",
        4481215411896100552,
    );
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(4);
    b.unit_mut(c).hp = b.unit(c).max_hp() / Fp::from(2);
    mark(&mut b, c, "frozen", vec![Flag::Frozen]);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
    mark(&mut b, a, "stun", vec![Flag::Stunned]);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.unit_mut(a).hp = b.unit(a).max_hp();
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn vvana_prefers_an_elite_and_dusk_an_unblocked_enemy() {
    let (mut b, owner, a, c) = crowd();
    let s = selector(
        &mut b,
        owner,
        "character/char_4098_vvana",
        -8644623181279302181,
    );
    b.enemy_mut(c).level_type = 1;
    assert_eq!(b.find_targets(&s).unwrap(), [c]);
    b.enemy_mut(c).level_type = 0;
    assert_eq!(b.find_targets(&s).unwrap(), [a]);
    let s = selector(
        &mut b,
        owner,
        "character/char_2015_dusk",
        5225649933794806728,
    );
    b.add_blockee(owner, a);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
    b.release_from_blocker(a);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
}

#[test]
fn erato_and_blemsh_prefer_sleep_before_mass_hatred_or_blocking() {
    let (mut b, owner, a, c) = crowd();
    let erato = selector(
        &mut b,
        owner,
        "character/char_4043_erato",
        4661314785995959320,
    );
    let normal = selector(
        &mut b,
        owner,
        "character/char_423_blemsh",
        -8966484943908287186,
    );
    let close = selector(
        &mut b,
        owner,
        "character/char_423_blemsh",
        -5732676419042259666,
    );
    b.unit_mut(a).overwrite(Attribute::MassLevel, Fp::from(5));
    b.unit_mut(c).overwrite(Attribute::MassLevel, Fp::from(1));
    let sleep = Masks {
        combos: 1,
        ..Default::default()
    };
    b.unit_mut(c).attributes.flags.add(Provider::State, &sleep);
    assert_eq!(pick(&mut b, &erato, &[a, c]), [c]);
    assert_eq!(b.find_targets(&normal).unwrap(), [c]);
    b.add_blockee(owner, a);
    assert_eq!(b.find_targets_at(&close, (100., 100.), None).unwrap(), [c]);
    b.unit_mut(c)
        .attributes
        .flags
        .remove(Provider::State, &sleep);
    assert_eq!(b.find_targets_at(&close, (100., 100.), None).unwrap(), [a]);
    b.release_from_blocker(a);
    assert_eq!(b.find_targets(&normal).unwrap(), [a]);
    assert_eq!(pick(&mut b, &erato, &[a, c]), [a]);
}
