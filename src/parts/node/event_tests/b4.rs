use super::*;

#[test]
fn b4_cnnon_releases_only_a_marked_passenger_at_the_shots_trace_point() {
    use crate::engine::{
        action::FROM_PROJECTILE,
        projectile::{Launch, Origin},
    };
    use crate::entity::{Aim, ProjectileEvent};
    use crate::stage::{AssetKind::Projectile, prefab::shipped::Shipped};
    let shipped = Shipped::open();
    let key = "projectile_trap_cnnon_small";
    let data = shipped.projectile(key).unwrap();
    let (mut b, owner, other) = edited_neighbours(|run| {
        run.templates.insert("empty".into(), Default::default());
    });
    let id = moving_enemy(&mut b);
    let a = crate::parts::ability::read::durbus::cannon(&mut b, owner, id, &shipped);
    let tile = b.grid(other);
    let p = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(a),
            start: Aim::Tile(b.grid(owner)),
            target: Aim::Tile(tile),
        })
        .unwrap();
    let payload = &b.shot(p).payload;
    let list = payload.actions[ProjectileEvent::Reached as usize].clone();
    let h = payload.board.clone();
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.projectile = Some(p);
    assert!(!b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s));
    assert!(b.unit(id).disappeared);
    s.buff = Some(attach(&mut b, owner, owner));
    let mark = node(
        "cnnon_t[mark_passenger]",
        "DurBusAbilityCheckPassengers",
        "_markCurrentPassengers",
    );
    assert!(b.run_actions(&mark, Some(&h), BUFF, &mut s));
    s.projectile = None;
    assert!(!b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s));
    s.projectile = Some(p);
    assert!(b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s));
    assert!(!b.unit(id).disappeared);
    assert_eq!(b.grid(id), tile);
    assert!(!b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s));
    let mut bad = token_projectile::prefab_node(Projectile, key, "DurBusAbilityReleasePassenger");
    bad["_releaseOnProjectileCurrentPos"] = json!(true);
    assert!(
        load(json!([bad]))
            .unwrap_err()
            .to_string()
            .contains("_releaseOnProjectileCurrentPos")
    );
}

#[test]
fn b4_cnnon_checks_its_named_bus_and_kills_only_the_last_hidden_passenger() {
    use crate::parts::ability::read::durbus::cannon;
    use crate::stage::{AssetKind::Projectile, prefab::shipped::Shipped};
    let (mut b, owner, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    cannon(&mut b, owner, id, &Shipped::open());
    let check = node(
        "cnnon_t[death]",
        "DurBusAbilityCheckPassengers",
        "_abilityName",
    );
    let board = b.boards.insert(Blackboard::default());
    let mut wrong = b.clone();
    wrong.write(Some(&board), "ability_name", V::String("missing".into()));
    assert!(!wrong.run_actions(&check, Some(&board), BUFF, &mut s));
    assert!(b.run_actions(&check, Some(&board), BUFF, &mut s));
    let mut raw = token_projectile::prefab_node(
        Projectile,
        "projectile_trap_cnnon_small_death",
        "DurBusAbilityKillPassengers",
    );
    let kill = checked_node(raw.clone(), "_killLastPassenger");
    raw["_killLastPassenger"] = json!(false);
    let skip = load(json!([raw])).unwrap();
    assert!(b.run_actions(&skip, Some(&board), BUFF, &mut s));
    assert!(b.alive(id));
    assert!(b.run_actions(&kill, Some(&board), BUFF, &mut s));
    assert!(!b.alive(id));
    assert!(!b.run_actions(&check, Some(&board), BUFF, &mut s));
    assert!(b.run_actions(&kill, Some(&board), BUFF, &mut s));
}

#[test]
fn b4_shpkg_burst_hits_around_the_snapshot_tile_with_the_action_board() {
    use crate::engine::action::FROM_PROJECTILE;
    use crate::stage::AssetKind::Enemy;
    let key = "enemy_shpkg_burst_hit";
    let root = Path::new("data/gamedata");
    let file = Path::new("data/prefabs/enemy/enemy_1545_shpkg.json");
    let buffs = BuffTable::new(root);
    let raw = BTreeMap::from([(key.into(), template(key))]);
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    let node = token_projectile::prefab_node(Enemy, "enemy_1545_shpkg", "CreateBuffOnTileInRange");
    let nodes = json!([node]);
    let actions = Log::load(|log| {
        t.ability_actions(
            Field::root(log, file, &nodes),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
        )
    })
    .unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(t.read));
    let mut s = b.snapshot();
    s.source = Some(moving_enemy(&mut b));
    let board = b.boards.insert(Blackboard::default());
    let hp = b.unit(id).hp;
    assert!(!b.run_actions(&actions, Some(&board), FROM_PROJECTILE, &mut s));
    let mut adjacent = b.grid(id);
    adjacent.col += 1;
    s.tile = Some(adjacent);
    let mut narrow = b.clone();
    narrow.write(Some(&board), "range_id", V::String("0-1".into()));
    assert!(narrow.run_actions(&actions, Some(&board), FROM_PROJECTILE, &mut s));
    assert_eq!(narrow.unit(id).hp, hp);
    assert!(b.run_actions(&actions, Some(&board), FROM_PROJECTILE, &mut s));
    assert!(b.unit(id).hp < hp);
}

#[test]
fn b4_quicksand_shadow_requires_a_unit() {
    let list = node(
        "tile_quicksand[trigger_falldown]",
        "DynamicChangeUnitShadow",
        "_enableShadow",
    );
    let (mut b, _, _, mut s) = owner();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.target = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b4_parrot_checks_nearest_center_not_the_cached_tile() {
    let list = node(
        "parrot_m1_t[ThrowTrigger]",
        "CheckDistanceToTileCenter",
        "_condType",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    for (y, pass) in [(2.8, true), (2.7, false)] {
        b.set_position(enemy, (3.7, y));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
}

#[test]
fn b4_dsdevr_effect_needs_the_target_transform_even_when_disabled() {
    use crate::stage::prefab::colliders::enemy_tree;
    let (mut b, id, _, mut s) = owner();
    let mut raw = row("enemy_dsdevr_effect_controller", "EnableEffectTransform");
    for enabled in [true, false] {
        raw["_enabled"] = json!(enabled);
        let list = checked_node(raw.clone(), "_enabled");
        let combat = std::sync::Arc::make_mut(&mut b.unit_mut(id).combat);
        combat.tree = enemy_tree("enemy_1529_dsdevr");
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        std::sync::Arc::make_mut(&mut b.unit_mut(id).combat).tree = Default::default();
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}

#[test]
fn b4_dsdevr_refreshes_the_attack_limit_only_on_addressed_modes() {
    let (mut b, id, _, mut s) = owner();
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let mut searches = crate::entity::Searches::default();
    let slot = crate::stage::prefab::shipped::shipped_selector(
        "enemy/enemy_1529_dsdevr",
        6289596774412883492,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    b.ability_mut(&attack).selector = Some(sel.clone());
    let board = b.boards.insert(Blackboard::default());
    let mut raw = row("enemy_dsdevr_dsshtr_t", "ModifyAttackMaxTarget");
    let list = checked_node(raw.clone(), "_maxTarget");
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.selector(&sel).given.most, 1);
    b.write(Some(&board), "max_target", V::Number(3.));
    for (mode, expected) in [(99, 1), (0, 3)] {
        raw["_modeIndex"] = json!(mode);
        let list = load(json!([raw])).unwrap();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.selector(&sel).given.most, expected);
        let own = b.board(Some(&b.ability(&attack).board));
        assert_eq!(own.int("max_target"), Some(expected as i32));
    }
}

#[test]
fn b4_clemnt_shot_takes_along_only_what_it_has_passed() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::{entity::Aim, stage::prefab::shipped::Shipped};
    let list = node(
        "clemnt_s2[projectile_hit]",
        "ForceSetToProjectilePosition",
        "_checkTargetDelayToProjectile",
    );
    let data = Shipped::open()
        .projectile("projectile_chr_clemnt_s2_lr")
        .unwrap();
    let loaded = templates(&["empty"], &Blackboard::default()).unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let to = moving_enemy(&mut b);
    b.set_position(to, (3., 2.));
    // Nothing on its way may stop it.
    for col in 0..=6 {
        let tile = b.tile_mut(crate::stage::GridPosition { row: 2, col });
        (tile.highland, tile.passable) = (false, 3);
    }
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, to, id));
    let attack = b.unit(id).modes[b.unit(id).mode].attack.clone().unwrap();
    // It flies where its source looks: 1 is right, 3 is left.
    for (from, look, taken) in [(3.3, 1, true), (3.3, 3, false), (2.7, 3, true)] {
        let mut b = b.clone();
        b.set_direction(id, look);
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Unit(id, attack.clone()),
                start: Aim::Fixed([from, 2., 0.]),
                target: Aim::Fixed([from, 2., 0.]),
            })
            .unwrap();
        b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
        let [now, ..] = b.shot(shot).position;
        assert!(!b.run_actions(&list, None, BUFF, &mut s), "not managed");
        let ptr = ObjectPtr::new(&b, shot);
        b.managed_shots(id).push(ptr);
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), taken);
        let x = if taken { now } else { 3. };
        assert_eq!(b.enemy(to).map_position(), (x, 2.));
    }
}

#[test]
fn b4_narant_explosion_asks_the_named_ability_who_is_around() {
    use crate::entity::Family;
    use crate::stage::{AssetKind::Character, prefab::shipped::Shipped};
    let key = "narant_s_3[AOE]";
    let root = Path::new("data/gamedata");
    let buffs = BuffTable::new(root);
    let raw = BTreeMap::from([("empty".into(), template("empty"))]);
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    let mut real = row(key, "AOEDamage");
    let mut read = |real: &Value| {
        let nodes = json!([real]);
        Log::load(|log| {
            t.ability_actions(
                Field::root(log, Path::new(FILE), &nodes),
                &Blackboard::default(),
                User {
                    log,
                    file: Path::new(FILE),
                    path: "actions",
                },
            )
        })
        .unwrap()
    };
    let list = read(&real);
    real["_abilityName"] = json!("missing");
    let missing = read(&real);
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(t.read));
    let to = moving_enemy(&mut b);
    let (x, y) = b.grid(id).center();
    b.set_position(to, (x, y));
    let found = Shipped::open()
        .ability(Character, "char_4138_narant", "EmptyAbility")
        .unwrap();
    b.unit_mut(id).searches = found.searches.into();
    b.set_up_searches(id);
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    b.give_ability(
        &a,
        id,
        &crate::entity::Assignment {
            family: Family::General,
            signal: None,
            range: crate::engine::RangeOptions {
                id: None,
                radius: -1.,
            },
            board: Default::default(),
        },
    );
    b.attach_ability(&a, id, false);
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    let board = b.boards.insert(Blackboard::default());
    let hp = b.unit(to).hp;
    assert!(!b.run_actions(&missing, Some(&board), BUFF, &mut s));
    assert_eq!(b.unit(to).hp, hp);
    let mut away = b.clone();
    away.set_position(to, (x + 5., y));
    away.run_actions(&list, Some(&board), BUFF, &mut s);
    assert_eq!(away.unit(to).hp, hp);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(b.unit(to).hp < hp);
}
