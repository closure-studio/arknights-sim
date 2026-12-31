//! Leizi2Talent1Ability: her thunder, and the node of `leizi2_t_1[trigger]` that casts it on all her tiles.
use super::*;
use crate::engine::{Buff, BuffId, UnitEvent};
use crate::entity::BuffData;
use crate::stage::GridPosition;

const THUNDER: (AssetKind, &str, &str) = (Character, "char_1043_leizi2", "Leizi2Talent1Ability");

/// Its tiles come only with a change of the range, so she looks the other way and back.
fn thunder(board: &[(&str, f32)]) -> (BattleController, AbilityRef, InstanceId) {
    let (mut b, _, id) = two();
    let target = b.enemies().next().unwrap().0;
    b.release_from_blocker(target);
    let a = attach(&mut b, id, THUNDER, board);
    for _ in 0..2 {
        b.tick_ability(&a, Fp::from(1));
    }
    assert!(b.shots().is_empty(), "no tile yet");
    let direction = b.unit(id).direction;
    for direction in [(direction + 2) % 4, direction] {
        b.unit_mut(id).direction = direction;
        b.range_changed(id);
    }
    (b, a, target)
}
fn tiles(b: &BattleController, id: InstanceId) -> Vec<GridPosition> {
    let row = b.attack_ranges().iter().find(|row| row.id == id).unwrap();
    row.current.to_vec()
}
fn aimed(b: &BattleController, shot: InstanceId) -> GridPosition {
    let (x, y) = b.shot(shot).trace_at.unwrap();
    GridPosition::from_vector_position(x, y)
}
fn give(b: &mut BattleController, id: InstanceId, key: &str, board: &[(&str, f32)]) -> BuffId {
    let mut buff = BuffData::from(Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    buff.template = (key == "leizi2_t_1[trigger]").then(|| key.into());
    let mut own = Blackboard::default();
    for &(key, value) in board {
        own.put(key, BlackboardValue::Number(value));
    }
    b.create_buff((id, Some(id)), &buff.into(), own, None, None)
        .unwrap()
}

/// 304A9B0: the first tick draws a count below the most, each later one adds one, and at the most it falls and the
/// count begins at one of the list. From 15 the list of 3 to 7 leaves 8 to 12 ticks, that of 11 and 12 leaves 3 or 4.
#[test]
fn leizi2_thunder_falls_on_each_tile_by_a_count_of_its_own() {
    for (board, first, gaps) in [
        (&[("max_cnt", 15.)][..], 2..=16, 8..=12),
        (&[("max_cnt", 15.), ("special_reset", 1.)], 2..=16, 3..=4),
        // The most of a special count of one is reached by the second tick, and by each one after it.
        (
            &[("max_cnt", 15.), ("special_max", 1.), ("max_cnt_2", 1.)],
            2..=2,
            1..=1,
        ),
    ] {
        let (mut b, a, _) = thunder(board);
        let owner = b.ability_owner(&a);
        assert_eq!(buffs(&b, owner, "leizi2_t_1[atk_up]"), 1);
        let tiles = tiles(&b, owner);
        let mut falls = vec![Vec::new(); tiles.len()];
        for tick in 1..=50 {
            let before = b.shots();
            // Half of the interval does nothing.
            b.tick_ability(&a, Fp::from_float(0.5));
            assert_eq!(b.shots().len(), before.len());
            b.tick_ability(&a, Fp::from_float(0.5));
            for shot in b.shots().into_iter().filter(|p| !before.contains(p)) {
                let shot = shot.lock(&b).unwrap();
                let at = aimed(&b, shot);
                falls[tiles.iter().position(|&t| t == at).unwrap()].push(tick);
                let board = b.board(Some(&b.shot(shot).payload.board));
                let mark = board.truth("leizi2_t_1[buff_start].force_not_combat");
                assert_eq!(mark, None, "only a forced one is marked");
            }
        }
        for ticks in &falls {
            assert!(first.contains(&ticks[0]), "{board:?} {ticks:?}");
            for pair in ticks.windows(2) {
                assert!(gaps.contains(&(pair[1] - pair[0])), "{board:?} {ticks:?}");
            }
        }
        // 304B5D8: it forgets its tiles, and no change of the range comes to it any more.
        b.detach_ability(&a);
        b.attach_ability(&a, owner, false);
        let before = b.shots().len();
        for _ in 0..20 {
            b.tick_ability(&a, Fp::from(1));
        }
        assert_eq!(b.shots().len(), before);
    }
}

/// 304B22C: the hit is arts damage with the key `leizi2`, for which `leizi2_s_3` asks, by `atk_scale_t` of the attack.
#[test]
fn leizi2_thunder_hits_with_its_modifier_key() {
    let board = [
        ("max_cnt", 1.),
        ("atk_scale_t", 2.),
        ("max_target", 1.),
        ("interval", 1.),
    ];
    let (mut b, a, target) = thunder(&board);
    let owner = b.ability_owner(&a);
    let at = tiles(&b, owner)[0];
    b.set_position(target, at.center());
    // An enemy is on the list of its tile from its own tick on, and the range of the thunder asks that list.
    b.on_tick(|_, _| {});
    assert!(b.units_on(at).contains(&target));
    b.overwrite_raw(owner, Attribute::Atk, Fp::from(100), true);
    b.overwrite_raw(target, Attribute::Res, Fp::from(50), true);
    b.overwrite_raw(target, Attribute::MaxHp, Fp::from(10000), true);
    b.unit_mut(target).hp = Fp::from(10000);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let own = seen.clone();
    let listener: crate::engine::Listener = Arc::new(move |_, (_, arg)| {
        if let Arg::Modifier(m) = arg {
            own.lock().unwrap().push(m.has_key("leizi2"));
        }
    });
    b.unit_mut(owner)
        .events
        .listen(UnitEvent::OutputModifier, false, &listener);
    for _ in 0..2 {
        b.tick_ability(&a, Fp::from(1));
    }
    let shots = b.shots().into_iter().filter_map(|p| p.lock(&b));
    let shot = shots.into_iter().find(|&id| aimed(&b, id) == at).unwrap();
    // Its movement reaches at once and tells so after its delay of 0.15 seconds.
    let ptr = crate::engine::ObjectPtr::new(&b, shot);
    for _ in 0..10 {
        if let Some(shot) = ptr.lock(&b) {
            b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
        }
    }
    assert_eq!(*seen.lock().unwrap(), [true]);
    // 100 * 2 less the half.
    assert_eq!(b.unit(target).hp.as_float(), 9900.);
}

/// 304C994, 304CD3C, 332D374: the rings follow each other after 0, one, two times the delay, and a highland keeps the
/// time but gets nothing. The buff has 0.07 with her first skill, and otherwise 0.25 of the ability itself.
#[test]
fn leizi2_casts_on_all_her_tiles_in_rings() {
    // A wait is as many frames as its seconds have thirtieths, rounded: 0.07 are 2.1 and 0.14 are 4.2; of 0.25 it is
    // 7.5, which goes to the even 8. Nothing at all is still one frame.
    for (key, frames) in [
        ("leizi2_s_1", &[0, 1, 3, 7][..]),
        ("another", &[0, 1, 9][..]),
    ] {
        let (mut b, a, _) = thunder(&[("max_cnt", 100.)]);
        let owner = b.ability_owner(&a);
        let from = b.grid(owner);
        let tiles = tiles(&b, owner);
        let far =
            |at: GridPosition| (at.row.abs_diff(from.row) + at.col.abs_diff(from.col)) as usize;
        for &at in &tiles {
            b.tile_mut(at).highland = false;
        }
        let high = *tiles.iter().find(|&&at| far(at) == 1).unwrap();
        b.tile_mut(high).highland = true;
        give(&mut b, owner, "leizi2_t_2", &[]);
        give(&mut b, owner, key, &[]);
        let mut falls = BTreeMap::<(i32, i32), Vec<usize>>::new();
        let mut known = Vec::new();
        for frame in 0..60 {
            if frame == 0 {
                give(&mut b, owner, "leizi2_t_1[trigger]", &[("times", 2.)]);
            } else {
                b.on_tick(|_, _| {});
            }
            for ptr in b.shots() {
                let shot = ptr.lock(&b).unwrap();
                if known.contains(&ptr)
                    || b.shot(shot).data.key.as_ref() != "projectile_char_leizi2_t_1"
                {
                    continue;
                }
                known.push(ptr);
                let at = aimed(&b, shot);
                falls.entry((at.row, at.col)).or_default().push(frame);
                let board = b.board(Some(&b.shot(shot).payload.board));
                let mark = board.truth("leizi2_t_1[buff_start].force_not_combat");
                assert_eq!(mark, Some(true));
            }
        }
        assert!(!falls.contains_key(&(high.row, high.col)));
        let mut rings: Vec<_> = tiles.iter().map(|&at| far(at)).collect();
        rings.sort_unstable();
        rings.dedup();
        assert!(rings.len() > 2, "{rings:?}");
        for &at in tiles.iter().filter(|&&at| at != high) {
            let Some(&frame) = frames.get(far(at)) else {
                continue;
            };
            let own = &falls[&(at.row, at.col)];
            // The second one is 0.4 seconds later.
            assert_eq!(own.len(), 2, "{key} {at:?}");
            assert_eq!(own[0], frame, "{key} {at:?}");
            assert!((12..=13).contains(&(own[1] - own[0])), "{key} {own:?}");
        }
    }
}

/// 3151594, 31517D8, 3151C40: up, right, down and left from the tile where the input target was, 0.28 seconds apart,
/// until the ability goes.
#[test]
fn leizi2_throws_four_balls_from_the_tile_of_her_target() {
    let mut own = Shipped::open();
    // Hers is the fifth one.
    let from = (Character, THUNDER.1, "MeleeAttack");
    for _ in 0..4 {
        own.drop(from.0, from.1, from.2);
    }
    let ball = |b: &BattleController, shot: InstanceId| {
        b.shot(shot).data.key.as_ref() == "projectile_char_leizi2_s3"
    };
    for (detached, count) in [(false, 4), (true, 1)] {
        let (mut b, id, target) = both();
        b.release_from_blocker(target);
        b.unit_mut(id).clips = Shipped::clips(from.1);
        let a = attach_of(&own, &mut b, id, from, &[]);
        b.set_position(target, (2.2, 3.));
        b.ability_event(&a, AbilityEvent::Attached);
        assert!(!b.shots().iter().any(|p| ball(&b, p.lock(&b).unwrap())));
        cast(&mut b, &a, target);
        let mut seen: Vec<(crate::engine::ObjectPtr, i32, (f32, f32))> = Vec::new();
        for frame in 0..90 {
            if detached && !seen.is_empty() {
                b.detach_ability(&a);
            }
            b.set_position(target, (2.2, 3.));
            b.on_tick(|_, _| {});
            for ptr in b.shots() {
                let shot = ptr.lock(&b).unwrap();
                if ball(&b, shot) && seen.iter().all(|(own, ..)| *own != ptr) {
                    let (x, y) = b.shot(shot).start_at;
                    assert_eq!((x, y), (2., 3.));
                    let (x, y) = crate::parts::projectile::movement::heading(&b, shot);
                    seen.push((ptr, frame, (x.round(), y.round())));
                }
            }
        }
        let first = seen[0].1;
        let found = seen.iter().map(|&(_, frame, way)| (frame - first, way));
        let found: Vec<_> = found.collect();
        // 0.28 are 8.4 frames, which are rounded.
        let ways = [(0., 1.), (1., 0.), (0., -1.), (-1., 0.)];
        let wanted: Vec<_> = (0..count).map(|i| (8 * i as i32, ways[i])).collect();
        assert_eq!(found, wanted, "{detached}");
    }
}
