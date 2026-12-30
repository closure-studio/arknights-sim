use super::*;
use crate::engine::{CancelReason, context::AttackInfo};
use crate::entity::{DamageType, FinishReason};

#[test]
fn gravel_grants_the_held_buff_only_for_a_matching_card_tag() {
    let mut raw = row("gravel_e_t_10", "CreateCardBuffFilterByTag");
    let yes = checked_node(raw.clone(), "_tag");
    raw["_tag"] = json!("other");
    let no = load(json!([raw])).unwrap();
    let (mut b, id, mut s) = w3_r3::deployed("char_237_gravel", 0, 3);
    let c = b.card_of(id).unwrap();
    let board = b.boards.insert(Blackboard::default());
    let before = b.card(c).buffs.len();
    assert!(b.run_actions(&no, Some(&board), BUFF, &mut s));
    assert_eq!(b.card(c).buffs.len(), before);
    assert!(b.run_actions(&yes, Some(&board), BUFF, &mut s));
    assert_eq!(b.card(c).buffs.len(), before + 1);
    assert_eq!(b.card(c).buffs.last().unwrap().source, s.buff);
    s.buff = None;
    assert!(!b.run_actions(&yes, Some(&board), BUFF, &mut s));
}

#[test]
fn buddy_requires_target_death_not_owner_death() {
    let list = node(
        "buddy[trigger_finish_audio]",
        "FilterByAbilityFinishReason",
        "_finishReason",
    );
    let (mut b, _, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    for (reason, want) in [
        (FinishReason::TargetDead, true),
        (FinishReason::OwnerDead, false),
    ] {
        b.ability_mut(&a).cast.reason = Some(reason);
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), want);
    }
    s.ability = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn kormr_compares_only_the_standard_event_abilitys_spell_count() {
    let raw = row("kormr_t[attack]", "FilterAbilitySpellCnt");
    let count = raw["_compareValue"].as_f64().unwrap() as i32;
    let list = checked_node(raw, "_condType");
    let (mut b, _, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    let standard = |b: &mut Battle, value| {
        std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = value
    };
    standard(&mut b, true);
    for (n, want) in [(count + 1, false), (count, true)] {
        b.ability_mut(&a).cast.spells = n;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), want);
    }
    standard(&mut b, false);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    s.ability = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn strong_only_writes_the_attached_heal_for_positive_scaled_damage() {
    let list = node("strong_s_2", "AdvancedHealViaDamage", "_scaleKey");
    let (mut b, id, mut s) = w3_r3::deployed("char_272_strong", 1, 3);
    let heal = b.named_ability(id, "Heal").unwrap();
    let dest = b.ability(&heal).board.clone();
    let board = b.boards.insert(Blackboard::default());
    let p = ObjectPtr::new(&b, id);
    let info = AttackInfo::new(Fp::from(100), DamageType::Physical, Fp::from(1));
    s.modifier = Modifier::damage(Fp::from(80), &info, Some(p), p);
    b.write(Some(&dest), "value", V::Number(-1.));
    for (scale, want) in [(0., -1.), (0.25, 20.)] {
        b.write(Some(&board), "scale", V::Number(scale));
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&dest)).number("value"), Some(want));
    }
    s.modifier.cancel(CancelReason::Interrupt);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}

#[test]
fn wscoot_adds_miss_without_losing_an_earlier_block_immunity() {
    let mut raw = row("wscoot_sk2[mode]", "SetIgnoreCancelReasonMask");
    let field = "_ignoreCancelReasonMask";
    let miss = checked_node(raw.clone(), field);
    raw[field] = json!("NONE");
    let none = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    for (list, cancelled) in [(miss, false), (none, true)] {
        s.modifier = Modifier::hp(Fp::from(-1), ObjectPtr::new(&b, id));
        s.modifier.ignore_cancel = 1 << CancelReason::Blocked as u32;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert!(!s.modifier.cancel(CancelReason::Blocked));
        assert_eq!(s.modifier.cancel(CancelReason::Miss), cancelled);
    }
}
