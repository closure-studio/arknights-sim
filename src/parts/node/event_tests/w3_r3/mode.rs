use super::*;

#[test]
fn r4_b4_tree_counts_only_unoccupied_tiles_when_requested() {
    let key = "trap_fttree_passive";
    let class = "CheckTileCntInAttackRange";
    let list = node(key, class, "_ignoreContainsCharacter");
    let (mut b, id, mut s) = deployed("char_4013_kjera", 0, 4);
    let sel = b.mode_selector(id).unwrap();
    let tiles = b.find_tiles(&sel);
    assert!(tiles.contains(&b.character(id).tile));
    let bb = b.boards.insert(Blackboard::default());
    b.write(Some(&bb), "cnt", V::Number((tiles.len() - 1) as f32));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let mut all = row(key, class);
    all["_ignoreContainsCharacter"] = json!(false);
    let all = load(json!([all])).unwrap();
    assert!(!b.run_actions(&all, Some(&bb), BUFF, &mut s));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn r4_b4_door_switch_needs_a_shadow_even_when_disabling_it() {
    use crate::stage::prefab::colliders::enemy_tree;
    let list = node(
        "enemy_ftprg[door_switch]",
        "EnableShadowController",
        "_enabled",
    );
    let (mut b, id, _, mut s) = owner();
    for (key, ok) in [("enemy_10071_ftprg", true), ("enemy_10009_sggem", false)] {
        std::sync::Arc::make_mut(&mut b.unit_mut(id).combat).tree = enemy_tree(key);
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), ok);
    }
}

#[test]
fn kjera_counts_current_low_tiles_before_comparing_with_cnt() {
    let list = node(
        "kjera_t_1",
        "CheckTileTypeCntInAttackRange",
        "_targetTileType",
    );
    let (mut b, id, mut s) = deployed("char_4013_kjera", 0, 4);
    let bb = b.boards.insert(talent("char_4013_kjera", 0, 3));
    let sel = b.mode_selector(id).unwrap();
    let tiles = b.find_tiles(&sel);
    assert!(tiles.len() >= 3);
    for (i, &at) in tiles.iter().enumerate() {
        b.tile_mut(at).highland = i >= 3;
    }
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    b.tile_mut(tiles[0]).highland = true;
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn clemnt_includes_side_hits_but_not_those_from_behind() {
    let list = node(
        "clemnt_t2[resistance]",
        "CheckIfTargetGridPosInFrontOfSourceDeployDirection",
        "_includeSameLine",
    );
    let (mut b, id, other, mut s) = owner();
    b.set_direction(id, 1);
    s.modifier = Modifier::heal(
        Fp::from(1),
        Some(ObjectPtr::new(&b, other)),
        ObjectPtr::new(&b, id),
    );
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    b.character_mut(other).tile.col -= 1;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    b.character_mut(other).tile.col += 2;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn tmoris_installs_reachable_fear_tiles_away_from_the_buff_source() {
    use crate::stage::GridPosition;
    let add = node("fear_buff", "AddFearTargetTiles", "_maxDegree");
    let remove = node("fear_buff", "RemoveFearTargetTiles", "_targetType");
    let (mut b, source, _, mut s) = owner();
    assert!(!b.run_actions(&add, None, BUFF, &mut s));
    let id = moving_enemy(&mut b);
    let tile = |col| GridPosition { row: 3, col };
    b.enemy_mut(id).place(tile(3).center());
    let own = attach(&mut b, id, source);
    s.buff = Some(own);
    let cross = |row| GridPosition { row, col: 5 };
    for (col, wanted) in [
        (
            2,
            vec![
                tile(4),
                GridPosition { row: 4, col: 4 },
                cross(1),
                cross(2),
                tile(5),
                tile(6),
                tile(7),
            ],
        ),
        (4, vec![tile(0), tile(1), tile(2)]),
    ] {
        b.character_mut(source).tile = tile(col);
        assert!(b.run_actions(&add, None, BUFF, &mut s));
        let (by, tiles) = b.enemy(id).fears.last().unwrap();
        assert_eq!(*by, own);
        assert_eq!(*tiles, wanted);
        assert!(b.run_actions(&remove, None, BUFF, &mut s));
        assert!(b.enemy(id).fears.is_empty());
    }
    let hole = LEVEL_INPUTS
        .tile(&Log::default(), "tile_hole")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    b.tile_mut(tile(1)).class = hole.class.clone();
    assert!(b.run_actions(&add, None, BUFF, &mut s));
    assert_eq!(b.enemy(id).fears.last().unwrap().1, [tile(0), tile(2)]);
    assert!(b.run_actions(&remove, None, BUFF, &mut s));
    s.buff = b
        .add_buff(
            id,
            None,
            crate::engine::Buff {
                key: "no_source".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    assert!(b.run_actions(&add, None, BUFF, &mut s));
    assert!(b.enemy(id).fears.last().unwrap().1.is_empty());
}

#[test]
fn x50_retimes_the_duration_of_a_channel_that_opts_in() {
    use crate::stage::{AssetKind::Skill, prefab::shipped::Shipped};
    use std::sync::Arc;
    let (mut b, id, _, mut s) = owner();
    let mut shipped = Shipped::open();
    let (key, class) = ("skchr_hsguma_3", "ChannelingMeleeAttack");
    shipped.set(Skill, key, (class, "_enableUpdateCooldown"), json!(1));
    let mut found = shipped.ability(Skill, key, class).unwrap();
    b.unit_mut(id).searches = Arc::new(found.searches);
    b.set_up_searches(id);
    for spec in &mut found.specs {
        spec.active = true;
    }
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    Arc::make_mut(&mut b.ability_mut(&a).meta).name = "S2Ability".into();
    b.attach_ability(&a, id, false);
    b.update_cooldown(&a, Fp::from(20), true, false);
    b.ability_mut(&a).cooldown.update(Fp::from(2));
    let list = node(
        "hadiya_s_2[extand_time]",
        "ExtendAbilityCooldown",
        "_keepPassedTime",
    );
    let bb = b.boards.insert(Blackboard::default());
    b.write(Some(&bb), "duration", V::Number(15.));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.remaining, Fp::from(33));
    assert_eq!(b.duration(&a), Fp::from(35));
}

/// 31B67E8 looks for targets in the range of mode 2, whatever the current one is.
#[test]
fn the_range_of_a_refused_mode_does_not_pass_for_an_empty_one() {
    use crate::engine::{BattleError, BuffEvent};
    use crate::read::{Log, Rule};
    let (mut b, id, mut s) = deployed("char_394_hadiya", 1, 3);
    let own = &b.game().unwrap().run.templates["hadiya_t_1"];
    let list = own.lists[&BuffEvent::BuffTrigger].clone();
    let bb = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert!(b.game().unwrap().checked_result().is_ok());
    let error = Log::load::<()>(|log| {
        Err(log.refuse("test".as_ref(), "_modes[2]", Rule::Data("bad range")))
    });
    let refusal = crate::entity::Refusal(error.unwrap_err().into());
    std::sync::Arc::make_mut(&mut b.unit_mut(id).combat).modes[2].refusal = Some(refusal);
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let error = b.game().unwrap().checked_result().unwrap_err();
    assert!(matches!(error, BattleError::Mode(error) if error.mode == 2));
}

#[test]
fn hadiya_extends_the_period_without_losing_elapsed_time() {
    let list = node(
        "hadiya_s_2[extand_time]",
        "ExtendAbilityCooldown",
        "_keepPassedTime",
    );
    let (mut b, id, mut s) = deployed("char_394_hadiya", 1, 3);
    let a = b.named_ability(id, "S2Ability").unwrap();
    b.change_cooldown(&a, Fp::from(20), true, false);
    b.ability_mut(&a).cooldown.update(Fp::from(2));
    let bb = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(20));
    let extra = b.skill(id).board.number("extra.duration").unwrap();
    b.write(Some(&bb), "duration", V::Number(extra));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    let timer = &b.ability(&a).cooldown;
    assert_eq!(
        (timer.period, timer.remaining),
        (Fp::from(35), Fp::from(33))
    );
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&bb), BUFF, &mut s));
}
