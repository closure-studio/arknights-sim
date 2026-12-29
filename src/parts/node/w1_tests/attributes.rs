use super::*;
use crate::engine::{Attribute as A, AttributeModifier, Buff, Operation};

#[test]
fn rocket_copies_raw_and_live_speed_separately_and_resamples_the_scale() {
    let (mut b, id, mut s) = owner();
    let raw = row("enemy_cbrokt_t", "AssignAttributeRawDataIntoBlackboard");
    let now = row("enemy_cbrokt_s", "AssignAttributeToBB");
    rejects(raw.clone(), "_attributeType", json!("UNKNOWN"));
    rejects(now.clone(), "_attributeType", json!("UNKNOWN"));
    let actions = load(&[raw, now]).unwrap();
    let scaled = load(&[row("ymggld_t[trigger]", "AssignAttributeToBB")]).unwrap();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    b.overwrite_raw(id, A::MoveSpeed, Fp::from_float(0.75), true);
    let boost = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "boost".into(),
                lifetime: None,
                flags: vec![],
                modifiers: vec![AttributeModifier {
                    attribute: A::MoveSpeed,
                    operation: Operation::Addition,
                    value: Fp::from_float(0.25),
                }],
            },
        )
        .unwrap()
        .unwrap();
    for speed in [1., 0.75] {
        assert!(b.run_actions(&actions, h, BUFF, &mut s));
        assert_eq!(b.board(h).number("origin_speed"), Some(0.75));
        assert_eq!(b.board(h).number("current_speed"), Some(speed));
        b.write(h, "scale", V::Number(0.5));
        assert!(b.run_actions(&scaled, h, BUFF, &mut s));
        assert_eq!(b.board(h).number("current_speed"), Some(speed * 0.5));
        if speed == 1. {
            assert!(b.remove_buff(boost));
        }
    }
}

#[test]
fn attribute_gates_read_live_mass_capacity_and_fractional_speed() {
    let (mut b, id, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    for (attr, gate) in [
        (
            A::MassLevel,
            gate("poca_t_1", "FilterByTargetMassLevel", "_condType"),
        ),
        (
            A::BlockCnt,
            gate("sophia_t_1", "FilterByTargetAttribute", "_attributeType"),
        ),
    ] {
        b.write(h, "value", V::Number(3.9));
        for n in [3, 2] {
            b.overwrite_raw(id, attr, Fp::from(n), true);
            assert_eq!(b.run_actions(&gate, h, BUFF, &mut s), n == 3);
        }
    }
    let speed = gate(
        "enemy_mnzeno_trigger",
        "FilterByTargetAttribute",
        "_condType",
    );
    b.overwrite_raw(id, A::MoveSpeed, Fp::from_float(0.5), true);
    for threshold in [0.25, 0.5] {
        b.write(h, "value", V::Number(threshold));
        assert_eq!(b.run_actions(&speed, h, BUFF, &mut s), threshold < 0.5);
    }
}

#[test]
fn blocked_count_is_not_volume_or_block_capacity() {
    let (mut b, id, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    b.clear_blockees(id);
    b.overwrite_raw(id, A::BlockCnt, Fp::from(3), true);
    b.enemy_mut(enemy).volume = 2;
    let count = row("gvial2_t_1", "AssignCurrentBlockNumToBB");
    rejects(count.clone(), "_targetType", json!("INVALID"));
    let count = load(&[count]).unwrap();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let (x, y) = b.grid(id).center();
    b.set_position(enemy, (x + 0.1, y));
    assert!(b.takes_blocker(id, enemy));
    b.add_blockee(id, enemy);
    assert_eq!(b.unit(id).block.total, 2);
    assert!(b.run_actions(&count, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("current_block_num"), Some(1));
    b.remove_blockee(id, enemy);
    assert!(b.run_actions(&count, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("current_block_num"), Some(0));
    let target = load(&[row("enemy_dfello_damge_up", "AssignCurrentBlockNumToBB")]).unwrap();
    s.target = Some(enemy);
    assert!(!b.run_actions(&target, h, BUFF, &mut s));
}

#[test]
fn a_funnel_mark_checks_the_source_mode_and_the_layer() {
    let raw = row("tmslot_s_2[mark]", "CheckEntityInAttackRange");
    rejects(raw.clone(), "_useSourceHost", json!(true));
    rejects(raw.clone(), "_useOverlap", json!(false));
    let check = load(&[raw]).unwrap();
    let (mut b, id, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = b
        .add_buff(
            enemy,
            Some(id),
            crate::engine::Buff {
                key: "tmslot_s_2[mark]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    let (x, y) = b.grid(id).center();
    b.set_position(enemy, (x + 0.1, y));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    b.unit_mut(enemy).map_layer = crate::engine::PlayerSide::SideB;
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    b.unit_mut(enemy).map_layer = b.unit(id).map_layer;
    let selector = b.mode_selector(id).unwrap();
    let range = b.selector(&selector).range.clone().unwrap();
    b.set_position(enemy, (x + 0.55, y));
    assert!(!b.range_holds_target(&range, enemy));
    assert!(b.range_touches(&range, enemy));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    b.set_position(enemy, (x + 5., y));
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
    b.set_position(enemy, (x + 0.1, y));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    let options = b.selector_mut(&selector).options.as_mut().unwrap();
    std::sync::Arc::make_mut(&mut options.data).motion = (false, true);
    assert!(!b.run_actions(&check, None, BUFF, &mut s));
}

#[test]
fn enemy_search_rechecks_tiles_radius_and_excluded_buffs_before_reporting_the_count() {
    let (mut b, id, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let (x, y) = b.grid(id).center();
    let enemies = b.tables().of_type(true).to_vec();
    for other in enemies {
        b.set_position(other, (x + 3., y));
    }
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let tiles = gate("lmlee_t_1", "CheckHasEnemyInRange", "_condType");
    let circle = gate("enemy_sggint[count]", "CheckHasEnemyInRange", "_condType");
    b.write(h, "cnt", V::Number(1.));
    b.write(h, "range_radius", V::Number(1.));
    let key = b.unit_key(enemy).to_owned();
    b.write(h, "enemy_key", V::String(key));
    for (distance, pass) in [(2., false), (1., true)] {
        b.set_position(enemy, (x + distance, y));
        assert_eq!(b.run_actions(&tiles, h, BUFF, &mut s), pass);
        assert_eq!(b.run_actions(&circle, h, BUFF, &mut s), pass);
        assert_eq!(b.board(h).int("value"), Some(i32::from(pass)));
    }
    extra(&mut b, enemy, "enemy_sggem_t[link]");
    assert!(!b.run_actions(&circle, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("value"), Some(0));
    assert!(b.run_actions(&tiles, h, BUFF, &mut s));
}
