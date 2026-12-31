//! The checkers of a toggle that ask for tiles or for a buff.
use super::*;
use crate::engine::Buff;
use crate::entity::BuffData;
use crate::stage::GridPosition;

const CHECKER: &str = "AdjacentTileToggleChecker";
const SAVAGE: (AssetKind, &str, &str) = (Character, "char_230_savage", TOGGLE);

/// The shipped data with these fields of the first `class` of `from`.
pub(super) fn changed(
    from: (AssetKind, &str, &str),
    class: &str,
    fields: &[(&str, serde_json::Value)],
) -> Shipped {
    let mut own = Shipped::open();
    for (field, value) in fields {
        own.set(from.0, from.1, (class, field), value.clone());
    }
    own
}

/// 30A3868: enemy_1179_aruarw_2 asks for the night, the bit 8, under it in each tick. Other bits do not count, and a
/// detach turns it off (30A361C).
#[test]
fn a_toggle_follows_the_conditions_of_the_tile_under_its_owner() {
    let aruarw = (Enemy, "enemy_1179_aruarw_2", TOGGLE);
    let key = "aurarw_night_effect";
    let (mut b, id, _) = two();
    let at = b.root_tile(id).unwrap();
    b.tile_mut(at).conditions = 0;
    let a = attach(&mut b, id, aruarw, &[]);
    for (conditions, on) in [(0, 0), (8, 1), (7, 0), (9, 1)] {
        b.tile_mut(at).conditions = conditions;
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(buffs(&b, id, key), on, "{conditions}");
    }
    b.detach_ability(&a);
    assert_eq!(buffs(&b, id, key), 0);
}

#[test]
fn r4_b6_cement_samples_defense_each_tick_but_value_only_on_load() {
    let (mut b, id, _) = two();
    b.unit_mut(id).overwrite(Attribute::Def, Fp::from(50));
    let a = attach(
        &mut b,
        id,
        (Skill, "skchr_cement_2", TOGGLE),
        &[("value", 50.)],
    );
    let key = "cement_s_2[ban_skill]";
    assert_eq!(buffs(&b, id, key), 1);
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "value", BlackboardValue::Number(51.));
    b.unit_mut(id).overwrite(Attribute::Def, Fp::from(51));
    b.tick_ability(&a, b.delta_play_time_fp());
    assert_eq!(buffs(&b, id, key), 0);
}

/// 3099AF8 and 309A168 on the Rangers at (4, 5) of main_01-01, who face down. Two of the four tiles beside them are
/// highland, as char_230_savage asks: the one behind them and the one on their left. Offsets that turn with them
/// find both, the same ones on the map only the first.
#[test]
fn a_toggle_counts_the_tiles_beside_its_owner() {
    let key = "savage_t_1";
    let turned = json!([[0, -1], [1, 0]]);
    let on_map = |local: i32| {
        changed(
            SAVAGE,
            CHECKER,
            &[
                ("posList", turned.clone()),
                ("_isLocalPosition", json!(local)),
            ],
        )
    };
    for (shipped, count, on) in [
        (&*SHIPPED, 2, 1),
        (&*SHIPPED, 3, 0),
        (&on_map(1), 2, 1),
        (&on_map(0), 2, 0),
        (&on_map(0), 1, 1),
    ] {
        let (mut b, _, id) = two();
        assert_eq!(
            (b.grid(id), b.unit(id).direction),
            (GridPosition { row: 4, col: 5 }, 2)
        );
        attach_of(shipped, &mut b, id, SAVAGE, &[("cnt", count as f32)]);
        assert_eq!(buffs(&b, id, key), on, "{count}");
    }
}

/// 3099CC4 and 3099FA8: `range_id` of the board takes the place of `_rangeId`, and a tile must have each bit of
/// `_advancedBuildable`, the height and the key. Only one that ticks sees it change (309A298).
#[test]
fn a_toggle_counts_the_tiles_of_a_range() {
    let key = "savage_t_1";
    let fields = |ticks: i32| {
        [
            ("_useRangeId", json!(1)),
            ("_rangeId", json!("1-1")),
            ("_condition", json!([1, 3, 2, "tile_wall"])),
            ("_useTick", json!(ticks)),
        ]
    };
    for (ticks, sees) in [(1, 1), (0, 0)] {
        let own = changed(SAVAGE, CHECKER, &fields(ticks));
        for range in [None, Some("x-4")] {
            let (mut b, _, id) = two();
            let mut data = data(&[("cnt", 1.)]);
            if let Some(range) = range {
                let board = Arc::make_mut(&mut data.board);
                board.put("range_id", BlackboardValue::String(range.into()));
            }
            let a = attach_of(&own, &mut b, id, SAVAGE, &[]);
            b.detach_ability(&a);
            b.give_ability(&a, id, &data);
            b.attach_ability(&a, id, false);
            assert_eq!(buffs(&b, id, key), 0);
            // Only x-4 has the tile behind them.
            let behind = GridPosition { row: 5, col: 5 };
            for (conditions, holds) in [(1, 0), (3, sees)] {
                b.tile_mut(behind).conditions = conditions;
                b.tick_ability(&a, b.delta_play_time_fp());
                let on = if range.is_some() { holds } else { 0 };
                assert_eq!(buffs(&b, id, key), on, "{range:?} {conditions}");
            }
            b.tile_mut(behind).key = "tile_grass".into();
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, key), 0);
        }
    }
}

/// 30A0134 and 30A01B4: veen_equip_1_3_p1 looks for the buff at its attach, in its first tick and in every tenth after it.
/// `_excludeBuff` asks for the opposite (309FFB4).
#[test]
fn a_toggle_looks_for_a_buff_every_ten_ticks() {
    let veen = (Module, "veen_equip_1_3_p1", TOGGLE);
    let without = changed(
        veen,
        "FilterBuffToggleChecker",
        &[("_excludeBuff", json!(1))],
    );
    for (shipped, on) in [(&*SHIPPED, 1), (&without, 0)] {
        let (mut b, id, _) = two();
        let a = attach_of(shipped, &mut b, id, veen, &[("attack_speed", 8.)]);
        let has = |b: &BattleController| buffs(b, id, "veen_e_trait");
        assert_eq!(has(&b), 1 - on);
        let tick = |b: &mut BattleController| b.tick_ability(&a, b.delta_play_time_fp());
        tick(&mut b);
        let mark: BuffData = Buff {
            key: "veen_has_charge_ball".into(),
            lifetime: None,
            modifiers: Vec::new(),
            flags: Vec::new(),
        }
        .into();
        b.give_ability_buff(&a, id, &Arc::new(mark)).unwrap();
        (0..9).for_each(|_| tick(&mut b));
        assert_eq!(has(&b), 1 - on);
        tick(&mut b);
        assert_eq!(has(&b), on);
    }
}

/// 309FAA8: shu_equip_2_3_p2 wants two or three of its three keys, however many buffs one of them has.
#[test]
fn a_toggle_counts_the_keys_its_owner_has() {
    const CLASS: &str = "FilterBuffCountFitToggleChecker";
    let shu = (Module, "shu_equip_2_3_p2", "ToggleablePassiveAbilityGroup");
    let two_at_most = changed(shu, CLASS, &[("_maxCount", json!(2))]);
    for (shipped, all) in [(&*SHIPPED, true), (&two_at_most, false)] {
        let (mut b, id, _) = two();
        let a = attach_of(shipped, &mut b, id, shu, &[("atk", 0.1)]);
        let child = b.ability(&a).children[0].0.clone();
        for (key, on) in [
            ("shu_t_2[sui_count]", false),
            ("shu_t_2[sui_count]", false),
            ("shu_t_2[same_profession_self_mark]", true),
            ("shu_t_2[different_profession_self_mark]", all),
        ] {
            let mark: BuffData = Buff {
                key: key.into(),
                lifetime: None,
                modifiers: Vec::new(),
                flags: Vec::new(),
            }
            .into();
            b.give_ability_buff(&a, id, &Arc::new(mark)).unwrap();
            for _ in 0..10 {
                b.tick_ability(&a, b.delta_play_time_fp());
            }
            assert_eq!(b.ability(&child).attached, on, "{key}");
        }
        b.unit_mut(id).hp = Fp::from(0);
        for _ in 0..10 {
            b.tick_ability(&a, b.delta_play_time_fp());
        }
        assert!(!b.ability(&child).attached);
    }
}

#[test]
fn a_checker_refuses_what_it_does_not_read() {
    let aruarw = (Enemy, "enemy_1179_aruarw_2", TOGGLE);
    let root = "RootTileBuildableMaskToggleChecker";
    for (from, class, fields, names) in [
        (
            SAVAGE,
            CHECKER,
            vec![("_useRangeId", json!(1)), ("_useAttackRange", json!(1))],
            "_useAttackRange",
        ),
        (
            SAVAGE,
            CHECKER,
            vec![("_condition", json!([2, 3, 0, ""]))],
            "heightType",
        ),
        (
            SAVAGE,
            CHECKER,
            vec![("_condition", json!([1, 4, 0, ""]))],
            "_buildableType",
        ),
        (
            aruarw,
            root,
            vec![("_condition", json!([1 << 30]))],
            "_toggleOnMask",
        ),
    ] {
        let own = changed(from, class, &fields);
        let why = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(why.to_string().contains(names), "{names}: {why}");
    }
}
