use super::*;
use crate::engine::{Attribute, context::AttackInfo};
use crate::entity::DamageType::{Arts, Physical, Pure};

mod mode;
mod skill;
mod state;

pub(super) fn deployed(key: &str, skill: i32, row: i32) -> (Battle, InstanceId, Snapshot) {
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: key.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: (1_f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row, col: 5 },
            direction: 2,
        }],
    };
    let mut run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..45 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    (b, id, s)
}

#[test]
fn x81_cetsyr_records_the_buff_owners_hp_and_max_on_the_event_board() {
    let start = &template("cetsyr_s_3[record_cur_hp_ratio]")["eventToActions"]["ON_BUFF_START"];
    let (mut b, id, other, mut s) = owner();
    s.source = Some(other);
    b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(1000));
    b.unit_mut(id).hp = Fp::from(375);
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "hp_ratio_offset", V::Number(0.125));
    for (i, key, expected) in [(1, "record_cur_hp", 375.), (4, "record_cur_maxhp", 1000.)] {
        let record = checked_node(start[i].clone(), "_recordType");
        assert!(b.run_actions(&record, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).number(key), Some(expected));
        let mut missing = s.clone();
        missing.buff = None;
        b.write(Some(&h), key, V::Number(-1.));
        assert!(!b.run_actions(&record, Some(&h), BUFF, &mut missing));
        assert_eq!(b.board(Some(&h)).number(key), Some(-1.));
    }
}

#[test]
fn x81_offsets_after_clamping_and_still_reads_a_dead_unit() {
    let mut raw = row("enemy_mandra_resummon_stone_skin", "RecordCurrentHpRatio");
    let ratio = checked_node(raw.clone(), "_needOffset");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "hp_ratio_offset", V::Number(0.125));
    b.unit_mut(id).hp = b.unit(id).max_hp() / Fp::from(2);
    assert!(b.run_actions(&ratio, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("hp_ratio"), Some(0.625));
    b.unit_mut(id).hp = b.unit(id).max_hp() * Fp::from(2);
    assert!(b.run_actions(&ratio, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("hp_ratio"), Some(1.125));
    b.unit_mut(id).hp = Fp::from(0);
    raw["_recordType"] = json!("hp");
    let hp = checked_node(raw.clone(), "_ownerType");
    assert!(b.run_actions(&hp, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("hp_ratio"), Some(0.125));
    b.unit_mut(id).hp = Fp::from(1) + Fp::from_raw(1);
    b.write(Some(&h), "hp_ratio_offset", V::Number(-1.));
    assert!(b.run_actions(&hp, Some(&h), BUFF, &mut s));
    assert_eq!(b.fp(Some(&h), "hp_ratio", 0.), Fp::from_raw(1));
    raw["_recordKey"] = Value::Null;
    let empty = checked_node(raw, "_recordKey");
    assert!(b.run_actions(&empty, None, BUFF, &mut s));
}

#[test]
fn chen3_only_changes_type_for_a_strict_damage_advantage() {
    let key = "common_weak_damage_buff";
    let branch = &template(key)["eventToActions"]["ON_CALCULATE_DAMAGE"][1]["_succeedNodes"][1];
    let change = checked_node(branch["_succeedNodes"][0].clone(), "_damageType");
    let weak = node(key, "WeakDamage", "_sourceType");
    let (mut b, source, target, mut s) = owner();
    s.atk_info = AttackInfo::new(Fp::from(100), Arts, Fp::from(1));
    assert!(b.run_actions(&change, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Physical));
    let magical = checked_node(
        branch["_failNodes"][0]["_succeedNodes"][0].clone(),
        "_damageType",
    );
    assert!(b.run_actions(&magical, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Arts));
    let hp = b.unit(target).hp;
    for (def, res, original, want) in [
        (50, 0, Physical, Arts),
        (0, 0, Physical, Physical),
        (0, 0, Arts, Arts),
        (0, 50, Arts, Physical),
        (50, 0, Pure, Pure),
    ] {
        b.unit_mut(target).overwrite(Attribute::Def, Fp::from(def));
        b.unit_mut(target).overwrite(Attribute::Res, Fp::from(res));
        s.atk_info.damage = Some(original);
        assert_eq!(b.run_actions(&weak, None, BUFF, &mut s), original != Pure);
        assert_eq!(s.atk_info.damage, Some(want));
        assert_eq!(b.unit(target).hp, hp);
    }
    // 80 vs 90. Counting the addition would reverse the choice (280 vs 270).
    b.unit_mut(target).overwrite(Attribute::Def, Fp::from(20));
    b.unit_mut(target).overwrite(Attribute::Res, Fp::from(10));
    s.atk_info.addition = Fp::from(200);
    s.atk_info.damage = Some(Physical);
    assert!(b.run_actions(&weak, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Arts));
    b.unit_mut(source)
        .overwrite(Attribute::DefPenetrateFixed, Fp::from(20));
    assert!(b.run_actions(&weak, None, BUFF, &mut s));
    assert_eq!(s.atk_info.damage, Some(Physical));
    b.unit_mut(target).overwrite(Attribute::Res, Fp::from(0));
    s.atk_info.atk = Fp::from(100_000);
    for (def, want) in [(21, Physical), (22, Arts)] {
        b.unit_mut(target).overwrite(Attribute::Def, Fp::from(def));
        assert!(b.run_actions(&weak, None, BUFF, &mut s));
        assert_eq!(s.atk_info.damage, Some(want));
    }
    assert_eq!(b.unit(target).hp, hp);
}
