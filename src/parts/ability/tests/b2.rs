use super::checks::changed;
use super::*;
use crate::engine::{Buff, action::FROM_PROJECTILE};
use crate::entity::{BuffData, FinishReason};
use crate::stage::prefab::shipped::LEVEL_INPUTS;

const DRONE: &str = "enemy_1145_atkspd";

/// 30A42E4: the exit check uses the locator, not merely the cell, in either direction.
#[test]
fn air_support_changes_its_disarm_only_at_the_exit() {
    let from = (Enemy, DRONE, TOGGLE);
    let checker = "AirSupportReachExitChecker";
    let activate = changed(
        from,
        checker,
        &[
            ("_isInitToggled", json!(0)),
            ("_toggleWhenReached", json!(1)),
        ],
    );
    for (own, initially) in [(&*SHIPPED, true), (&activate, false)] {
        let (mut b, _, id) = both();
        let a = attach_of(own, &mut b, id, from, &[]);
        let at = b.main_cursor(id);
        let (x, y) = b.cursor(at).data.end.center();
        b.cursor_mut(at).offset = (0., 0.);
        for (dx, disarmed) in [(0.06, initially), (0.04, !initially)] {
            b.enemy_mut(id).place((x + dx, y));
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, "atkspd_disarm"), usize::from(disarmed));
        }
    }
}

/// 3130354: a tile marker with gameplay or random actions is not a visual-only effect.
#[test]
fn b2_vtzepl_muzzle_group_requires_draw_free_cached_effects() {
    let (key, attack) = ("enemy_10026_vtzepl", "MultiRangedAttack");
    SHIPPED.ability(Enemy, key, attack).unwrap();
    let mut own = Shipped::open();
    own.effects(&["enemy_vtzepl_attack_start"]);
    let error = own.ability(Enemy, key, attack).err().unwrap();
    assert!(error.to_string().contains("_muzzleEffect"), "{error}");
}

#[test]
fn air_support_requires_a_visual_lock_marker() {
    let mut own = Shipped::open();
    SHIPPED.ability(Enemy, DRONE, TOGGLE).unwrap();
    own.effects(&["enemy_atkspd_buff_02"]);
    let error = own.ability(Enemy, DRONE, TOGGLE).err().unwrap();
    assert!(error.to_string().contains("_tileEffect"), "{error}");
}

/// 3030E7C / 29D30AC: calculate once before shooting but give the projectile the original hit.
#[test]
fn atkspd_precalculates_only_when_splitting_and_restores_the_projectile_hit() {
    let from = (Enemy, DRONE, "MultiRangedAttack");
    let unsplit = changed(from, from.2, &[("_splitDamage", json!(0))]);
    for (own, calculations) in [(&*SHIPPED, 1), (&unsplit, 0)] {
        let (mut b, target, id) = both();
        let a = attach_of(own, &mut b, id, from, &[]);
        let mut buff = BuffData::from(Buff {
            key: "glady_t_2".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        });
        buff.template = Some("glady_t_2".into());
        b.create_buff(
            (id, Some(id)),
            &buff.into(),
            Blackboard::default(),
            None,
            None,
        )
        .unwrap();
        b.overwrite_raw(id, Attribute::Atk, Fp::from(100), true);
        b.overwrite_raw(target, Attribute::Def, Fp::from(0), true);
        b.cast_start(&a);
        let hp = b.unit(target).hp;
        let start = b.trace().unwrap().len();
        for spell in 0..2 {
            b.ability_mut(&a).cast.spells = spell;
            b.apply_on_target(&a, Some(target), &b.ability_effects(&a));
        }
        let seen = b.trace().unwrap()[start..]
            .iter()
            .filter(|r| matches!(&r.event, Event::Node {class, ..} if class.0 == "Attribute"))
            .count();
        assert_eq!(seen, calculations);
        assert_eq!(b.unit(target).hp, hp);
        b.overwrite_raw(target, Attribute::Def, Fp::from(30), true);
        let list = b.shot_actions(&a, 0).unwrap();
        let mut s = b.snapshot();
        s.source = Some(id);
        s.target = Some(target);
        s.ability = Some(a.clone());
        let board = b.ability(&a).board.clone();
        assert!(b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
        assert_eq!(hp - b.unit(target).hp, Fp::from(70));
    }
}

/// 305A18C / 305AD3C: the drone flies from the marked base to the input's original tile.
#[test]
fn merbow_uses_the_air_support_base_as_route_source() {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act18d0_02", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 150);
    let id = b.enemies().next().unwrap().0;
    let start = b
        .tables()
        .of_type(false)
        .iter()
        .copied()
        .find(|&unit| buffs(&b, unit, "trap_airsup_base") != 0)
        .unwrap();
    let end = b.root_tile(id).unwrap();
    let from = (Enemy, "enemy_1141_merbow", "SummonEnemyToTileAbility");
    let a = attach(&mut b, id, from, &[]);
    b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, id));
    b.cast_start(&a);
    b.set_position(id, (4., 3.));
    b.update_current_tile(id, true);
    assert_ne!(b.root_tile(id), Some(end));
    b.cast_end(&a, FinishReason::Normal);
    let child = *b.tables().of_type(true).last().unwrap();
    assert_eq!(b.enemy(child).prefab_key(), DRONE);
    let route = &b.cursor(b.main_cursor(child)).data;
    assert_eq!((route.start, route.end), (b.grid(start), end));
}

/// 305A0A8 / 305B5DC: the equipment uses the cached tiles only on normal completion.
#[test]
fn vtcar_summons_on_its_selected_tiles_unless_interrupted() {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act37side_05", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 30);
    // Run the shipped equip on a live enemy without waiting for vtcar's second mode.
    let id = b.enemies().next().unwrap().0;
    b.set_position(id, (4., 3.));
    b.update_current_tile(id, true);
    let from = (Enemy, "enemy_10021_vtcar", "SummonEnemyToTileAbility");
    let a = attach(&mut b, id, from, &[]);
    b.ability_mut(&a).range.id = Some("x-4".into());
    b.reset(&a);
    b.cast_start(&a);
    let before = b.tables().of_type(true).len();
    let mut stopped = b.clone();
    stopped.cast_end(&a, FinishReason::Interrupted);
    assert_eq!(stopped.tables().of_type(true).len(), before);
    b.cast_end(&a, FinishReason::Normal);
    let spawned = &b.tables().of_type(true)[before..];
    assert!(!spawned.is_empty());
    for &child in spawned {
        assert_eq!(b.enemy(child).host_uid, b.instance_uid(id));
        assert!(matches!(
            b.enemy(child).prefab_key(),
            "enemy_10028_vtswd" | "enemy_10029_vtshld" | "enemy_10030_vtwand"
        ));
        assert_eq!(b.cursor(b.main_cursor(child)).data.end.center(), (0., 0.));
    }
}
