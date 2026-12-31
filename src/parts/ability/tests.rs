//! Shipped abilities on a unit of a battle, with what stands beside them in their prefabs.
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{Arg, BattleEvent, By, Listener};
use crate::engine::{
    Attribute, BattleController, Blackboard, BlackboardValue, Fp, InstanceId, Modifier, ObjectPtr,
    RangeOptions, Reason, UnitEvent, context::AttackInfo, edited_neighbours,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Assignment, BuffTemplate, Character as Operator, DamageType, Element,
    Family, MountKind, ProjectileEvent,
};
use crate::parts::NODES;
use crate::parts::buff::BuffTable;
use crate::parts::node::{Subject, Templates, User};
use crate::read::Log;
use crate::stage::AssetKind::{self, Character, DynamicAbility, Enemy, Module, Skill};
use crate::stage::prefab::shipped::Shipped;
use crate::stage::{GameData, Input, Member, PrefabData, Run};
use crate::trace::{Event, Record};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

mod a3;
mod a5;
mod a6;
mod angel2;
mod around;
mod b1;
mod b2;
mod casts;
mod charge;
mod checks;
mod conditional;
mod emitters;
mod extras;
mod funnels;
mod hits;
mod leizi2;
mod listeners;
mod spells;
mod steals;
mod summons;
mod traces;
mod whitw2;

static SHIPPED: LazyLock<Shipped> = LazyLock::new(Shipped::open);

/// What the buffs of these tests do, for the battle of others.
static KNOWN: LazyLock<BTreeMap<String, BuffTemplate>> = LazyLock::new(|| {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (data, file) = (
        root.join("data"),
        Path::new("battle/buff_template_data.json"),
    );
    let raw = serde_json::from_slice(&std::fs::read(data.join(file)).unwrap()).unwrap();
    let prefabs = PrefabData::open(&root.join("prefab_data")).unwrap();
    let (buffs, breaks) = (BuffTable::new(&data), BTreeMap::new());
    let mut all = Templates::new(NODES, &raw, (&buffs, &breaks), (&data, &prefabs));
    let log = Log::default();
    let user = User {
        log: &log,
        file,
        path: "",
    };
    let own = Subject { own: true };
    let mut board = Blackboard::default();
    let shot = BlackboardValue::String("projectile_enemy_tyokai".into());
    board.put("projectile", shot);
    let failed = [
        "achunt_s_1[reached]",
        "agoat2_s_3[heal_clear]",
        "damage_resistance",
        "empty",
        "bryota_s_2_ally",
        "enemy_lrmzrd[unlock_skill]",
        "enemy_mcndog_focus",
        "enemy_mcndog_switch",
        "excu2_ammo_cost",
        "excu2_multi_attack[spell]",
        "fartth_t_1",
        "glady_t_2",
        "headb2_s_3",
        "leizi2_s_2[try_add_atk]",
        "leizi2_t_1[atk_up]",
        "leizi2_t_1[buff_start]",
        "leizi2_t_1[trigger]",
        "modify_sp[start]",
        "oxi_t_2_trail",
        "palico_t_1[check]",
        "projectile_on_killed",
        "skybx_s_2[counter]",
        "steal_attr_target",
        "switch_mode_restart_fsm",
        "tmslot_s_2[mark]",
        "tmslot_tr",
        "whitw2_t[try_silenced]",
        "yato2_t1_mag_dmg",
    ]
    .map(|name| all.read(&[(name, own)], &board, user).is_err());
    let read = all.read;
    assert!(failed.iter().all(|&bad| !bad), "{:?}", log.failures());
    read
});

/// The first ability `class` of a prefab, attached to the unit `id` with this board.
fn attach(
    b: &mut BattleController,
    id: InstanceId,
    from: (AssetKind, &str, &str),
    board: &[(&str, f32)],
) -> AbilityRef {
    attach_of(&SHIPPED, b, id, from, board)
}
fn data(board: &[(&str, f32)]) -> Assignment {
    let mut own = Blackboard::default();
    for &(key, value) in board {
        own.put(key, BlackboardValue::Number(value));
    }
    Assignment {
        family: Family::General,
        signal: None,
        range: RangeOptions {
            id: None,
            radius: own.number("range_radius").unwrap_or(-1.),
        },
        board: Arc::new(own),
    }
}
fn attach_of(
    shipped: &Shipped,
    b: &mut BattleController,
    id: InstanceId,
    (kind, key, class): (AssetKind, &str, &str),
    board: &[(&str, f32)],
) -> AbilityRef {
    let found = shipped.ability(kind, key, class);
    let found = found.unwrap_or_else(|e| panic!("{key} {class}: {e}"));
    b.unit_mut(id).searches = Arc::new(found.searches);
    b.set_up_searches(id);
    let mut specs = found.specs;
    // The object of a skill is only on during the skill.
    specs.iter_mut().for_each(|spec| spec.active = true);
    let a = b.make_abilities(id, &specs).pop().unwrap();
    b.give_ability(&a, id, &data(board));
    b.attach_ability(&a, id, false);
    a
}
/// How many buffs with this key act on the unit.
fn buffs(b: &BattleController, id: InstanceId, key: &str) -> usize {
    b.enabled_buffs(id, key, By::Anyone).count()
}
/// Two operators, one next to the other.
fn two() -> (BattleController, InstanceId, InstanceId) {
    edited_neighbours(|run| run.templates.extend(KNOWN.clone()))
}
/// An operator and an enemy of the same battle.
fn both() -> (BattleController, InstanceId, InstanceId) {
    let (b, operator, _) = two();
    let enemy = b.enemies().next().unwrap().0;
    (b, operator, enemy)
}
/// A cast on this target, without waiting for the cooldown.
fn cast(b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
    b.ability_mut(a).cooldown.make_ready();
    assert!(b.cast_on(a, Some(target), None, false));
}
fn frames(b: &mut BattleController, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}

fn take_rolls(b: &mut BattleController, start: usize) -> Vec<f32> {
    b.take_trace().unwrap()[start..]
        .iter()
        .filter_map(|row| match row.event {
            Event::Dice { prob, .. } => Some(f32::from_bits(prob)),
            _ => None,
        })
        .collect()
}

#[test]
fn a4_martyr_launches_once_per_tile_even_after_reset() {
    let (mut b, id, _) = two();
    let a = attach(
        &mut b,
        id,
        (Enemy, "enemy_1527_martyr", "ProjectileToTileOnceAbility"),
        &[],
    );
    let at = b.grid(id);
    for (col, launches) in [(at.col, 1), (at.col, 0), (at.col + 1, 1)] {
        b.reset(&a);
        let before = b.shots().len();
        b.cast_on_tile(
            &a,
            crate::stage::GridPosition { col, ..at },
            &b.ability_effects(&a),
        );
        assert_eq!(b.shots().len(), before + launches);
    }
}

#[test]
fn a4_oxi_decay_holds_then_decreases_and_detaches() {
    let (mut b, id, _) = two();
    let a = attach(
        &mut b,
        id,
        (Skill, "skchr_oxi_2", "TargetCenteredAreaMeleeAttack"),
        &[
            ("damage_resistance", 0.75),
            ("skill_duration", 2.),
            ("shelter_hold_duration", 0.5),
        ],
    );
    b.ability_event(&a, AbilityEvent::CastStart);
    let buff = b
        .enabled_buffs(id, "damage_resistance", By::Anyone)
        .next()
        .unwrap();
    let value = |b: &BattleController| {
        b.board(b.unit(id).buffs.board(buff.uid))
            .number("damage_resistance")
            .unwrap()
    };
    frames(&mut b, 10);
    b.tick_ability(&a, b.delta_play_time_fp());
    assert_eq!(value(&b), 0.75);
    frames(&mut b, 20);
    b.tick_ability(&a, b.delta_play_time_fp());
    assert!((0.0..0.75).contains(&value(&b)));
    b.detach_ability(&a);
    assert_eq!(buffs(&b, id, "damage_resistance"), 0);
}

#[test]
fn a4_oxi_replaces_a_valid_input_with_its_position() {
    let (mut b, id, enemy) = both();
    let a = attach(
        &mut b,
        id,
        (Skill, "skchr_oxi_2", "TargetCenteredAreaMeleeAttack"),
        &[],
    );
    for input in [None, Some(ObjectPtr::new(&b, enemy))] {
        b.ability_mut(&a).cast.input = input;
        b.ability_mut(&a).cast.point = (-10., -10.);
        assert!(b.update_targets(&a, true));
        assert_eq!(
            b.ability(&a).cast.point,
            if input.is_some() {
                b.ability_position(enemy)
            } else {
                (-10., -10.)
            }
        );
        assert!(b.input_target(&a).is_none());
    }
}

#[test]
fn b4_dsdevr_only_spawns_marks_retained_at_the_next_fixed_step() {
    use crate::stage::prefab::shipped::LEVEL_INPUTS;
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act17side_07", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let ready = |b: &BattleController| {
        b.enemies()
            .map(|(id, _)| id)
            .find(|&id| b.alive(id) && b.root_tile(id).is_some())
    };
    for _ in 0..600 {
        if ready(&b).is_some() {
            break;
        }
        frames(&mut b, 1);
    }
    let id = ready(&b).unwrap();
    let from = (Enemy, "enemy_1529_dsdevr", "DsdevrMarkTileAuraAbility");
    let spawned = |b: &BattleController| {
        b.enemies()
            .filter(|(_, e)| {
                e.prefab_key() == "enemy_1529_dsdevr_2" && e.host_uid == b.instance_uid(id)
            })
            .map(|(id, _)| b.grid(id))
            .collect::<Vec<_>>()
    };
    for (key, max, expected) in [
        ("buff_dsdevr_remains", 2., 2),
        ("buff_dsdevr_remains", 1., 1),
        ("buff_dsdevr_mark", 1., 0),
    ] {
        let mut b = b.clone();
        let a = attach(&mut b, id, from, &[("markp2.max_target", max)]);
        let buff = crate::engine::Buff {
            key: key.into(),
            flags: vec![],
            lifetime: None,
            modifiers: vec![],
        };
        b.add_buff(id, Some(id), buff).unwrap().unwrap();
        b.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
        b.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
        frames(&mut b, 1);
        let first = b.root_tile(id).unwrap();
        for _ in 0..180 {
            if b.root_tile(id) != Some(first) {
                break;
            }
            frames(&mut b, 1);
        }
        b.emit(BattleEvent::UnitBorn, id, Arg::Nothing);
        frames(&mut b, 1);
        let nearer = b.root_tile(id).unwrap();
        assert_ne!(nearer, first);
        b.detach_ability(&a);
        assert!(spawned(&b).is_empty());
        let ranked = [nearer, first];
        frames(&mut b, 1);
        assert_eq!(spawned(&b), ranked[..expected.min(1)]);
        frames(&mut b, 2);
        assert_eq!(spawned(&b), ranked[..expected]);
    }
}

#[test]
fn b4_dhele_interrupts_the_current_child_by_membership_not_list_bounds() {
    use crate::parts::ability::group::Jobs;
    let from = (Enemy, "enemy_1393_dhele", "AbilitySequenceGroup");
    let field = "_interruptableSubAbilityIndice";
    let excluded = checks::changed(from, from.2, &[(field, json!([1, 2]))]);
    for (shipped, interrupted) in [(&*SHIPPED, true), (&excluded, false)] {
        let (mut b, _, id) = both();
        let a = attach_of(shipped, &mut b, id, from, &[]);
        assert_eq!(b.ability(&a).children.len(), 2);
        let first = b.ability(&a).children[0].0.clone();
        b.ability_mut(&a).own.get_mut::<Jobs>().selected = Some(0);
        b.ability_mut(&a).cast.active = true;
        b.ability_mut(&first).cast.active = true;
        assert!(b.interrupt_ability(&a));
        assert_eq!(!b.ability(&first).cast.active, interrupted);
    }
}

#[test]
fn b5_bbrain_counts_locked_targets_at_spell_on_and_reuses_the_original_values() {
    let run = Run::load(
        &GameData::open(Path::new("data")).unwrap(),
        "act19side_08",
        &crate::stage::prefab::shipped::LEVEL_INPUTS,
        &Input::default(),
    )
    .unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b
        .stage()
        .routes
        .level
        .iter()
        .flatten()
        .next()
        .unwrap()
        .clone();
    let mut spawn = || {
        b.spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1531_bbrain",
            route.clone(),
            &Default::default(),
        )
        .unwrap()
    };
    let (owner, other) = (spawn(), spawn());
    frames(&mut b, 2);
    let group = b
        .unit(owner)
        .parts
        .iter()
        .find(|a| &*b.ability(a).meta.object_name == "AoeM2")
        .unwrap()
        .clone();
    let links = b.ability(&group).children.clone();
    assert_eq!(links.len(), 3);
    let attack = links[1].0.clone();
    let stun = links[2].0.clone();
    assert_eq!(&*b.ability(&stun).meta.object_name, "HighlandStun");
    b.ability_mut(&group).cooldown.make_ready();
    for (child, expected) in [(&stun, false), (&attack, true)] {
        b.ability_mut(child).cast.active = true;
        assert_eq!(b.affecting(&group), expected);
        b.ability_mut(child).cast.active = false;
    }
    let board = b.ability(&stun).board.clone();
    let initial = b.board(Some(&board)).number("stun").unwrap();
    let hit = b.damage_node(&attack).unwrap();
    let scale = b.hit_state(&hit).scale;
    assert!(initial > 0. && scale > Fp::from(0));
    let targets = [owner, other].map(|id| ObjectPtr::new(&b, id));
    for (count, event, divisor) in [
        (2, AbilityEvent::CastStart, 1),
        (2, AbilityEvent::SpellOn, 2),
        (0, AbilityEvent::SpellOn, 2),
        (1, AbilityEvent::SpellOn, 1),
    ] {
        for a in [&attack, &stun] {
            b.ability_mut(a).cast.targets = targets[..count].to_vec();
            b.ability_event(a, event);
        }
        assert_eq!(b.hit_state(&hit).scale, scale / Fp::from(divisor));
        assert_eq!(
            b.board(Some(&board)).number("stun"),
            Some(initial / divisor as f32)
        );
    }
}

#[test]
fn a1_skybx_children_forward_only_counted_events_to_one_group_counter() {
    use crate::parts::behaviour::counter::Count;
    let (mut b, id, _) = two();
    let from = (Character, "char_4213_skybx", "BurstAttackGroup");
    let group = attach(&mut b, id, from, &[("trigger_time", 4.)]);
    b.unit_mut(id).parts.push(group.clone());
    let i = b.behaviour_index::<Count>(&group).unwrap();
    let children = b.ability(&group).children.clone();
    assert_eq!(children.len(), 2);
    for (n, (child, _)) in children.iter().enumerate() {
        b.ability_event(child, AbilityEvent::SpellEnd);
        assert_eq!(b.behaviour::<Count>(&group, i).used, n as i32);
        b.ability_event(child, AbilityEvent::SpellOn);
        assert_eq!(b.behaviour::<Count>(&group, i).used, n as i32 + 1);
        b.ability_event(child, AbilityEvent::CastEnd);
    }
}

#[test]
fn b4_wintun_self_selector_adds_only_an_explicit_input_tile() {
    let (mut b, owner, other) = two();
    let a = attach(
        &mut b,
        owner,
        (Enemy, "enemy_10044_wintun", "ProjectileToTileAbility"),
        &[],
    );
    let selector = b.ability_selector(&a).unwrap();
    assert_eq!(b.find_targets(&selector).unwrap(), [owner]);
    assert!(b.find_tiles(&selector).is_empty());
    b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, other));
    assert!(b.update_targets(&a, false));
    assert_eq!(b.ability(&a).cast.tiles, [b.root_tile(other).unwrap()]);
    b.ability_mut(&a).cast.input = None;
    assert!(b.update_targets(&a, false));
    assert!(b.ability(&a).cast.tiles.is_empty());
}

#[test]
fn a1_bobb_projects_the_first_enemy_onto_the_facing_axis() {
    let (mut b, id, _) = both();
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let from = (Character, "char_487_bobb", "ProjectileToTileAbility");
    let a = attach(&mut b, id, from, &[]);
    let s = b.ability_selector(&a).unwrap();
    let mut targeting = b.targeting(&a);
    targeting.range.id = Some("x-4".into());
    b.reset_selector(&s, &targeting, None);
    let own = b.grid(id);
    let (x, y) = own.center();
    b.set_position(enemy, (x + 1., y + 1.));
    b.unit_mut(enemy)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    let child = b.selector(&s).children[0].clone();
    assert_eq!(b.find_targets(&child).unwrap(), [enemy]);
    let mut vertical = own;
    vertical.row += 1;
    let mut horizontal = own;
    horizontal.col += 1;
    for (direction, expected) in [
        (0, vertical),
        (1, horizontal),
        (2, vertical),
        (3, horizontal),
    ] {
        b.unit_mut(id).direction = direction;
        assert_eq!(b.find_tiles_at(&s, (x, y)), [expected]);
    }
}

#[test]
fn r4_b6_extra_passive_lasts_until_detach_not_cast_end() {
    let (mut b, id, target) = both();
    let a = attach(&mut b, id, (Skill, "skchr_tiger_1", "MeleeAttack"), &[]);
    assert_eq!(buffs(&b, id, "tiger_s_1"), 1);
    cast(&mut b, &a, target);
    b.interrupt_ability(&a);
    assert_eq!(buffs(&b, id, "tiger_s_1"), 1);
    b.detach_ability(&a);
    assert_eq!(buffs(&b, id, "tiger_s_1"), 0);
}

/// 3118ED4, 31190AC and 31191F4, 3119448, 31195F8.
#[test]
fn r4_b4_excu2_spares_both_the_shot_and_its_buff() {
    use crate::parts::behaviour::counter::Count;
    let (mut b, id, _) = two();
    let mut shipped = Shipped::open();
    let attack = (Character, "char_1032_excu2", "MeleeAttack");
    // The second attack, unlike the default one, has the counter.
    shipped.drop(attack.0, attack.1, attack.2);
    let a = attach_of(&shipped, &mut b, id, attack, &[]);
    let i = b.behaviour_index::<Count>(&a).unwrap();
    // lifeTimeType = Immediately: only BuffNew survives the event.
    let uid = b.instance_uid(id);
    let grants = |b: &BattleController| {
        b.trace().unwrap().iter().filter(|row| matches!(&row.event,
            Event::BuffNew { key, source, uid: target, .. } if key == "excu2_ammo_cost" && *source == uid && *target == uid
        )).count()
    };
    b.behaviour_mut::<Count>(&a, i).skip_next = true;
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(b.behaviour::<Count>(&a, i).used, 0);
    assert_eq!(grants(&b), 0);
    b.ability_event(&a, AbilityEvent::CastEnd);
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(grants(&b), 1);
    assert_eq!(b.behaviour::<Count>(&a, i).used, 1);
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(grants(&b), 1);
}

#[test]
fn b2_excu2_extra_attack_forwards_to_the_original_ammo_counter() {
    use crate::parts::behaviour::counter::Count;
    let (mut b, id, _) = two();
    let mut shipped = Shipped::open();
    let key = "char_1032_excu2";
    let mut second = |b: &mut BattleController, name| {
        shipped.drop(Character, key, name);
        attach_of(&shipped, b, id, (Character, key, name), &[])
    };
    let attack = second(&mut b, "MeleeAttack");
    let extra = second(&mut b, "MultiMeleeAttack");
    b.unit_mut(id).parts.push(attack.clone());
    let i = b.behaviour_index::<Count>(&attack).unwrap();
    b.ability_event(&extra, AbilityEvent::SpellEnd);
    assert_eq!(b.behaviour::<Count>(&attack, i).used, 0);
    b.ability_event(&extra, AbilityEvent::SpellOn);
    assert_eq!(b.behaviour::<Count>(&attack, i).used, 1);
}

#[test]
fn casting_buffs_last_from_the_start_of_a_cast_to_its_finish() {
    let pinecn = (Skill, "skchr_pinecn_1", "MeleeAttack");
    let skzjbc = (Enemy, "enemy_2090_skzjbc", "EmptyAnimatedAbility");
    for (from, key, pierces, stays, casts) in [
        (pinecn, "pinecn_s_1", 250, 1, 0),
        (skzjbc, "skzjbc_during_skill", 0, 0, 2),
    ] {
        let (mut b, id, target) = both();
        let board = [("def_penetrate_fixed", 250.), ("duration", 5.)];
        let a = attach(&mut b, id, from, &board);
        let state = |b: &BattleController| {
            let pierce = b.unit(id).get(Attribute::DefPenetrateFixed);
            (buffs(b, id, key), pierce)
        };
        let (on, off) = ((1, Fp::from(pierces)), (0, Fp::from(0)));
        assert_eq!(state(&b), off, "{key}");
        // On before the predelay already. A new cast replaces the buff of the running one.
        cast(&mut b, &a, target);
        assert_eq!(state(&b), on, "{key}");
        for _ in 0..casts {
            assert!(b.cast_at(&a, (0., 0.), None, false));
            assert_eq!(state(&b), on, "{key}");
        }
        b.interrupt_ability(&a);
        assert_eq!(state(&b), off, "{key}");
        // With `_interruptAbilityOnDetach` 0 a detach discards the cast without finishing it.
        assert!(!b.ability(&a).meta.interrupt_on_detach);
        cast(&mut b, &a, target);
        b.detach_ability(&a);
        assert_eq!(buffs(&b, id, key), stays, "{key}");
    }
}

/// 31101BC: enemy_10075_mpwrj kills itself at SPELL_END (5), which a cast that is cut before its hit never reaches.
#[test]
fn actions_to_the_owner_wait_for_their_event() {
    for (cut, alive) in [(false, false), (true, true)] {
        let (mut b, target, id) = both();
        let boom = (Enemy, "enemy_10075_mpwrj", "MeleeAttack");
        let a = attach(&mut b, id, boom, &[("duration", 2.)]);
        assert!(b.cast_on(&a, Some(target), None, false));
        if cut {
            b.interrupt_ability(&a);
        }
        for _ in 0..90 {
            if !b.alive(id) {
                break;
            }
            b.emit(UnitEvent::Attack, id, Arg::Nothing);
            frames(&mut b, 1);
        }
        assert_eq!(b.alive(id), alive);
    }
}

/// skchr_siege_2 gains its `cost` at CAST_START (2) and has `_onlyRunOnce`, which counts within one cast (3110154).
#[test]
fn actions_that_run_once_come_back_with_the_next_cast() {
    let (mut b, id, target) = both();
    let from = (Skill, "skchr_siege_2", "MeleeAttack");
    let a = attach(&mut b, id, from, &[("cost", 5.), ("duration", 1.)]);
    let start = b.trace().unwrap().len();
    let gains = |b: &BattleController| -> Vec<i32> {
        let rows = b.trace().unwrap()[start..].iter();
        let gain = |row: &Record| match row.event {
            Event::CostMod { delta, .. } => Some(delta),
            _ => None,
        };
        rows.filter_map(gain).collect()
    };
    cast(&mut b, &a, target);
    assert_eq!(gains(&b), [5]);
    b.ability_event(&a, AbilityEvent::CastStart);
    assert_eq!(gains(&b), [5]);
    b.interrupt_ability(&a);
    cast(&mut b, &a, target);
    assert_eq!(gains(&b), [5, 5]);
}

const TOGGLE: &str = "ToggleablePassiveBuffAbility";

/// Frames in which the ability ticks too, as it is none of the unit's own.
fn pass(b: &mut BattleController, a: &AbilityRef, count: u32) {
    for _ in 0..count {
        frames(b, 1);
        b.tick_ability(a, b.delta_play_time_fp());
    }
}
/// `source` heals `target`, or hurts it by a negative `value`.
fn change_hp(b: &mut BattleController, source: InstanceId, target: InstanceId, value: i32) {
    let (by, to) = (Some(ObjectPtr::new(b, source)), ObjectPtr::new(b, target));
    let mut modifier = Modifier::heal(Fp::from(value.abs()), by, to);
    if value < 0 {
        let info = AttackInfo::new(Fp::from(-value), DamageType::Pure, Fp::from(1));
        modifier = Modifier::damage(Fp::from(-value), &info, by, to);
    }
    b.apply_modifier(target, &mut modifier, true);
}

/// 309B334 and 309AA64: enemy_1009_lurker hides. A hit that it deals shows it, and another one before the end of
/// `delay` puts the end off. While it is blocked, every frame does. A board without the entry leaves it to
/// `_restoreDelay` (309A4D8), also the empty one that an ability has without any (2689944).
#[test]
fn a_compound_toggle_comes_back_a_delay_after_the_last_thing_that_turned_it_off() {
    let lurker = (Enemy, "enemy_1009_lurker", TOGGLE);
    let mut own = Shipped::open();
    let field = ("AdvancedCompoundToggleChecker", "_restoreDelay");
    own.set(lurker.0, lurker.1, field, json!("3f800000"));
    comes_back(&SHIPPED, lurker, &[("delay", 1.)]);
    comes_back(&own, lurker, &[]);
}
fn comes_back(shipped: &Shipped, from: (AssetKind, &str, &str), board: &[(&str, f32)]) {
    let (mut b, target, id) = both();
    let a = attach_of(shipped, &mut b, id, from, board);
    let hidden = |b: &BattleController| buffs(b, id, "talent_1") == 1;
    pass(&mut b, &a, 5);
    assert!(hidden(&b));
    change_hp(&mut b, target, id, -1);
    assert!(hidden(&b), "only what it deals counts");
    change_hp(&mut b, id, target, -1);
    assert!(!hidden(&b));
    pass(&mut b, &a, 20);
    change_hp(&mut b, id, target, -1);
    pass(&mut b, &a, 29);
    assert!(!hidden(&b));
    pass(&mut b, &a, 2);
    assert!(hidden(&b));

    b.enemy_mut(id).blocker = ObjectPtr::new(&b, target);
    b.tick_ability(&a, b.delta_play_time_fp());
    assert!(!hidden(&b));
    b.enemy_mut(id).blocker = ObjectPtr::NULL;
    pass(&mut b, &a, 29);
    assert!(!hidden(&b));
    pass(&mut b, &a, 2);
    assert!(hidden(&b));
    b.detach_ability(&a);
    change_hp(&mut b, id, target, -1);
    assert!(!hidden(&b));
}

/// 309B420 asks isHeal of what it deals, for which char_402_tuye alone asks: here enemy_1009_lurker does. 309B668 asks
/// isDamage and a realDelta of what it takes. char_430_fartth starts off (`_isInitToggled` 0).
#[test]
fn a_compound_toggle_tells_what_its_owner_deals_or_takes_apart() {
    const CHECKER: &str = "AdvancedCompoundToggleChecker";
    let lurker = (Enemy, "enemy_1009_lurker", TOGGLE);
    let mut healer = Shipped::open();
    for (field, value) in [("_disableWhenAttack", 0), ("_disableWhenOutputHeal", 1)] {
        healer.set(lurker.0, lurker.1, (CHECKER, field), json!(value));
    }
    let fartth = (Character, "char_430_fartth", TOGGLE);
    for (shipped, from, key, starts, deals) in [
        (&healer, lurker, "talent_1", 1, true),
        (&*SHIPPED, fartth, "fartth_t_1", 0, false),
    ] {
        let (mut b, id, enemy) = both();
        let a = attach_of(shipped, &mut b, id, from, &[("delay", 0.5)]);
        assert_eq!(buffs(&b, id, key), starts, "{key}");
        pass(&mut b, &a, 16);
        assert_eq!(buffs(&b, id, key), 1, "{key}");
        let (source, stays, ends) = if deals { (id, -1, 1) } else { (enemy, 1, -1) };
        change_hp(&mut b, source, id, stays);
        assert_eq!(buffs(&b, id, key), 1, "{key}");
        change_hp(&mut b, source, id, ends);
        assert_eq!(buffs(&b, id, key), 0, "{key}");
    }
}

/// char_293_thorns gives up its recovery in the states ATTACK and COMBAT (2B5D9D8, 2B5DA64).
#[test]
fn a_compound_toggle_is_off_while_its_owner_attacks() {
    let (mut b, id, _) = both();
    let thorns = (Character, "char_293_thorns", TOGGLE);
    let a = attach(&mut b, id, thorns, &[("delay", 0.1)]);
    let mut seen = [0; 2];
    for _ in 0..600 {
        pass(&mut b, &a, 1);
        let state = b.unit(id).machine.current();
        let attacks = [Operator::ATTACK, Operator::COMBAT].contains(&state);
        if attacks {
            assert_eq!(buffs(&b, id, "thorns_t_2"), 0);
        }
        seen[usize::from(attacks)] += buffs(&b, id, "thorns_t_2");
        seen[1] += usize::from(attacks);
    }
    assert!(seen.iter().all(|&count| count > 0), "{seen:?}");
}

/// 30A0A8C and 30A0CB4: enemy_1025_reveng is strong from half its HP down. enemy_1264_durgrd starts off
/// (`_setInitialToggle`), turns on below full HP and never off again.
#[test]
fn an_hp_ratio_toggle_follows_its_bounds_or_changes_once() {
    let reveng = (Enemy, "enemy_1025_reveng", TOGGLE);
    let durgrd = (Enemy, "enemy_1264_durgrd", TOGGLE);
    for (from, key, ratios) in [
        (
            reveng,
            "reveng_t_atkup",
            [(1., 0), (0.51, 0), (0.5, 1), (0.51, 0)],
        ),
        (
            durgrd,
            "enemy_durgrd_t",
            [(1., 0), (0.99, 1), (1., 1), (0.5, 1)],
        ),
    ] {
        let (mut b, _, id) = both();
        let rage = [
            ("attack_speed", 100.),
            ("move_speed", 1.),
            ("duration", 30.),
        ];
        let a = attach(&mut b, id, from, &rage);
        for (ratio, on) in ratios {
            b.unit_mut(id).hp = b.unit(id).max_hp() * Fp::from_float(ratio);
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, key), on, "{key} {ratio}");
        }
    }
}

/// 99E977C, which 30A0A8C asks for the lower bound: a ratio of exactly 0.5 - EN5 is below it.
#[test]
fn the_lower_bound_of_an_hp_ratio_leaves_out_its_tolerance() {
    let brownb = (Module, "brownb_equip_1_1_p1", TOGGLE);
    let (mut b, id, _) = two();
    let a = attach(&mut b, id, brownb, &[("attack_speed", 10.)]);
    let max = b.unit(id).max_hp().raw_value() >> 32;
    assert_eq!(b.unit(id).max_hp(), Fp::from(max as i32));
    for (more, on) in [(0, 0), (1, 1), (0, 0), (42_950, 1)] {
        let ratio = (1 << 31) - 42_950 + more;
        b.unit_mut(id).hp = Fp::from_raw(max * ratio);
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(buffs(&b, id, "brownb_equip_002[atk_speed]"), on, "{more}");
    }
}

/// What a field cannot mean is refused where native reads it: the profession mask only with `_needProfessionMask`,
/// the buildable type only without that and with `_needBuildableType` (3099184), `_preDelay` only without an attack
/// event to wait for (306EE90). FP cannot hold the time 7f7fffff (99EDD40).
#[test]
fn only_values_that_native_reads_are_refused() {
    const NEAR: &str = "AdjacentAllyToggleChecker";
    const WRAPPER: &str = "ActiveAbilityWrapper";
    const SHOTS: &str = "BslimeTalent_1";
    let kirara = (Character, "char_478_kirara", TOGGLE);
    let alone = (DynamicAbility, "atkup[noallyinrange]", TOGGLE);
    let lurker = (Enemy, "enemy_1009_lurker", TOGGLE);
    let reveng = (Enemy, "enemy_1025_reveng", TOGGLE);
    let cast3 = (Character, "char_286_cast3", WRAPPER);
    let dyfire = (Enemy, "enemy_2131_dyfire", SHOTS);
    let long = json!("7f7fffff");
    for (from, class, field, value, switch) in [
        (
            kirara,
            NEAR,
            "_professionMask",
            json!(1024),
            ("_needProfessionMask", 1),
        ),
        (
            alone,
            NEAR,
            "_buildableType",
            json!(4),
            ("_needBuildableType", 1),
        ),
        (
            cast3,
            WRAPPER,
            "_preDelay",
            long.clone(),
            ("_waitForAttackEvent", 0),
        ),
    ] {
        for read in [true, false] {
            let mut own = Shipped::open();
            own.set(from.0, from.1, (class, field), value.clone());
            let on = if read { switch.1 } else { 1 - switch.1 };
            own.set(from.0, from.1, (class, switch.0), json!(on));
            let refused = own.ability(from.0, from.1, from.2).err();
            let refused = refused.map(|e| e.to_string());
            let names = refused.as_ref().is_some_and(|e| e.contains(field));
            assert_eq!(names, read, "{field}: {refused:?}");
            assert_eq!(refused.is_some(), read, "{field}: {refused:?}");
        }
    }
    for (from, class, field, value) in [
        (
            lurker,
            "AdvancedCompoundToggleChecker",
            "_restoreDelay",
            &long,
        ),
        (reveng, "HpRatioToggleChecker", "_restoreDelay", &long),
        (reveng, "HpRatioToggleChecker", "_minHpRatio", &long),
        (reveng, "HpRatioToggleChecker", "_maxHpRatio", &long),
        (
            (Character, "char_4019_ncdeer", "Heal"),
            "UpdateHealScaleByTraitData",
            "_defaultValue",
            &long,
        ),
        (
            (Character, "char_4019_ncdeer", "Heal"),
            "UpdateHealScaleByTraitData",
            "_defaultEPHealRatioValue",
            &long,
        ),
        (dyfire, SHOTS, "_ignoredProjectileEvents", &json!([-1])),
        (dyfire, SHOTS, "_ignoredProjectileEvents", &json!([6, 7])),
    ] {
        let mut own = Shipped::open();
        own.set(from.0, from.1, (class, field), value.clone());
        let refused = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(refused.to_string().contains(field), "{refused}");
    }
}

/// 30A58FC: enemy_1503_talula rages once below half its HP. The plain toggle would rage again.
#[test]
fn a_toggle_that_turns_only_once_gives_its_buffs_no_second_time() {
    let (mut b, _, id) = both();
    let talula = (
        Enemy,
        "enemy_1503_talula",
        "ToggleableOnlyOncePassiveBuffAbility",
    );
    let a = attach(&mut b, id, talula, &[]);
    for (ratio, on) in [(1., 0), (0.5, 1), (1., 0), (0.5, 0)] {
        b.unit_mut(id).hp = b.unit(id).max_hp() * Fp::from_float(ratio);
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(buffs(&b, id, "ftrtal_t[rage]"), on, "{ratio}");
    }
    // Its next life is a new one (30A5784).
    b.detach_ability(&a);
    b.give_ability(&a, id, &data(&[]));
    b.attach_ability(&a, id, false);
    assert_eq!(buffs(&b, id, "ftrtal_t[rage]"), 1);
}

/// 3098CAC, on an operator with one next to it who then leaves: 3098FF8 answers in the same frame.
#[test]
fn a_neighbour_toggle_changes_as_one_leaves() {
    let kirara = (Character, "char_478_kirara", TOGGLE);
    let crosly = (Module, "crosly_equip_2_1_p1", TOGGLE);
    let alone = (DynamicAbility, "atkup[noallyinrange]", TOGGLE);
    let mut grounded = Shipped::open();
    for field in ["_needBuildableType", "_buildableType"] {
        let field = ("AdjacentAllyToggleChecker", field);
        grounded.set(alone.0, alone.1, field, json!(1));
    }
    for (shipped, from, key, second, beside, after) in [
        // All others are two or more away, along the longer axis.
        (&*SHIPPED, kirara, "kirara_t_2", false, 0, 1),
        // None is within one step (`_reverseToggle`).
        (&*SHIPPED, crosly, "crosly_e_003_tr", false, 0, 1),
        // None is on the tiles of x-5.
        (&*SHIPPED, alone, "[g]attack_speed_up", false, 0, 1),
        // None of them can stand on the ground, as swire_equip_1_2_p1 asks: the first one can, but not the second.
        (&grounded, alone, "[g]attack_speed_up", true, 0, 1),
        (&grounded, alone, "[g]attack_speed_up", false, 1, 1),
    ] {
        let (mut b, first, other) = two();
        let (id, leaves) = if second {
            (other, first)
        } else {
            (first, other)
        };
        attach_of(shipped, &mut b, id, from, &[]);
        assert_eq!(buffs(&b, id, key), beside, "{key} {second}");
        b.finish_me(leaves, Reason::Withdraw);
        assert_eq!(buffs(&b, id, key), after, "{key} {second}");
    }
}

/// 306D6E4, 306D884 and 306CF58: the global aura of char_286_cast3 is there for the `duration` of a cast, or until
/// it is cut. With `_isInfinity` (306D4CC) only the latter ends it.
#[test]
fn a_wrapped_ability_is_attached_while_the_cast_lasts() {
    const WRAPPER: &str = "ActiveAbilityWrapper";
    let cast3 = (Character, "char_286_cast3", WRAPPER);
    let mut endless = Shipped::open();
    endless.set(cast3.0, cast3.1, (WRAPPER, "_isInfinity"), json!(1));
    for (shipped, stays) in [(&*SHIPPED, 0), (&endless, 1)] {
        let (mut b, id, _) = both();
        let on = |b: &BattleController| buffs(b, id, "guard1_t_1");
        let a = attach_of(shipped, &mut b, id, cast3, &[("duration", 1.)]);
        pass(&mut b, &a, 5);
        assert_eq!(on(&b), 0);
        assert!(b.cast_at(&a, (0., 0.), None, false));
        pass(&mut b, &a, 28);
        assert_eq!(on(&b), 1);
        pass(&mut b, &a, 4);
        assert_eq!(on(&b), stays);
        b.interrupt_ability(&a);
        assert!(b.cast_at(&a, (0., 0.), None, false));
        pass(&mut b, &a, 2);
        assert_eq!(on(&b), 1);
        b.interrupt_ability(&a);
        assert_eq!(on(&b), 0);
    }
}

/// The aura of char_103_angel on one of four enemies: `_maxNum` 1 beside the owner, which it includes.
const ANGEL: (AssetKind, &str, &str) = (Character, "char_103_angel", "RandomAuraAbility");
fn crowd() -> (BattleController, AbilityRef, [InstanceId; 4]) {
    crowd_of(&SHIPPED)
}
fn crowd_of(shipped: &Shipped) -> (BattleController, AbilityRef, [InstanceId; 4]) {
    let (mut b, ..) = both();
    let alive = |b: &BattleController| -> Vec<_> {
        let all = b.enemies().map(|(id, _)| id);
        all.filter(|&id| b.alive(id)).collect()
    };
    for _ in 0..3000 {
        if alive(&b).len() >= 4 {
            break;
        }
        frames(&mut b, 1);
    }
    let all: [_; 4] = alive(&b)[..4].try_into().unwrap();
    let board = [("atk", 0.08), ("max_hp", 0.13)];
    let a = attach_of(shipped, &mut b, all[0], ANGEL, &board);
    // The test alone says who enters.
    b.unwatch_range(&a);
    (b, a, all)
}

/// 30834D8 and 3083094: the owner has it at once. Those of the first frame wait for the next one, whichever way they
/// come in, and the draw of randomImp among them takes one. Whoever comes after it finds no room, and nor does it
/// make any that the chosen one leaves.
#[test]
fn a_random_aura_draws_among_those_that_entered_first() {
    let has = |b: &BattleController, id| buffs(b, id, "angel_t_2");
    let mut drawn = Vec::new();
    for draws in 0..6 {
        let (mut b, a, [own, mut rest @ ..]) = crowd();
        assert_eq!(has(&b, own), 1);
        for _ in 0..draws {
            b.random_imp().next();
        }
        rest.sort_by_key(|&id| b.instance_uid(id));
        let mut order = rest;
        b.clone().random_imp().shuffle(&mut order, 3);
        for turned in [false, true] {
            let mut b = b.clone();
            if turned {
                rest.reverse();
            }
            rest.iter().for_each(|&id| b.contact(&a, id, true));
            assert_eq!(rest.map(|id| has(&b, id)), [0; 3]);
            frames(&mut b, 1);
            assert_eq!(
                rest.map(|id| has(&b, id)),
                rest.map(|id| usize::from(id == order[0]))
            );
            b.contact(&a, order[0], false);
            for id in order {
                b.contact(&a, id, true);
                assert_eq!(has(&b, id), 0);
            }
            assert_eq!(has(&b, own), 1);
        }
        drawn.push(rest.iter().position(|&id| id == order[0]));
    }
    drawn.dedup();
    assert!(drawn.len() > 1, "{drawn:?}");
}

/// 3083A10: the sort takes the UID that each had as it came in. One that has left since keeps its place in it, and its
/// draw.
#[test]
fn a_random_aura_also_draws_for_those_that_have_left() {
    let (start, a, [_, mut rest @ ..]) = crowd();
    rest.sort_by_key(|&id| start.instance_uid(id));
    let gone = rest[1];
    for draws in 0..12 {
        let mut b = start.clone();
        for _ in 0..draws {
            b.random_imp().next();
        }
        rest.iter().for_each(|&id| b.contact(&a, id, true));
        b.finish_me(gone, Reason::Withdraw);
        let mut order = rest;
        b.clone().random_imp().shuffle(&mut order, 3);
        let first = order.into_iter().find(|&id| id != gone).unwrap();
        frames(&mut b, 1);
        for id in [rest[0], rest[2]] {
            let has = usize::from(id == first);
            assert_eq!(buffs(&b, id, "angel_t_2"), has, "{draws}");
        }
    }
}

/// How many buffs with this key have stayed on their unit since the row `from`.
fn given(b: &BattleController, from: usize, key: &str) -> usize {
    let rows = b.trace().unwrap();
    let keyed = |uid| {
        rows.iter().any(|r| matches!(&r.event, Event::BuffNew { buff, key: own, .. } if *buff == uid && own == key))
    };
    let stayed = rows[from..].iter();
    let stayed = stayed.filter(|r| matches!(r.event, Event::BuffOn { buff, .. } if keyed(buff)));
    stayed.count()
}

/// 30836E4 notes everyone that comes in, 30833F0 gives to each note and 3083400 counts it: with room for two, one that
/// leaves and comes back before the draw takes both. The second note replaces the first in the map (3083458), and
/// leaving takes back only what the map has (3071488, 307107C). The first buff stays, as `disableOverride` lets both act.
#[test]
fn a_random_aura_counts_whoever_came_in_twice_as_two() {
    let mut own = Shipped::open();
    own.set(ANGEL.0, ANGEL.1, (ANGEL.2, "_maxNum"), json!(2));
    for (twice, room) in [(false, 1), (true, 0)] {
        let (mut b, a, [_, back, last, _]) = crowd_of(&own);
        let from = b.trace().unwrap().len();
        b.contact(&a, back, true);
        if twice {
            b.contact(&a, back, false);
            b.contact(&a, back, true);
        }
        frames(&mut b, 1);
        assert_eq!(given(&b, from, "angel_t_2"), 1 + usize::from(twice));
        b.contact(&a, last, true);
        assert_eq!(buffs(&b, last, "angel_t_2"), room);
        assert_eq!(buffs(&b, back, "angel_t_2"), 1 + usize::from(twice));
        b.contact(&a, back, false);
        assert_eq!(buffs(&b, back, "angel_t_2"), usize::from(twice));
    }
}

/// The first batch is over even if nobody of it is left: the next one has the room at once. A detach settles a batch
/// that still waits (3082F84) and then takes all back.
#[test]
fn a_random_aura_settles_its_first_batch_once() {
    let has = |b: &BattleController, id| buffs(b, id, "angel_t_2");
    let (mut b, a, [own, gone, next, last]) = crowd();
    let mut early = b.clone();
    b.contact(&a, gone, true);
    b.finish_me(gone, Reason::Withdraw);
    frames(&mut b, 1);
    b.contact(&a, next, true);
    b.contact(&a, last, true);
    assert_eq!([next, last].map(|id| has(&b, id)), [1, 0]);
    b.detach_ability(&a);
    assert_eq!([own, next].map(|id| has(&b, id)), [0; 2]);

    early.contact(&a, next, true);
    let from = early.trace().unwrap().len();
    early.detach_ability(&a);
    assert_eq!(given(&early, from, "angel_t_2"), 1);
    assert_eq!([own, next].map(|id| has(&early, id)), [0; 2]);
    frames(&mut early, 2);
    assert_eq!(has(&early, next), 0);
}

#[test]
fn only_the_fp_overrides_that_an_ability_reads_must_fit() {
    let mut own = Shipped::open();
    for (kind, key, class, field) in [
        (Enemy, "enemy_1009_lurker", TOGGLE, "delay"),
        (Enemy, "enemy_1025_reveng", TOGGLE, "delay"),
        (Enemy, "enemy_1025_reveng", TOGGLE, "hp_ratio"),
        (Character, "char_4019_ncdeer", "Heal", "ep_heal_ratio"),
    ] {
        let mut board = Blackboard::default();
        board.put(field, BlackboardValue::Number(f32::MAX));
        if class == "Heal" {
            own.ability_on(kind, key, class, &board).unwrap();
            own.set(kind, key, (class, "_applyEPHeal"), json!(1));
        }
        let why = own.ability_on(kind, key, class, &board).err().unwrap();
        assert!(why.to_string().contains(field), "{why}");
        board.put(field, BlackboardValue::Number(0.5));
        own.ability_on(kind, key, class, &board).unwrap();
    }
}

#[test]
fn hp_scaling_requires_a_heal_node() {
    for (key, class, field) in [
        ("char_4019_ncdeer", "Heal", "_hasNoActionNode"),
        ("char_1031_slent2", "RangedHeal", "_useCachedAtkOnly"),
    ] {
        SHIPPED.ability(Character, key, class).unwrap();
        let mut own = Shipped::open();
        own.set(Character, key, (class, field), json!(1));
        let error = own.ability(Character, key, class).err().unwrap();
        assert!(error.to_string().contains(field), "{error}");
    }
}

/// 3150A78 and 3150C50: char_4019_ncdeer heals 0.75 of its ATK without a value in the trait. A scale counts from the
/// board of the heal (303DD74, 303DED4), so a second cast changes nothing more. The heal of char_1016_agoat2 is for
/// the elements and takes 0.5. With `_applyEPScaleForEPHealNode`, as char_4041_chnut has it, a cast counts from what
/// the last one has left (303E854), until the data come again. An `ep_heal_ratio` on the board that runs the heal
/// takes the place of all that (32616FC).
#[test]
fn a_heal_takes_its_scale_from_the_trait() {
    const SCALE: &str = "UpdateHealScaleByTraitData";
    let ncdeer = (Character, "char_4019_ncdeer", "Heal");
    let elements = |node: i32| {
        let mut own = Shipped::open();
        for (class, field, value) in [
            ("Heal", "_applyEPHeal", json!(1)),
            ("Heal", "_applyHealScaleToEPHealScale", json!(1)),
            (SCALE, "_usedToEPHeal", json!(1)),
            (SCALE, "_defaultEPHealRatioValue", json!("3f000000")),
            (SCALE, "_applyEPScaleForEPHealNode", json!(node)),
        ] {
            own.set(ncdeer.0, ncdeer.1, (class, field), value);
        }
        own
    };
    let (element, node) = (elements(0), elements(1));
    let quarter = Some(("ep_heal_ratio", 0.25));
    for (shipped, own_trait, ratio, gains) in [
        (&*SHIPPED, None, None, [(0.75, 0.); 2]),
        (&*SHIPPED, Some(("heal_scale", 0.5)), None, [(0.5, 0.); 2]),
        (&element, quarter, None, [(1., 0.25); 2]),
        (&element, quarter, Some(0.5), [(1., 0.5); 2]),
        (&element, Some(("other", 1.)), None, [(1., 0.5); 2]),
        // 3150C34 takes both defaults.
        (&element, None, None, [(1., 0.5); 2]),
        (&node, None, None, [(1., 0.5), (1., 0.25)]),
        (&node, None, Some(0.5), [(1., 0.5); 2]),
    ] {
        let (mut b, id, target) = two();
        b.unit_mut(id).trait_board = own_trait.map(|(key, value)| {
            let mut board = Blackboard::default();
            board.put(key, BlackboardValue::Number(value));
            Arc::new(board)
        });
        let mut board = vec![("heal_scale", 1.), ("duration", 1.)];
        board.extend(ratio.map(|ratio| ("ep_heal_ratio", ratio)));
        let a = attach_of(shipped, &mut b, id, ncdeer, &board);
        for (cast_of, (hp, element)) in gains.into_iter().chain([gains[0]]).enumerate() {
            if cast_of == 2 {
                b.give_ability(&a, id, &data(&board));
            }
            let one = Fp::from(1);
            b.unit_mut(target).hp = one;
            b.unit_mut(target).ep.set(Element::Fire, one);
            cast(&mut b, &a, target);
            b.emit(UnitEvent::Attack, id, Arg::Nothing);
            frames(&mut b, 1);
            let (atk, unit) = (b.unit(id).atk(), b.unit(target));
            let gained = (unit.hp - one, unit.ep.left(Element::Fire) - one);
            let expected = (atk * Fp::from_float(hp), atk * Fp::from_float(element));
            assert_eq!(gained, expected, "{own_trait:?} {ratio:?} {cast_of}");
            b.interrupt_ability(&a);
        }
    }
}

#[test]
fn creep_skill_cast_triggers_only_a_triggerable_tile() {
    use crate::stage::GridPosition;
    #[derive(Debug)]
    struct Cell(bool);
    impl crate::parts::tile::TileClass for Cell {
        fn triggerable(&self, _: &BattleController, _: GridPosition, _: i32) -> bool {
            self.0
        }
        fn trigger(&self, b: &mut BattleController, g: GridPosition, _: i32) {
            b.tile_mut(g).blockable = Some(true);
        }
    }
    let (mut b, id, _) = edited_neighbours(|_| {});
    let a = attach(
        &mut b,
        id,
        (Skill, "sktok_creep", "TriggerTileAbility"),
        &[],
    );
    let at = b.grid(id);
    for enabled in [false, true] {
        b.tile_mut(at).class = Arc::new(Cell(enabled));
        b.tile_mut(at).blockable = Some(false);
        b.cast_on_tile(&a, at, &b.ability_effects(&a));
        assert_eq!(b.tile(at).blockable, Some(enabled));
    }
}

#[test]
fn ice_shield_replaces_an_occupant_and_seals_empty_ground_without_a_card() {
    use crate::engine::{Direct, GameMode, PlayerSide, scheduler::MAIN};
    use crate::stage::GridPosition;
    use std::sync::atomic::{AtomicUsize, Ordering};
    #[derive(Default)]
    struct Probes(AtomicUsize);
    impl GameMode for Probes {
        fn need_preprocess_predefined(&self) -> bool {
            true
        }
        fn preprocess_character_card(&self, b: &mut BattleController, id: InstanceId) {
            if b.character_data(id).is_token() {
                self.0.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_123_fang".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: -1,
            skill_level: 0,
            skin: None,
            module: None,
        }],
        ..Default::default()
    };
    let tables = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let run = Run::load(&tables, "main_04-10", &prefabs, &input).unwrap();
    let probes = Arc::new(Probes::default());
    let mut b = BattleController::with_game_mode(probes.clone(), 0, 0);
    b.start_game(run.into());
    let route = b.stage().routes.level[1].clone().unwrap();
    let boss = b
        .spawn_with_route(MAIN, "enemy_1505_frstar", route, &Default::default())
        .unwrap();
    frames(&mut b, 2);
    let a = b.named_ability(boss, "IceShield").unwrap();
    let at = GridPosition { row: 3, col: 4 };
    for occupied in [false, true] {
        let mut b = b.clone();
        let old = occupied.then(|| {
            b.create_runtime_instance(0, at, 1, PlayerSide::Default, Direct::default())
                .unwrap()
        });
        b.cast_on_tile(&a, at, &b.ability_effects(&a));
        if let Some(old) = old {
            assert!(!b.alive(old));
        }
        let id = b.bottom(at).unwrap();
        let m = &b.character_data(id).member;
        assert_eq!(m.character, "trap_004_iceblock");
        assert_eq!((m.level, m.card, b.unit(id).direction), (0, 0, 3));
        assert_eq!(b.unit(id).side, b.unit(boss).side);
        assert_eq!(b.unit(id).hp, Fp::from(100));
        let next = GridPosition { col: 5, ..at };
        b.cast_on_tile(&a, next, &b.ability_effects(&a));
        assert_ne!(b.bottom(next).unwrap(), id);
        assert_eq!(b.bottom(at), Some(id));
    }
    assert_eq!(probes.0.load(Ordering::Relaxed), 0);
    let from = (Enemy, "enemy_1505_frstar", "SpawnTokenOnTileAbility");
    let mut changed = checks::changed(from, from.2, &[("_spawnLikePredefine", json!(1))]);
    let a = attach_of(&changed, &mut b, boss, from, &[]);
    for i in 1..=2 {
        let mut copy = b.clone();
        for col in [4, 5] {
            copy.cast_on_tile(&a, GridPosition { col, ..at }, &copy.ability_effects(&a));
            assert_eq!(probes.0.load(Ordering::Relaxed), i);
        }
    }
    changed.set(Enemy, from.1, (from.2, "_spawnSelf"), json!(1));
    let a = attach_of(&changed, &mut b, boss, from, &[]);
    b.cast_on_tile(&a, at, &b.ability_effects(&a));
    assert!(b.bottom(at).is_none()); // 3054BE8: an enemy is not a Trap.
}

#[test]
fn b6_tree_spawns_a_fresh_non_card_with_the_live_direction() {
    let tables = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let run = Run::load(&tables, "act41side_02", &prefabs, &Input::default()).unwrap();
    let tree = "trap_218_fttree";
    let mut copies = run
        .squad
        .iter()
        .filter(|d| d.member.character == tree && !d.preset && d.placed.is_none());
    let member = copies.next().unwrap().member.clone();
    assert!(copies.next().is_none());
    assert_eq!(
        (member.card, member.level, member.skill, member.skill_level),
        (0, 1, 0, 1)
    );
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 2);
    let owner = b
        .all_tiles()
        .filter_map(|at| b.bottom(at))
        .find(|&id| b.unit_key(id) == tree)
        .unwrap();
    let a = b.main_skill(owner);
    let at = b
        .all_tiles()
        .find(|&at| b.bottom(at).is_none() && &*b.tile(at).key == "tile_road")
        .unwrap();
    for direction in [1, 2] {
        let mut copy = b.clone();
        copy.unit_mut(owner).direction = direction;
        copy.cast_on_tile(&a, at, &copy.ability_effects(&a));
        let spawned = copy.bottom(at).unwrap();
        assert_eq!(copy.character_data(spawned).member, member);
        assert_eq!(copy.unit(spawned).direction, direction);
        assert_eq!(copy.unit(spawned).side, copy.unit(owner).side);
    }
}

#[test]
fn bell_aura_switches_only_the_marked_recipient_and_restores_it_on_leave() {
    use crate::engine::scheduler::MAIN;
    use crate::stage::GridPosition;
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let run = Run::load(&data, "act18d3_ex01", &prefabs, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    // Spawn outside both auras, then deliver contacts with and without the mark.
    let route = b.stage().routes.level[2].clone().unwrap();
    let robot = b
        .spawn_with_route(MAIN, "enemy_1155_dsrobt", route, &Default::default())
        .unwrap();
    frames(&mut b, 2);
    let bell = b.bottom(GridPosition { row: 4, col: 4 }).unwrap();
    let aura = b.named_ability(bell, "ActiveUpAura").unwrap();
    // 7DB50A0/7DB525C: each collider reports a pair, but only the first enter and last exit reach contact.
    let range = b.ability(&aura).collider.clone().unwrap();
    let owner = crate::entity::Toucher::Aura(aura.clone(), range);
    let touch = |b: &mut BattleController, entered| {
        b.handle_contact(&owner, robot, entered, |b, id| {
            b.contact(&aura, id, entered)
        });
    };
    let key = "bell_t_2[active]";
    assert_eq!(b.unit(robot).mode, 0);
    let mut unmarked = b.clone();
    assert!(unmarked.remove_buff_by_key(robot, "bell_active[mark]"));
    touch(&mut unmarked, true);
    assert_eq!(unmarked.unit(robot).mode, 0);
    assert_eq!(buffs(&unmarked, bell, key), 0);
    touch(&mut b, true);
    let mut two = b.clone();
    touch(&mut two, true);
    touch(&mut two, false);
    two.finish_buffs(robot);
    for mut b in [b, two] {
        assert_eq!(b.unit(robot).mode, 1);
        assert_eq!(b.unit(bell).mode, 0);
        assert_eq!(buffs(&b, bell, key), 1);
        touch(&mut b, false);
        // 274199C only marks the aura. Its ON_BUFF_FINISH runs at 2744500.
        assert_eq!(b.unit(robot).mode, 1);
        b.finish_buffs(robot);
        assert_eq!(b.unit(robot).mode, 0);
        assert_eq!(buffs(&b, bell, key), 0);
    }
}

/// 2BCAE60: a pooled component keeps its path, but takes the new assignment's actions.
#[test]
fn bslime_reuse_does_not_hand_out_the_previous_action_list() {
    let (mut b, _, id) = both();
    let from = (Enemy, "enemy_1021_bslime", "BslimeTalent_1");
    let a = attach(&mut b, id, from, &[]);
    let first = b.shot_actions(&a, 0).unwrap();
    b.detach_ability(&a);
    let empty = checks::changed(from, from.2, &[("_projectileActions", json!(["[]", []]))]);
    let specs = empty.ability(from.0, from.1, from.2).unwrap().specs;
    let reused = b.take_abilities(id, &specs, &mut vec![a.clone()]);
    assert_eq!(reused.last(), Some(&a));
    b.give_ability(&a, id, &data(&[]));
    assert_eq!(b.shot_actions(&a, 0).unwrap().len(), 0);
    assert_eq!(first.len(), 1);
}

#[test]
fn b3_ltlntc_uses_handout_attack_even_while_alive() {
    use crate::engine::{action::FROM_PROJECTILE, context::AttackInfo};
    let (mut b, target, id) = both();
    let specs = SHIPPED
        .ability(Enemy, "enemy_1089_ltlntc", "BslimeTalent_1")
        .unwrap()
        .specs;
    let a = b.make_abilities(id, &specs).pop().unwrap();
    b.give_ability(&a, id, &data(&[]));
    let board = b.ability(&a).board.clone();
    let first = b.shot_actions(&a, 0).unwrap();
    let before = b.unit(id).atk();
    b.overwrite_raw(id, Attribute::Atk, before + Fp::from(100), true);
    for refresh in [false, true] {
        let mut b = b.clone();
        if refresh {
            b.shot_actions(&a, 0).unwrap();
        }
        let atk = if refresh { b.unit(id).atk() } else { before };
        let info = AttackInfo::new(atk, DamageType::Arts, Fp::from(1));
        let expected = b.unit(target).calculate(&info, None);
        let hp = b.unit(target).hp;
        let mut s = b.snapshot();
        s.source = Some(id);
        s.target = Some(target);
        assert!(b.run_actions(&first, Some(&board), FROM_PROJECTILE, &mut s));
        assert_eq!(hp - b.unit(target).hp, expected);
    }
}

#[test]
fn bslime_hit_uses_the_last_handout_only_when_the_source_is_gone() {
    use crate::engine::action::FROM_PROJECTILE;
    use crate::engine::context::AttackInfo;
    let (mut b, target, id) = both();
    let specs = SHIPPED
        .ability(Enemy, "enemy_1021_bslime", "BslimeTalent_1")
        .unwrap()
        .specs;
    let make = |b: &mut BattleController| {
        let a = b.make_abilities(id, &specs).pop().unwrap();
        b.give_ability(&a, id, &data(&[]));
        a
    };
    let a = make(&mut b);
    let other = make(&mut b);
    let board = b.ability(&a).board.clone();
    let first = b.shot_actions(&a, 0).unwrap();
    let before = b.unit(id).atk();
    b.overwrite_raw(id, Attribute::Atk, before + Fp::from(100), true);
    let after = b.unit(id).atk();
    assert_ne!(before, after);
    b.shot_actions(&other, 0).unwrap();
    let hit = |mut b: BattleController, live: bool, atk| {
        let mut s = b.snapshot();
        s.source = live.then_some(id);
        s.target = Some(target);
        let info = AttackInfo::new(atk, DamageType::Physical, Fp::from(1));
        let expected = b.unit(target).calculate(&info, live.then(|| b.unit(id)));
        let hp = b.unit(target).hp;
        assert!(b.run_actions(&first, Some(&board), FROM_PROJECTILE, &mut s));
        assert_eq!(hp - b.unit(target).hp, expected);
    };
    hit(b.clone(), true, after);
    let fork = b.clone();
    let reused = b.take_abilities(id, &specs, &mut vec![a.clone()]);
    assert_eq!(reused.last(), Some(&a));
    b.give_ability(&a, id, &data(&[]));
    hit(b.clone(), false, before);
    b.shot_actions(&a, 1).unwrap();
    hit(b, false, after);
    hit(fork, false, before);
}

/// 30BF6B0: enemy_2131_dyfire has its buff as long as the ability is attached.
/// 30BF578: enemy_1105_tyokai gains a token as its projectile hits, reaches its target or hits a tile (0 to 2), but
/// not at any other event nor at those of `_ignoredProjectileEvents`. The test launches the projectile, not its buff.
#[test]
fn the_projectiles_of_a_passive_carry_its_actions() {
    const CLASS: &str = "BslimeTalent_1";
    let (mut b, _, id) = both();
    let dyfire = attach(&mut b, id, (Enemy, "enemy_2131_dyfire", CLASS), &[]);
    assert_eq!(buffs(&b, id, "enemy_dyfire_t_boom"), 1);
    b.detach_ability(&dyfire);
    assert_eq!(buffs(&b, id, "enemy_dyfire_t_boom"), 0);

    let tyokai = (Enemy, "enemy_1105_tyokai", CLASS);
    let shot = SHIPPED.projectile("projectile_enemy_tyokai").unwrap();
    for (ignored, gains) in [(json!([]), [1, 1, 1]), (json!([0, 1]), [0, 0, 1])] {
        let mut own = Shipped::open();
        let field = (CLASS, "_ignoredProjectileEvents");
        own.set(tyokai.0, tyokai.1, field, ignored);
        let (mut b, target, id) = both();
        let a = attach_of(&own, &mut b, id, tyokai, &[]);
        assert_eq!(buffs(&b, id, "tyokai_t[loot]"), 1);
        let board = b.ability(&a).board.clone();
        let key = BlackboardValue::String("token".into());
        b.boards.get_mut(&board).put("token_key", key);
        let seen = Arc::new(Mutex::new(0));
        let count = seen.clone();
        let hears: Listener = Arc::new(move |_, _| *count.lock().unwrap() += 1);
        b.events
            .listen(BattleEvent::PredefinedLocation, false, &hears);
        let me = b
            .launch(Launch {
                data: &shot,
                from: Origin::Ability(a),
                start: b.aim_at(id, MountKind::HIT),
                target: b.aim_at(target, MountKind::HIT),
            })
            .unwrap();
        let gained = ProjectileEvent::ALL.map(|event| {
            b.run_shot_actions(me, event, Some(target));
            std::mem::take(&mut *seen.lock().unwrap())
        });
        assert_eq!(gained[..3], gains);
        assert_eq!(gained[3..], [0; 4]);
    }
}

/// 2B5CE00: char_4172_xingzh has no `_traitAbility`, so its heal takes 0.75 from the trait in its row. `_defaultValue`
/// alone would leave nothing of it.
#[test]
fn a_trait_without_an_ability_scales_a_heal() {
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_4172_xingzh".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        ..Default::default()
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data = GameData::open(&root.join("data")).unwrap();
    let prefabs = PrefabData::open(&root.join("prefab_data")).unwrap();
    let run = Run::load(&data, "main_01-01", &prefabs, &input).unwrap();
    let own = run.squad[0].combat.trait_board.clone();
    let heal = (Character, "char_4172_xingzh", "RangedHeal");
    for (own, scale) in [(None, 0.), (own, 1.5)] {
        let (mut b, id, target) = two();
        b.unit_mut(id).trait_board = own;
        let a = attach(&mut b, id, heal, &[("heal_scale", 2.), ("duration", 1.)]);
        let one = Fp::from(1);
        b.unit_mut(target).hp = one;
        cast(&mut b, &a, target);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        for _ in 0..30 {
            if b.unit(target).hp != one {
                break;
            }
            frames(&mut b, 1);
        }
        let expected = one + b.unit(id).atk() * Fp::from_float(scale);
        assert_eq!(b.unit(target).hp, expected);
    }
}

#[test]
fn bouncy_solid_contact_reattaches_the_referenced_aura_without_reassigning_it() {
    let (mut b, _, id) = both();
    let key = "enemy_1236_bouncy_3";
    let class = "ColliderControllerAbility";
    let controller = attach(&mut b, id, (Enemy, key, class), &[]);
    let aura = b.ability(&controller).children[0].0.clone();
    assert_eq!(b.ability(&aura).path, 550714633275720596);
    b.give_ability(&aura, id, &data(&[]));
    b.attach_ability(&aura, id, false);
    let serial = b.ability(&aura).serial;
    let mut other = Shipped::open();
    other.set(Enemy, key, (class, "_abilitiesToRefresh"), json!([[0, 0]]));
    let empty = attach_of(&other, &mut b, id, (Enemy, key, class), &[]);
    b.solid_contact(&empty);
    assert_eq!(b.unit(id).attached.last(), Some(&empty));
    b.solid_contact(&controller);
    assert_eq!(b.unit(id).attached.last(), Some(&aura));
    assert_eq!(b.ability(&aura).serial, serial);
    assert_eq!(
        b.unit(id).attached.iter().filter(|a| **a == aura).count(),
        1
    );
}

/// 2687394: the EmptyActiveAbility of char_4130_luton can be cast, and does nothing but last. An EmptyAbility never is
/// ready (2688E94).
#[test]
fn only_an_active_empty_ability_is_ever_ready() {
    let luton = (Character, "char_4130_luton", "EmptyActiveAbility");
    let siege = (Module, "siege_equip_2_3_p2", "EmptyAbility");
    let creep = (AssetKind::Token, "trap_061_creep", "CreepTileLogAbility");
    for (from, active) in [(luton, true), (siege, false), (creep, false)] {
        let (mut b, target, id) = both();
        let a = attach(&mut b, id, from, &[]);
        assert_eq!(b.ready(&a), active, "{}", from.1);
        if from == creep {
            assert_eq!(b.cooldown(&a), Fp::from(0));
            assert!(!b.active_category(&a));
        }
        if !active {
            continue;
        }
        let start = b.trace().unwrap().len();
        assert!(b.cast_on(&a, Some(target), None, false));
        assert!(!b.ready(&a));
        frames(&mut b, 5);
        assert!(b.ready(&a));
        let uid = b.instance_uid(id);
        let mut rows = b.trace().unwrap()[start..].iter();
        assert!(!rows.any(
            |r| matches!(r.event, Event::Modify { source, target_type: 0, .. } if source == uid)
        ));
    }
}

/// 268746C: DummyRangeAbility resets its selector during DoSetData, before any Attach.
#[test]
fn dummy_range_resets_its_selector_on_set_data() {
    let (mut b, _, id) = both();
    let found = SHIPPED
        .ability(Character, "char_4240_roland", "DummyRangeAbility")
        .unwrap();
    b.unit_mut(id).searches = Arc::new(found.searches);
    b.set_up_searches(id);
    let mut specs = found.specs;
    specs.iter_mut().for_each(|spec| spec.active = true);
    let a = b.make_abilities(id, &specs).pop().unwrap();
    let s = b.ability_selector(&a).unwrap();
    assert!(b.selector(&s).ability.is_none());
    b.give_ability(&a, id, &data(&[]));
    assert_eq!(b.selector(&s).ability, Some(a.clone()));
    assert!(!b.active_category(&a));
    assert!(!b.ready(&a));
}
