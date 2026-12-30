//! What TargetOptions asks of a target.
use super::buff_tests::{buff, flagged};
use super::side_tests::four;
use super::*;
use crate::engine::{Flag, InstanceId, OptionsData, TargetOptions};
use crate::entity::{BattleSide, Spared};

/// The plain options of an attack on these sides (SideType) and motions.
pub(super) fn asks(side: u8, motion: (bool, bool)) -> Arc<OptionsData> {
    Arc::new(OptionsData {
        side,
        any_side: false,
        motion,
        category: OptionsData::DEFAULT,
        advanced: true,
        excluded_buffs: Vec::new(),
        unit_types: None,
        ignore_target_free: false,
        only_some: false,
        spared: Spared::NONE,
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: OptionsData::DAMAGE,
    })
}

#[test]
fn motion_target_free_uses_the_characters_block_mode_only_for_the_advanced_check() {
    let (mut b, [target, _], [_, source]) = four();
    let mut data = asks(7, (true, false));
    let ground = TargetOptions::bind(data.clone(), &b, source);
    b.add_buff(target, None, flagged("free", Flag::MotionTargetFree))
        .unwrap();
    assert!(ground.verify(&b, target));
    b.change_block_mode(target, Some(crate::stage::map::MotionMode::Fly));
    assert!(!ground.verify(&b, target));
    Arc::make_mut(&mut data).ignore_motion = true;
    assert!(TargetOptions::bind(data, &b, source).verify(&b, target));
    b.change_block_mode(target, None);
    assert!(ground.verify(&b, target));
}

#[test]
fn each_condition_of_a_target_leaves_out_its_own() {
    let (battle, [operator, _], [_, enemy]) = four();
    let profession = battle.profession(operator);
    let plain = |b: &mut BattleController, id, flag| {
        b.add_buff(id, None, flagged("flag", flag)).unwrap();
    };
    let takes = |source, target, flag: Option<Flag>, edit: &dyn Fn(&mut OptionsData)| {
        let mut b = battle.clone();
        if let Some(flag) = flag {
            plain(&mut b, target, flag);
        }
        b.add_buff(target, None, buff("own", &[])).unwrap();
        let mut data = OptionsData::clone(&asks(7, (true, true)));
        edit(&mut data);
        TargetOptions::bind(Arc::new(data), &b, source).verify(&b, target)
    };
    type Edit<'e> = &'e dyn Fn(&mut OptionsData);
    let nothing: Edit<'_> = &|_| {};
    let rows: &[(InstanceId, Option<Flag>, Edit<'_>, bool)] = &[
        (enemy, None, nothing, true),
        (enemy, None, &|o| o.motion = (false, true), false),
        (enemy, None, &|o| o.category = 6, false),
        (
            enemy,
            None,
            &|o| o.excluded_buffs = vec!["own".into()],
            false,
        ),
        (
            enemy,
            None,
            &|o| o.excluded_buffs = vec![String::new()],
            true,
        ),
        (enemy, None, &|o| o.unit_types = Some(1), false),
        (enemy, None, &|o| o.unit_types = Some(2), true),
        (enemy, None, &|o| o.professions = profession, true),
        (operator, None, &|o| o.professions = profession, true),
        (operator, None, &|o| o.professions = !profession, false),
        // 2B25640-5C: only one of another side must not be free, without enableAdvancedOptions no one.
        (enemy, Some(Flag::Invincible), nothing, false),
        (enemy, Some(Flag::Invincible), &|o| o.advanced = false, true),
        (
            enemy,
            Some(Flag::Invincible),
            &|o| o.ignore_target_free = true,
            true,
        ),
        (operator, Some(Flag::Invincible), nothing, true),
        // 2B256B8-D4 asks its own side as well, but for what it spares.
        (
            operator,
            Some(Flag::Invincible),
            &|o| (o.ignore_target_free, o.only_some) = (true, true),
            false,
        ),
        (
            enemy,
            Some(Flag::Invincible),
            &|o| {
                (o.ignore_target_free, o.only_some) = (true, true);
                o.spared.flag = Some(Flag::Invincible);
            },
            true,
        ),
        (operator, Some(Flag::AllyTargetFree), nothing, false),
        (enemy, Some(Flag::AllyTargetFree), nothing, true),
        (
            operator,
            Some(Flag::AllyTargetFree),
            &|o| o.ignore_ally_free = true,
            true,
        ),
        (
            enemy,
            Some(Flag::Stunned),
            &|o| o.excluded_flag = Some(Flag::Stunned),
            false,
        ),
        (
            enemy,
            None,
            &|o| o.contained_flag = Some(Flag::Stunned),
            false,
        ),
        (
            enemy,
            Some(Flag::Stunned),
            &|o| o.contained_flag = Some(Flag::Stunned),
            true,
        ),
        // 2B25820: whether it heals decides, whichever side it takes. It was only one of its own before.
        (enemy, Some(Flag::HealFree), nothing, true),
        (
            enemy,
            Some(Flag::HealFree),
            &|o| o.purpose = OptionsData::HEAL,
            false,
        ),
        (
            operator,
            Some(Flag::HealFree),
            &|o| o.purpose = OptionsData::HEAL,
            false,
        ),
        (
            operator,
            Some(Flag::HealFree),
            &|o| (o.purpose, o.ignore_heal_free) = (OptionsData::HEAL, true),
            true,
        ),
    ];
    for (row, &(target, flag, edit, expected)) in rows.iter().enumerate() {
        assert_eq!(takes(operator, target, flag, edit), expected, "row {row}");
    }
}

#[test]
fn the_sides_of_a_target_are_those_of_when_it_was_bound() {
    use BattleSide::{Ally, Enemy, Neutral};
    // Table 9ED6DB0: own, opposite and both, and all for anything else.
    for (from, sides) in [(Ally, [1, 2, 3]), (Enemy, [2, 5, 7]), (Neutral, [4, 2, 6])] {
        assert_eq!([1, 2, 3].map(|side| from.convert(side)), sides);
        assert_eq!([0, 4, 7].map(|side| from.convert(side)), [7; 3]);
    }
    let (mut b, [operator, _], [_, enemy]) = four();
    let options = TargetOptions::bind(asks(2, (true, true)), &b, operator);
    assert!(options.verify(&b, enemy));
    // It took its side from the unit at each search before.
    b.unit_mut(operator).side = Enemy;
    assert!(options.verify(&b, enemy));
}
