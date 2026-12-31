//! What a hit or a cast sets off beside the attack itself.
use super::casts::strike;
use super::checks::changed;
use super::funnels::{dealt, dummy, near, posted};
use super::spells::refusal;
use super::*;
use crate::engine::{Buff, Flag};

#[test]
fn a3_lumen_aura_keeps_a_typed_damage_node() {
    let from = (Skill, "skchr_lumen_1", "RangedAttack");
    let (mut b, id, _) = two();
    let a = attach(&mut b, id, from, &[]);
    assert!(b.damage_node(&a).is_some());
    let mut shipped = Shipped::open();
    shipped.set(from.0, from.1, (from.2, "_damageType"), json!(6));
    assert!(
        shipped
            .ability(from.0, from.1, from.2)
            .err()
            .unwrap()
            .to_string()
            .contains("_damageType")
    );
}

/// 32227B8, 2735208-2735310: ELEMENT takes HP, and only epDamageResistance reduces it.
#[test]
fn b3_ftshad_attack_deals_element_damage_to_hp() {
    let from = (AssetKind::Token, "trap_221_ftshad", "MeleeAttack");
    let pure = checks::changed(from, from.2, &[("_damageType", json!(3))]);
    for (shipped, resistance, lost) in [
        (&*SHIPPED, 0, 200),
        (&*SHIPPED, 20, 160),
        // 5 percent stay.
        (&*SHIPPED, 100, 10),
        (&pure, 20, 200),
    ] {
        let (mut b, id, target) = both();
        dummy(&mut b, target);
        b.overwrite_raw(id, Attribute::Atk, Fp::from(200), true);
        for (own, value) in [
            (Attribute::Def, 150),
            (Attribute::Res, 90),
            (Attribute::EpDamageResistance, resistance),
        ] {
            b.overwrite_raw(target, own, Fp::from(value), true);
        }
        let a = attach_of(shipped, &mut b, id, from, &[("atk_scale", 1.)]);
        let start = b.trace().unwrap().len();
        strike(&mut b, &a, target);
        near(&dealt(&b, id, target, start), &[lost as f32]);
    }
}

const BROWNB: (AssetKind, &str, &str) = (Character, "char_137_brownb", "BrownbTalent_1");

pub(super) fn give(b: &mut BattleController, id: InstanceId, key: &str, flags: Vec<Flag>) {
    let own = Buff {
        key: key.into(),
        lifetime: None,
        modifiers: Vec::new(),
        flags,
    };
    b.add_buff(id, None, own).unwrap().unwrap();
}
fn stack(b: &BattleController, id: InstanceId) -> i32 {
    b.unit(id).buffs.group_stack("brownb_t_1")
}

/// 314EA44: enemy_1235_dsbskr scales its attack by the talent of its name. Another name leaves the default, and so does
/// a talent whose ability has no data.
#[test]
fn an_attack_takes_its_scale_from_a_talent() {
    let from = (Enemy, "enemy_1235_dsbskr", "MeleeAttack");
    for (key, filled, scale) in [
        ("Combat", true, 2.),
        ("Attack", true, 1.),
        ("Combat", false, 1.),
    ] {
        let (mut b, id, _) = two();
        let target = b.enemies().next().unwrap().0;
        dummy(&mut b, target);
        let talent = b.talent_ability(id, 0).unwrap();
        b.unit_mut(id).talents[0].spec.key = key.into();
        let board = if filled {
            &[("atk_scale", 2.)][..]
        } else {
            &[]
        };
        b.give_ability(&talent, id, &data(board));
        let a = attach(&mut b, id, from, &[]);
        let start = b.trace().unwrap().len();
        strike(&mut b, &a, target);
        let atk = b.unit(id).atk().as_float();
        near(&dealt(&b, id, target, start), &[atk * scale]);
    }
}

/// 314EE54: the same behaviour on a non-attack must leave the cast alone.
#[test]
fn a_talent_scale_ignores_a_non_attack() {
    let (mut b, id, target) = both();
    let attack = SHIPPED
        .ability(Enemy, "enemy_1235_dsbskr", "MeleeAttack")
        .unwrap();
    let mut empty = SHIPPED
        .ability(Enemy, "enemy_6013_smith", "EmptyActiveAbility")
        .unwrap();
    let spec = empty.specs.last_mut().unwrap();
    spec.active = true;
    spec.behaviours = attack.specs.last().unwrap().behaviours.clone();
    assert!(!spec.behaviours.is_empty());
    let a = b.make_abilities(id, &empty.specs).pop().unwrap();
    b.give_ability(&a, id, &data(&[]));
    b.attach_ability(&a, id, false);
    cast(&mut b, &a, target);
    assert!(b.damage_node(&a).is_none());
}

/// 3116DD4: char_302_glaze can stun an enemy that has left its range when the shot hits. No dice are thrown for one in
/// it, or without a chance.
#[test]
fn a_hit_outside_the_range_can_stun() {
    for (chance, leaves, stuns) in [(1., true, 1), (1., false, 0), (0., true, 0)] {
        let mut b = posted("char_302_glaze", 2, 0, ((4, 5), 2));
        let from = loop {
            assert!(b.fixed_frame_cnt() < 3000);
            let from = b.trace().unwrap().len();
            frames(&mut b, 1);
            let mut rows = b.trace().unwrap()[from..].iter();
            if rows.any(|r| matches!(r.event, Event::Launch { .. })) {
                break from;
            }
        };
        let id = b.operators().next().unwrap().0;
        let target = b.enemies().next().unwrap().0;
        dummy(&mut b, target);
        let talent = b.talent_ability(id, 0).unwrap();
        b.assign_ability_board(&talent, "buff_prob", BlackboardValue::Number(chance));
        if leaves {
            b.enemy_mut(target).place((9., 0.));
        }
        frames(&mut b, 10);
        assert_eq!(dealt(&b, id, target, from).len(), 1);
        let rows = b.trace().unwrap()[from..].iter();
        let dice = rows.filter(|r| matches!(r.event, Event::Dice { .. }));
        assert_eq!((dice.count(), buffs(&b, target, "stun")), (stuns, stuns));
    }
    let from = (Character, "char_302_glaze", "EmptyAbility");
    refusal(from, "GlazeTalentAbilityTrigger", "_timing", json!(0));
}

/// 3116ECC: skill one extends the attack, but not the talent's selector.
#[test]
fn glaze_rolls_for_a_hit_in_the_extension_of_skill_one() {
    let mut b = posted("char_302_glaze", 2, 0, ((3, 2), 1));
    while b.enemies().next().is_none() || b.operators().next().is_none() {
        assert!(b.fixed_frame_cnt() < 3000);
        frames(&mut b, 1);
    }
    let id = b.operators().next().unwrap().0;
    let target = b.enemies().next().unwrap().0;
    dummy(&mut b, target);
    b.enemy_mut(target).place((6., 2.));
    b.change_own_sp(id, Fp::from(100), true);
    assert!(b.op_trig_skill(id, false, false));
    let start = b.trace().unwrap().len();
    for _ in 0..180 {
        frames(&mut b, 1);
        if !dealt(&b, id, target, start).is_empty() {
            break;
        }
    }
    assert_eq!(dealt(&b, id, target, start).len(), 1);
    assert_eq!(take_rolls(&mut b, start), [0.25]);
}

/// 30BEDCC: char_137_brownb has one more buff for each attack on the same enemy, up to the most of the talent and of
/// the skill (30BEBF8). Another enemy starts again.
#[test]
fn attacks_on_the_same_enemy_stack_until_another_is_hit() {
    for (extra, most) in [(None, 5), (Some(2.), 7)] {
        let mut b = posted("char_137_brownb", 2, 1, ((3, 5), 3));
        while b.operators().next().is_none() {
            frames(&mut b, 1);
        }
        let id = b.operators().next().unwrap().0;
        if let Some(extra) = extra {
            let board = Arc::make_mut(&mut b.skill_mut(id).board);
            board.put("max_stack_cnt", BlackboardValue::Number(extra));
            let talent = b.talent_ability(id, 0).unwrap();
            b.detach_ability(&talent);
            b.attach_ability(&talent, id, false);
        }
        // Each attack has two hits. Answers with whom it hits last and the stack after each hit.
        let hits = |b: &mut BattleController, count| {
            let (mut met, mut stacks) = (None, vec![]);
            while stacks.len() < count {
                assert!(b.fixed_frame_cnt() < 9000);
                let from = b.trace().unwrap().len();
                frames(b, 1);
                let hit = |enemy: &InstanceId| !dealt(b, id, *enemy, from).is_empty();
                let enemy = b.enemies().map(|(id, _)| id).find(hit);
                if let Some(enemy) = enemy {
                    b.unit_mut(enemy).hp = b.unit(enemy).max_hp();
                    met = Some(enemy);
                    stacks.push(stack(b, id));
                }
            }
            (met.unwrap(), stacks)
        };
        let (first, stacks) = hits(&mut b, 16);
        let climb: Vec<_> = (2..18).map(|n| most.min(n / 2)).collect();
        assert_eq!(stacks, climb);
        b.finish_me(first, Reason::Withdraw);
        let (_, stacks) = hits(&mut b, 4);
        assert_eq!(stacks, [1, 1, 2, 2]);
    }
}
/// 30BEDCC: whom it hits again after another is a new target as well.
#[test]
fn a_target_that_comes_back_starts_again() {
    let (mut b, one, other) = two();
    let id = b.enemies().next().unwrap().0;
    attach(&mut b, id, BROWNB, &[("max_stack_cnt", 9.)]);
    let a = attach(
        &mut b,
        id,
        (Enemy, "enemy_10027_vtsk", "MultiMeleeAttack"),
        &[],
    );
    b.ability_mut(&a).family = Family::Attack;
    let stacks = [one, one, other, one, one].map(|target| {
        strike(&mut b, &a, target);
        stack(&b, id)
    });
    assert_eq!(stacks, [1, 2, 1, 1, 2]);
}
/// `_onlyApplyOnFirstSpell`: an attack of char_137_brownb counts once. Without it each of three hits does, unless it
/// is one on its owner and `_ignoreOwnerAsTarget` is set, as for enemy_1590_muama.
#[test]
fn an_attack_of_several_hits_can_count_once() {
    let first = "_onlyApplyOnFirstSpell";
    let each = changed(BROWNB, BROWNB.2, &[(first, json!(0))]);
    let others = changed(
        BROWNB,
        BROWNB.2,
        &[(first, json!(0)), ("_ignoreOwnerAsTarget", json!(1))],
    );
    for (shipped, itself, count) in [
        (&*SHIPPED, false, 1),
        (&each, false, 3),
        (&others, false, 3),
        (&others, true, 0),
    ] {
        let (mut b, _, target) = two();
        let id = b.enemies().next().unwrap().0;
        attach_of(shipped, &mut b, id, BROWNB, &[("max_stack_cnt", 9.)]);
        let a = attach(
            &mut b,
            id,
            (Enemy, "enemy_10027_vtsk", "MultiMeleeAttack"),
            &[],
        );
        b.ability_mut(&a).family = Family::Attack;
        cast(&mut b, &a, if itself { id } else { target });
        for _ in 0..3 {
            b.emit(UnitEvent::Attack, id, Arg::Nothing);
            frames(&mut b, 10);
        }
        assert_eq!((b.ability(&a).cast.spells, stack(&b, id)), (3, count));
    }
    refusal(BROWNB, BROWNB.2, "_targetFamilyMask", json!(32));
}

/// 30BEAC8 has none for AddPassiveBuffs 268BA14, so nothing reads `_buffs`.
#[test]
fn a_stacking_talent_gives_no_buffs_as_it_is_attached() {
    let own = changed(
        BROWNB,
        BROWNB.2,
        &[("_buffs", json!([super::extras::plain("extra")]))],
    );
    let (mut b, id, _) = two();
    attach_of(&own, &mut b, id, BROWNB, &[("max_stack_cnt", 9.)]);
    assert_eq!(buffs(&b, id, "extra"), 0);
}

/// 3110AA8: a cast of skchr_texas2_2 starts with `Start_2` and ends with `Idle` from its start, unless its owner cannot
/// use abilities.
#[test]
fn a_cast_plays_the_clips_of_its_events() {
    for held in [false, true] {
        let (mut b, id, target) = both();
        b.unit_mut(id).clips = Shipped::clips("char_1028_texas2");
        let a = attach(&mut b, id, (Skill, "skchr_texas2_2", "MeleeAttack"), &[]);
        let clip = |b: &BattleController| {
            let play = b.unit(id).playback.as_ref().unwrap();
            (play.face.name.to_string(), play.elapsed)
        };
        let before = clip(&b);
        if held {
            give(&mut b, id, "held", vec![Flag::Stunned]);
        }
        cast(&mut b, &a, target);
        let start = ("Start_2".to_owned(), 0.);
        assert_eq!(clip(&b), if held { before.clone() } else { start });
        b.interrupt_ability(&a);
        let end = if held { before } else { ("Idle".into(), 0.) };
        assert_eq!(clip(&b), end);
    }
}
/// 3110D80 and 3111140: a buff on its owner puts another clip in the place of the one of the attack.
#[test]
fn a_buff_puts_another_clip_in_the_place_of_an_attack() {
    let from = (Enemy, "enemy_10022_vtskny", "MeleeAttack");
    let class = "AnimationEmitBehaviour";
    let alone = changed(from, class, &[("_hookAbilityAnim", json!(0))]);
    let clips = Shipped::clips(from.1);
    let mut scaled = clips.clone();
    let rates = &mut Arc::make_mut(&mut scaled).0;
    Arc::make_mut(rates.get_mut("Attack").unwrap()).speed = 0.5;
    Arc::make_mut(rates.get_mut("Skill").unwrap()).speed = 1.5;
    let marked = "enemy_vtmstr_equip_mark[A]";
    for (shipped, mark, animations, clip, speed) in [
        (&*SHIPPED, marked, &clips, "Skill", 2.),
        // 3110F68, 26B8A50: (1 / 0.25) * 0.5 * 1.5.
        (&*SHIPPED, marked, &scaled, "Skill", 3.),
        (
            &*SHIPPED,
            "enemy_vtmstr_equip_mark[B]",
            &clips,
            "Attack",
            2.,
        ),
        (&alone, marked, &clips, "Attack", 2.),
    ] {
        let (mut b, _, target) = two();
        let id = b.enemies().next().unwrap().0;
        b.unit_mut(id).clips = animations.clone();
        b.overwrite_raw(id, Attribute::BaseAttackTime, Fp::from(1), true);
        b.overwrite_raw(id, Attribute::AttackSpeed, Fp::from(200), true);
        give(&mut b, id, mark, vec![]);
        let a = attach_of(shipped, &mut b, id, from, &[]);
        cast(&mut b, &a, target);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(play.face.name.as_ref(), clip);
        assert_eq!(play.speed, speed);
        frames(&mut b, 9);
        assert_eq!(b.ability(&a).cast.spells, 1);
    }
    let hook = |clip| json!([["mark", "Attack", clip]]);
    refusal(from, class, "_hookSettings", hook(""));
    refusal(from, class, "_settings", json!([[9, "Idle", 0, 0, 0, 0]]));
}
