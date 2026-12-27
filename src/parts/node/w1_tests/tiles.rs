use super::*;
use crate::engine::action::{FROM_ABILITY, FROM_PROJECTILE};
use crate::entity::BattleSide;
use crate::parts::env::Env;
use std::sync::Arc;

#[test]
fn the_height_gate_only_accepts_characters_and_the_two_native_sources() {
    let (mut b, id, mut s) = owner();
    let list = gate(
        "aegiret_t_1",
        "CheckHeightTypeOfCharacterRootTile",
        "_heightType",
    );
    let tile = b.grid(id);
    for high in [true, false, true] {
        b.tile_mut(tile).highland = high;
        passes(&mut b, &mut s, &list, high);
    }
    let board = buff_board(&b, &s);
    assert!(b.run_actions(&list, Some(&board), FROM_ABILITY, &mut s));
    assert!(!b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
    let enemy = moving_enemy(&mut b);
    let at = b.root_tile(enemy).unwrap();
    b.tile_mut(at).highland = true;
    extra(&mut b, enemy, "height");
    s.buff = b.enabled_buffs(enemy, "height", By::Anyone).next();
    passes(&mut b, &mut s, &list, false);
}

#[test]
fn the_registered_root_outlives_a_position_change_until_the_tile_event() {
    let (mut b, id, mut s) = owner();
    let list = gate("enemy_cbagen_t_debuff", "CheckCurrentTileKey", "_tileKey");
    let enemy = moving_enemy(&mut b);
    let from = b.root_tile(enemy).unwrap();
    let to = b.grid(id);
    assert_ne!(from, to);
    extra(&mut b, enemy, "tile");
    s.buff = b.enabled_buffs(enemy, "tile", By::Anyone).next();
    b.tile_mut(from).key = "tile_grvtybtn".into();
    b.tile_mut(to).key = "tile_road".into();
    b.set_position(enemy, to.center());
    passes(&mut b, &mut s, &list, true);
    let occupied = gate(
        "enemy_duchns_pericdic_damage",
        "CheckTargetRootTile",
        "_targetType",
    );
    b.update_current_tile(enemy, true);
    passes(&mut b, &mut s, &list, false);
    passes(&mut b, &mut s, &occupied, true);
    let excluded = gate("enemy_crprp[mode]", "CheckCurrentTileKey", "_isExclude");
    passes(&mut b, &mut s, &excluded, true);
    b.enemy_mut(enemy).registered = None;
    passes(&mut b, &mut s, &excluded, false);
}

#[test]
fn root_character_precedes_tile_key_and_a_named_enemy_must_be_on_the_tile() {
    let (mut b, id, mut s) = owner();
    let at = b.grid(id);
    let mut check = row("enemy_ymmons_summon_illu", "CheckTargetRootTile");
    rejects(check.clone(), "_enemyKeys", Value::Null);
    let enemy = moving_enemy(&mut b);
    b.set_position(enemy, at.center());
    b.update_current_tile(enemy, true);
    let board = buff_board(&b, &s);
    let h = Some(&board);
    assert!(!b.run_actions(&load(&[check.clone()]).unwrap(), h, BUFF, &mut s));
    check["_enemyKeys"] = json!([b.unit_key(enemy)]);
    assert!(b.run_actions(&load(&[check]).unwrap(), h, BUFF, &mut s));
    let mut check = row("enemy_mpgrou_passive", "CheckTargetRootTile");
    check["_checkTileKey"] = json!(true);
    check["_tileKeys"] = json!([&*b.tile(at).key]);
    assert!(!b.run_actions(&load(&[check.clone()]).unwrap(), h, BUFF, &mut s));
    check["_hasCharacter"] = json!(false);
    assert!(b.run_actions(&load(&[check]).unwrap(), h, BUFF, &mut s));
}

#[test]
fn looking_up_a_system_neither_loads_nor_caches_it() {
    let node = row("enemy_act29side[buff_creator]", "CheckContainsEnvSystem");
    rejects(node.clone(), "_envSysKey", json!(7));
    let key = node["_envSysKey"].as_str().unwrap().to_owned();
    let list = load(&[node, row("enemy_dqwlpl_on_eat", "AssignValueToBB")]).unwrap();
    let def = Arc::new(Env {
        key: key.clone(),
        side: BattleSide::Neutral,
        defaults: Default::default(),
        input: Default::default(),
        managers: vec![],
        executors: vec![],
        release: None,
    });
    let (mut b, _, _) = edited_neighbours(|run| {
        Arc::make_mut(&mut run.stage.effects)
            .on_demand
            .insert(key.clone(), def);
    });
    let mut s = b.snapshot();
    for _ in 0..2 {
        passes(&mut b, &mut s, &list, false);
        assert!(b.env(&key).is_none());
        b.ensure_environment(&key);
        passes(&mut b, &mut s, &list, true);
        b.remove_env(&key);
    }
}
