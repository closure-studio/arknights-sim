use super::*;
use crate::stage::{
    GameData, GridPosition as Grid, Input, Member, Operation, PrefabData, Run, map::MotionMode,
};
use serde_json::json;
use std::path::Path;

fn battle(level: &str, input: &Input) -> BattleController {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let mut run = Run::load(&data, level, &prefabs, input).unwrap();
    run.initial = run.cap;
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    b
}

#[test]
fn ju_includes_half_hp_but_excludes_cripple() {
    let (mut b, owner, a, _) = crowd();
    let s = selector(&mut b, owner, "skill/skchr_ju_1", 2473391087346932474);
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    assert!(b.validates(&s, a));
    assert_eq!(pick(&mut b, &s, &[a]), [a]);
    mark(&mut b, a, "cripple", vec![]);
    assert!(pick(&mut b, &s, &[a]).is_empty());
    b.unit_mut(a).hp = b.unit(a).max_hp();
    assert!(!b.validates(&s, a));
}

#[test]
fn nhtank_checks_tile_height_and_indigo_live_flags_before_limiting() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1272_nhtank",
        -9076874960419438067,
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.character_mut(c).tile = b.grid(a);
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    let s = selector(
        &mut b,
        owner,
        "character/char_469_indigo",
        8320547654528544258,
    );
    mark(&mut b, c, "bind", vec![Flag::Unmovable]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    assert!(b.remove_buff_by_key(c, "bind"));
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
}

#[test]
fn aprot_adds_its_blockee_once_even_outside_the_circle() {
    let (mut b, owner, a, _) = crowd();
    let s = selector(
        &mut b,
        owner,
        "character/char_4025_aprot2",
        -6175053270633386864,
    );
    b.add_blockee(owner, a);
    let mut random = b.random_imp().clone();
    assert_eq!(pick(&mut b, &s, &[a]), [a]);
    assert_eq!(b.find_targets_at(&s, (100., 100.), None).unwrap(), [a]);
    assert_eq!(b.random_imp().next(), random.next());
    mark(&mut b, a, "invincible", vec![Flag::Invincible]);
    assert!(
        b.find_targets_at(&s, (100., 100.), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn r4_b6_rfrost_checks_owner_tile_before_ranking() {
    let (mut b, owner, a, c) = crowd();
    let s = selector(&mut b, owner, "skill/sktok_rfrost_1", 5946013984755857917);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    let (x, y) = b.ability_position(owner);
    b.set_position(a, (x + 1., y));
    b.update_current_tile(a, false);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn r4_b6_hlsprt_prioritizes_absolute_sp_loss_over_hp_ratio() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "enemy/enemy_10089_hlsprt", -5974684744126591457);
    b.unit_mut(a).hp = Fp::from(1);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    for id in [a, c] {
        b.unit_mut(id).sp.max = 10;
        b.unit_mut(id).sp.set(Fp::from(1));
    }
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.unit_mut(c).sp.max = 11;
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn papyrs_starts_at_the_input_tile_and_restarts_each_search() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        a,
        "projectile/projectile_chr_papyrs",
        7310907790754090486,
    );
    let mut board = crate::engine::Blackboard::default();
    board.put(
        "chain.max_target",
        crate::engine::BlackboardValue::Number(1.),
    );
    b.read_selector_board(&s, &board);
    let at = b.ability_position(a);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [a]);
    board.put(
        "chain.extra_value",
        crate::engine::BlackboardValue::Number(1.),
    );
    b.read_selector_board(&s, &board);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [a, c]);
    assert!(
        b.find_targets_at(&s, (at.0 - 1., at.1), None)
            .unwrap()
            .is_empty()
    );
    let by = b.reference(a);
    for id in [a, c] {
        b.unit_mut(id).hp = b.unit(id).max_hp();
    }
    b.unit_mut(c).created = b.unit(a).created + Fp::from(1);
    let mut pair = vec![a, c];
    let sort = crate::parts::sorts(39).unwrap();
    b.rank(&mut pair, sort, &by, 2);
    assert_eq!(pair, [c, a]);
    b.unit_mut(a).hp = Fp::from(10);
    b.rank(&mut pair, sort, &by, 2);
    assert_eq!(pair, [a, c]);
}

#[test]
fn inside_checks_ammo_without_requiring_an_active_cast() {
    let v = validator("character/char_498_inside", -9044766189154137248);
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_1013_chen2".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: 0,
            op: 0,
            card: 1,
            tile: Grid { row: 4, col: 5 },
            direction: 2,
        }],
    };
    let mut b = battle("main_01-01", &input);
    for _ in 0..32 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    assert!(v.class.validates(&b, id));
    b.skill_mut(id).duration_type = 0;
    assert!(!v.class.validates(&b, id));
}

fn filtered(b: &mut BattleController, s: &SelectorRef, mut tiles: Vec<Grid>) -> Vec<Grid> {
    b.selector(s)
        .class
        .clone()
        .post_filter_tiles(b, s, &mut tiles);
    tiles
}

#[test]
fn r4_b4_tree_trigger_searches_units_but_the_tree_node_queries_tiles() {
    use crate::stage::prefab::shipped::shipped_trigger;
    let (mut b, owner, a, c) = crowd();
    let mut searches = Searches::default();
    let slot = shipped_trigger("token/trap_218_fttree", 2452024951538501448, &mut searches);
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let trigger = b.unit(owner).triggers[slot.0].clone();
    b.reset_trigger(&trigger, &targeting());
    let s = b.trigger(&trigger).selector.clone().unwrap();
    assert!(b.find_tiles(&s).is_empty());
    assert!(b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), Some(a));
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(-1));
    assert!(b.hatred(c) > b.hatred(a));
    assert_eq!(b.find_targets(&s).unwrap(), [c, a]);
    assert!(b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), Some(c)); // _keepTarget is false.
}

#[test]
fn r4_b4_drink_limits_tiles_but_not_units_with_the_same_selector() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    for _ in 0..40 {
        b.on_tick(|_, _| {});
    }
    let owner = enemy(&b);
    b.release_from_blocker(owner);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1393_dhele_2",
        -5631870148375869177,
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    let mut ids = vec![a, c];
    b.selector(&s)
        .class
        .clone()
        .post_filter(&mut b, &s, &mut ids);
    assert_eq!(ids, [c, a]);
    let tiles = vec![b.grid(a), b.grid(c)];
    assert_eq!(filtered(&mut b, &s, tiles), [b.grid(c)]);
}

#[test]
fn minima_selectors_rank_opposite_crowds_before_hatred_and_fall_back_to_owner() {
    use crate::engine::{PlayerSide, Spawn, SpawnResult};
    let input = Input {
        squad: (1..)
            .zip(["char_201_moeshd", "char_208_melan", "char_123_fang"])
            .map(|(card, name)| Member {
                card,
                character: name.into(),
                phase: 0,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            })
            .collect(),
        operations: vec![],
    };
    let mut b = battle("main_01-01", &input);
    for _ in 0..330 {
        b.on_tick(|_, _| {});
    }
    let [a, c, neighbour] = [5, 3, 6].map(|col| Grid { row: 3, col });
    for (card, at) in (1..).zip([a, c, neighbour]) {
        let card = b.find_card(PlayerSide::Default, card).unwrap();
        let how = Spawn {
            free: true,
            force: true,
            ..Default::default()
        };
        assert!(matches!(
            b.spawn_card(card, at, 3, how),
            SpawnResult::Succeeded(Some(_))
        ));
    }
    for _ in 0..45 {
        b.on_tick(|_, _| {});
    }
    let owner = enemy(&b);
    let root = b.root_tile(owner).unwrap();
    let extra = b.bottom(neighbour).unwrap();
    for (path, expected) in [(4197246825844612288, a), (-410159312930825024, c)] {
        let mut b = b.clone();
        let s = selector(&mut b, owner, "enemy/enemy_1532_minima", path);
        let other = if expected == a { c } else { a };
        let preferred = b.bottom(other).unwrap();
        b.unit_mut(preferred)
            .overwrite(Attribute::TauntLevel, Fp::from(5));
        assert_eq!(filtered(&mut b, &s, vec![other, expected]), [expected]);
        b.leave_character_tiles(extra);
        assert_eq!(filtered(&mut b, &s, vec![other, expected]), [other]);
        mark(&mut b, preferred, "hidden", vec![Flag::Camouflage]);
        assert_eq!(filtered(&mut b, &s, vec![other, expected]), [expected]);
        assert_eq!(filtered(&mut b, &s, vec![other]), [root]);
    }
}

#[test]
fn dhele_prefers_its_blocker_to_the_highest_hatred_before_limiting() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    // The second operator is still invincible during Born.
    for _ in 0..40 {
        b.on_tick(|_, _| {});
    }
    let owner = enemy(&b);
    b.release_from_blocker(owner);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1393_dhele",
        -6486293251739868829,
    );
    let (first, second) = (b.grid(c), b.grid(a));
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    b.set_position(owner, b.ability_position(a));
    let draws = b.random_imp().drawn;
    assert_eq!(filtered(&mut b, &s, vec![first]), [first]);
    assert_eq!(filtered(&mut b, &s, vec![second, first]), [first]);
    b.add_blockee(a, owner);
    assert_eq!(b.blocker(owner), Some(a));
    assert_eq!(filtered(&mut b, &s, vec![second, first]), [second]);
    assert_eq!(b.random_imp().drawn, draws);
}

#[test]
fn nearl_ranks_occupied_tiles_by_hatred_then_tile_uid_before_filling_neighbours() {
    let (mut b, owner, a, c) = crowd();
    let s = selector(&mut b, owner, "skill/skchr_nearl2_3", 2187672139474909758);
    let Grid { row, col } = b.grid(owner);
    b.unit_mut(owner).direction = 1;
    let front = Grid { row, col: col + 1 };
    let back = Grid { row, col: col - 1 };
    let move_to = |b: &mut BattleController, id, tile: Grid| {
        b.set_position(id, tile.center());
        b.update_current_tile(id, false);
    };
    let draws = b.random_imp().drawn;
    move_to(&mut b, a, back);
    assert_eq!(filtered(&mut b, &s, vec![front, back]), [back]);
    move_to(&mut b, a, Grid { row: 1, col: 1 });
    assert_eq!(filtered(&mut b, &s, vec![back, front]), [front]);
    move_to(&mut b, a, back);
    move_to(&mut b, c, front);
    assert_eq!(filtered(&mut b, &s, vec![front, back]), [back]);
    let delta = b.hatred(a) - b.hatred(c);
    b.set_hatred_offset(c, delta);
    assert_eq!(b.hatred(a), b.hatred(c));
    let mut both = [front, back];
    both.sort_by_key(|&t| b.tile_uid(t));
    assert_eq!(filtered(&mut b, &s, vec![both[1], both[0]]), [both[0]]);
    assert_eq!(b.random_imp().drawn, draws);
}

#[test]
fn dusk_keeps_the_input_point_first_only_if_no_character_occupies_it() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "character/char_2015_dusk",
        3855720234356902856,
    );
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    b.selector_mut(&s).ability = Some(attack.clone());
    b.unit_mut(owner).direction = 1;
    let draws = b.random_imp().drawn;
    for center in [Grid { row: 1, col: 2 }, b.grid(owner)] {
        let Grid { row, col } = center;
        let front = Grid { row, col: col + 1 };
        let back = Grid { row, col: col - 1 };
        b.ability_mut(&attack).cast.point = center.center();
        let expected = if center == b.grid(owner) {
            [front, back]
        } else {
            [center, front]
        };
        assert_eq!(filtered(&mut b, &s, vec![back, center, front]), expected);
    }
    b.ability_mut(&attack).cast.point = (2., 2.);
    let left = Grid { row: 3, col: 2 };
    let right = Grid { row: 1, col: 2 };
    assert_eq!(filtered(&mut b, &s, vec![right, left]), [left, right]);
    assert_eq!(b.random_imp().drawn, draws);
}

#[test]
fn shrknt_searches_at_the_input_but_checks_roots_at_the_parent_transform() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    b.release_from_blocker(id);
    let at = Grid { row: 1, col: 1 };
    b.set_position(id, at.center());
    b.update_current_tile(id, false);
    for outside in [true, false] {
        let mut b = b.clone();
        let changes = [("_allowOutRangeTile", json!(0))];
        let s = selector_with(
            &mut b,
            owner,
            "enemy/enemy_10047_shrknt",
            4321907944691585156,
            if outside { &[] } else { &changes },
        );
        let expected = if outside { vec![at] } else { vec![] };
        assert_eq!(b.find_tiles_at(&s, at.center()), expected);
        let here = b.grid(owner);
        b.set_position(id, here.center());
        b.update_current_tile(id, false);
        assert_eq!(b.find_tiles_at(&s, here.center()), [here]);
    }
}

#[test]
fn shrknt_retains_the_current_tile_limit_until_reset() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_10047_shrknt",
        4321907944691585156,
    );
    let initial = b.selector(&s).given.most;
    let mut board = crate::engine::Blackboard::default();
    board.put("max_cnt", crate::engine::BlackboardValue::Number(7.));
    assert_ne!(initial, 7);
    b.read_selector_board(&s, &board);
    assert_eq!(b.selector(&s).given.most, 7);
    b.read_selector_board(&s, &Default::default());
    assert_eq!(b.selector(&s).given.most, 7);
    b.reset_selector(&s, &targeting(), None);
    assert_eq!(b.selector(&s).given.most, initial);
    // Reset without SetData takes the ability's board, not the last one handed to the selector.
    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let target = b.targeting(&attack);
    b.read_selector_board(&s, &board);
    b.bind_selector(&s, &target, None);
    assert_eq!(b.selector(&s).given.most, initial);
}

#[test]
fn projectile_tile_reset_overrides_the_payload_limit_with_the_ability_limit() {
    use crate::engine::{Blackboard, BlackboardValue::Number};
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_candle",
        2154143058173926986,
    );
    b.selector_mut(&s).object = 1;
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let mut board = Blackboard::default();
    board.put("max_cnt", Number(1.));
    b.merge_ability_board(&a, &board);
    board.put("max_cnt", Number(3.));
    b.read_selector_board(&s, &board);
    assert_eq!(b.selector(&s).given.most, 3);
    b.bind_selector(&s, &b.targeting(&a), None);
    assert_eq!(b.selector(&s).given.most, 1);
}

#[test]
fn shrknt_can_keep_two_targets_on_the_same_tile() {
    let (b, owner, a, _) = crowd();
    let here = b.grid(a);
    for (allow, expected) in [(1, vec![here, here]), (0, vec![here])] {
        let mut b = b.clone();
        let s = selector_with(
            &mut b,
            owner,
            "enemy/enemy_10047_shrknt",
            4321907944691585156,
            &[("_allowDuplicatedRootTile", json!(allow))],
        );
        let child = b.selector(&s).children[0].clone();
        b.selector_mut(&child).given.most = 2;
        b.selector_mut(&s).given.most = 2;
        assert_eq!(b.find_tiles_at(&s, here.center()), expected);
    }
}

#[test]
fn milu_promotes_only_matching_enemies_after_the_same_shuffle_as_kafka() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let tiles = vec![Grid { row: 1, col: 1 }, Grid { row: 1, col: 2 }];
    let mut random = b.random_imp().clone();
    let mut shuffled = tiles.clone();
    random.shuffle(&mut shuffled, 2);
    let next = random.next();
    b.set_position(id, shuffled[1].center());
    b.update_current_tile(id, false);
    // Kafka's category mask is zero (2B3AFFC, 2BF7E60), even with an enemy on the tile.
    for (key, path, promotes) in [
        ("skill/skchr_kafka_2", 707390726095864463, false),
        ("skill/skchr_milu_2", 5755614623370257571, true),
    ] {
        let mut b = b.clone();
        let s = selector(&mut b, owner, key, path);
        let mut expected = shuffled.clone();
        if promotes {
            expected.swap(0, 1);
        }
        assert_eq!(filtered(&mut b, &s, tiles.clone()), expected);
        assert_eq!(b.random_imp().next(), next);
    }
}

#[test]
fn doroth_keeps_a_flying_enemy_tile_but_not_a_character_tile() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "character/char_4048_doroth",
        -7000181603759254023,
    );
    let at = Grid { row: 1, col: 1 };
    b.set_position(id, at.center());
    b.update_current_tile(id, false);
    let tiles = vec![b.grid(owner), at];
    assert!(filtered(&mut b, &s, tiles.clone()).is_empty());
    b.set_motion(id, MotionMode::Fly);
    assert_eq!(filtered(&mut b, &s, tiles), [at]);
}

#[test]
fn ddlamb_rounds_the_input_instead_of_using_the_owner() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_enemy_ddlamb",
        8909284416191518372,
    );
    assert_eq!(b.find_tiles_at(&s, (2.49, 1.)), [Grid { row: 1, col: 2 }]);
    assert_eq!(b.find_tiles_at(&s, (2.5, 1.)), [Grid { row: 1, col: 2 }]);
    assert_eq!(b.find_tiles_at(&s, (2.51, 1.)), [Grid { row: 1, col: 3 }]);
    assert!(b.selector_contains(&s, (100., 100.), false));
}

#[test]
fn nhtank_refunds_a_target_death_but_not_an_interrupted_precast() {
    use crate::entity::FinishReason;
    let key = "enemy_1272_nhtank";
    let mut b = battle("act17mini_05", &Input::default());
    let route = b.stage().routes.level[14].clone().unwrap();
    let id = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            key,
            route,
            &Default::default(),
        )
        .unwrap();
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    let i = b.find_enemy_skill(id, "PollutedRangedAtk", true).unwrap();
    let skill = &b.enemy(id).skills[i];
    let behaviour = skill.spec.behaviours[0].clone();
    let ability = skill.ability.clone();
    assert!(b.at_precast(&ability));
    let cost = skill.spec.cost;
    assert!(cost > 0);
    b.clear_sp(id, true);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    for (reason, expected) in [
        (FinishReason::Interrupted, 0),
        (FinishReason::TargetDead, cost),
    ] {
        let mut b = b.clone();
        behaviour.cast_finish(&mut b, id, i, reason);
        assert_eq!(b.unit(id).sp.value(), Fp::from(expected));
    }
    let off = Shipped::sample(
        "enemy/enemy_1272_nhtank",
        &[("_recoverSpIfNoTarget", json!(0))],
        |_, _, h| {
            let d = &h.components[&h.ids[&5120164570704560653]].data;
            let read = crate::parts::find(
                crate::parts::ENEMY_SKILL_BEHAVIOURS,
                "RecoverSpForEnemySkill",
            )
            .unwrap();
            Faults::read(|f| read(&mut super::super::super::Raw(f, d))).unwrap()
        },
    );
    off.cast_finish(&mut b, id, i, FinishReason::TargetDead);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    b.unit_mut(id).sp.set(Fp::from(cost));
    b.reset_cooldown(&ability, false);
    assert!(b.trigger_enemy_skill(id, i, Some(id), false));
    assert!(b.affecting(&ability));
    assert!(!b.at_precast(&ability));
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    assert!(b.finish_cast(&ability, FinishReason::TargetDead, false));
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
}

#[test]
fn noirc2_filters_on_the_current_stack_of_its_counter() {
    use crate::entity::{AbilityBuff, BuffData, OverrideType};
    let (mut b, owner, id) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "character/char_1030_noirc2",
        2095674815261792987,
    );
    let key = "noirc2_t_2[attackCount]";
    let mut counter = BuffData::from(Buff {
        key: key.into(),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    });
    counter.limits.kind = OverrideType::Stack;
    counter.limits.most = 4;
    let grant = AbilityBuff {
        data: counter.into(),
        board: Default::default(),
    };
    for _ in 0..4 {
        b.new_buff(id, Some(owner), &grant, None);
    }
    assert_eq!(pick(&mut b, &s, &[id]), [id]);
    b.unstack_buffs(id, key, None, (1, true));
    assert!(pick(&mut b, &s, &[id]).is_empty());
}

#[test]
fn x40_wisdel_and_siege_remove_build_slots_before_shrinking_without_draws() {
    let (b, owner, other) = edited_neighbours(|_| {});
    let here = b.grid(owner);
    let a = b.grid(other);
    let c = Grid {
        row: here.row,
        col: here.col + 1,
    };
    let far = Grid {
        row: here.row,
        col: here.col + 2,
    };
    assert_eq!(a.row, here.row + 1);
    for (key, path, empty, occupied) in [
        (
            "skill/skchr_wisdel_3",
            7608985129167683739,
            vec![a, c],
            vec![c, far],
        ),
        (
            "character/char_1035_wisdel",
            8470049151863188959,
            vec![a],
            vec![c],
        ),
        (
            "skill/skchr_siege2_3",
            -2101696823433779005,
            vec![far, a, c],
            vec![far, c],
        ),
    ] {
        let mut b = b.clone();
        let s = selector(&mut b, owner, key, path);
        let draws = b.random_imp().drawn;
        assert_eq!(
            filtered(&mut b, &s, vec![far, a, c, here]),
            occupied,
            "{key}"
        );
        b.leave_character_tiles(other);
        assert_eq!(filtered(&mut b, &s, vec![far, a, c, here]), empty, "{key}");
        if key == "skill/skchr_wisdel_3" {
            let diagonal = Grid {
                row: a.row,
                col: c.col,
            };
            assert_eq!(filtered(&mut b, &s, vec![far, diagonal]), [diagonal, far]);
        }
        assert_eq!(b.random_imp().drawn, draws);
    }
}

#[test]
fn x40_wisdel_and_nearl_load_with_their_linked_tokens() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = &crate::stage::prefab::shipped::LEVEL_INPUTS;
    for key in ["char_1014_nearl2", "char_1035_wisdel"] {
        let input = Input {
            squad: vec![Member {
                card: 0x8000_0001,
                character: key.into(),
                phase: 2,
                level: 90,
                favor: 0,
                potential: 0,
                skill: 2,
                skill_level: 10,
                skin: None,
                module: None,
            }],
            operations: vec![],
        };
        let run = Run::load(&data, "main_01-01", prefabs, &input).unwrap();
        assert!(
            run.squad
                .iter()
                .any(|d| d.member.character == key && d.linked != 0)
        );
    }
}

#[test]
fn x38_preset_pillar_falls_away_from_the_operator_who_hits_it() {
    use crate::engine::By;
    let card = 0x8000_0001;
    let input = Input {
        squad: vec![Member {
            card,
            character: "char_208_melan".into(),
            phase: 1,
            level: 55,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: 0,
            op: 0,
            card,
            tile: Grid { row: 5, col: 4 },
            direction: 1,
        }],
    };
    let mut b = battle("main_09-08", &input);
    for _ in 0..32 {
        b.on_tick(|_, _| {});
    }
    let [_, pillar, next, _] = [1, 2, 3, 4].map(|n| {
        b.predefined_character(&format!("trap_043_dupilr#{n}"))
            .unwrap()
    });
    let source = b
        .operators()
        .find(|(_, m)| m.character == "char_208_melan")
        .unwrap()
        .0;
    let s = b
        .unit(pillar)
        .selectors
        .iter()
        .find(|s| b.selector(s).class.ignores_hit_range())
        .unwrap()
        .clone();
    let mut control = b.clone();
    control.reset_selector(&s, &targeting(), None);
    assert!(!control.in_hit_range(next, Some(pillar), control.grid(pillar)));
    assert!(control.validates(&s, next));
    control.selector_mut(&s).class = Shipped::sample("skill/sktok_dupilr", &[], |_, _, h| {
        let c = &h.components[&h.ids[&-3286852421249086064]];
        let read = crate::parts::find(crate::parts::SELECTORS, "AdvancedSelector").unwrap();
        Faults::read(|f| read(&mut super::super::Raw(f, &c.data))).unwrap()
    });
    assert!(!control.validates(&s, next));
    assert_eq!(b.grid(source), input.operations[0].tile);
    assert_eq!(b.grid(pillar), Grid { row: 5, col: 5 });
    assert_eq!(b.unit(pillar).direction, 0);
    let has = |b: &BattleController, key| b.stack_of(pillar, key, By::Anyone, false) > 0;
    for key in [
        "dupilr_trait[startdead]",
        "dupilr_trait[candead]",
        "duplir_s[DeadLike]",
    ] {
        for _ in 0..600 {
            if has(&b, key) {
                break;
            }
            b.on_tick(|_, _| {});
        }
        assert!(has(&b, key), "{key} at frame {}", b.fixed_frame_cnt());
        assert_eq!(b.unit(pillar).hp, Fp::from(1));
    }
    assert_eq!((b.unit(pillar).direction, b.unit(pillar).mode), (1, 0));
    assert!(b.skill_affecting(pillar));
}

#[test]
fn unsupported_filter_settings_name_the_shipped_field() {
    for (key, path, field, bad) in [
        (
            "skill/skchr_wisdel_3",
            7608985129167683739,
            "_tileSortType",
            json!(3),
        ),
        (
            "skill/sktok_dupilr",
            -3286852421249086064,
            "_postFilter",
            json!(999),
        ),
        (
            "character/char_423_blemsh",
            -8966484943908287186,
            "_abnormalComboWithHighPriority",
            json!(99),
        ),
        (
            "enemy/enemy_1272_nhtank",
            -9076874960419438067,
            "_heightType",
            json!(99),
        ),
        (
            "character/char_469_indigo",
            8320547654528544258,
            "_abnormalFlags",
            json!([999]),
        ),
        (
            "projectile/projectile_chr_papyrs",
            7310907790754090486,
            "_extraValidator",
            json!([0, 31]),
        ),
        (
            "projectile/projectile_chr_papyrs",
            7310907790754090486,
            "_filterType",
            json!(999),
        ),
        (
            "character/char_498_inside",
            -9044766189154137248,
            "_checkTypes",
            json!([2]),
        ),
        (
            "skill/skchr_nearl2_3",
            2187672139474909758,
            "_alwaysSort",
            json!(2),
        ),
        (
            "enemy/enemy_10047_shrknt",
            4321907944691585156,
            "_selectorIsTile",
            json!(2),
        ),
        (
            "character/char_1016_agoat2",
            7078754999802390403,
            "_postFilter",
            json!(999),
        ),
        (
            "skill/skchr_kafka_2",
            707390726095864463,
            "_extraFilterTypeList",
            json!([1]),
        ),
    ] {
        Shipped::sample(key, &[(field, bad)], |_, _, h| {
            let component = &h.components[&h.ids[&path]];
            let errors = Faults::read(|f| {
                if component.name.ends_with("Validator") {
                    super::super::ability::read_validator(f, h, component, None, &mut Vec::new())?;
                } else {
                    super::super::selector(
                        f,
                        h,
                        Some(path),
                        component.name.ends_with("TileSelector"),
                    )?;
                }
                Ok(())
            })
            .unwrap_err();
            assert!(
                errors.iter().any(|(name, _)| name == field),
                "{key}: {errors:?}"
            );
        });
    }
}
