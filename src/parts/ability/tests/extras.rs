//! Abilities that keep looking for a target, bring others or add actions to their projectile, and checkers that listen
//! or search.
use super::casts::{farthest, strike};
use super::checks::changed;
use super::*;
use crate::engine::ability::Channel;
use crate::engine::{Buff, Flag};
use crate::read::Log;
use crate::stage::AssetKind::Token;
use crate::stage::GridPosition;
use crate::stage::effects::Terrain;
use crate::stage::prefab::shipped::LEVEL_INPUTS;
use serde_json::Value;

/// Gives the unit a buff with this flag until it is removed.
fn flag(b: &mut BattleController, id: InstanceId, flag: Flag) -> crate::engine::BuffId {
    let own = Buff {
        key: format!("test_{flag:?}"),
        lifetime: None,
        modifiers: Vec::new(),
        flags: vec![flag],
    };
    b.add_buff(id, None, own).unwrap().unwrap()
}
/// Waits for the end of the deployment, before which nobody can target the unit (27B5118).
fn deployed(b: &mut BattleController, id: InstanceId) {
    for _ in 0..60 {
        if b.unit(id).located {
            return;
        }
        frames(b, 1);
    }
    panic!("it is still being deployed");
}
/// The two operators, the one nearer to `id` first.
fn by_distance(b: &BattleController, id: InstanceId, mut two: [InstanceId; 2]) -> [InstanceId; 2] {
    if farthest(b, id, two) == two[0] {
        two.reverse();
    }
    two
}
/// BuffData as the prefabs have them, without attributes, flags or nodes.
pub(super) fn plain(key: &str) -> Value {
    let row = concat!(
        r#"[[[],[],[],[],[],[]],"KEY",0,0,0,0,0,0,0,0,2,"empty",0,"",0,1,0,0,-1,0,"",0,0,"","#,
        r#"2,0,"","","00000000",0,0,"bf800000",1,"bf800000",-1,[],0,[],0]"#
    );
    serde_json::from_str(&row.replace("KEY", key)).unwrap()
}

#[test]
fn bryota_marks_until_cast_end_only_when_configured() {
    let source = (
        Skill,
        "skchr_bryota_2",
        "GlobalUniqueBuffToTargetsBySelectorAbility",
    );
    let keep = changed(source, source.2, &[("_removeBuffWhenCastEnd", json!(0))]);
    for (shipped, stays) in [(&*SHIPPED, 0), (&keep, 1)] {
        let (mut b, one, other) = two();
        deployed(&mut b, other);
        let a = attach_of(shipped, &mut b, one, source, &[("duration", 10.)]);
        let marks = |b: &BattleController| buffs(b, other, "bryota_s_2_ally");
        assert_eq!(marks(&b), 0);
        cast(&mut b, &a, other);
        pass(&mut b, &a, 1);
        assert_eq!(marks(&b), 0);
        let marker = Buff {
            key: "bryota_mark".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        };
        b.add_buff(other, None, marker).unwrap().unwrap();
        pass(&mut b, &a, 2);
        assert_eq!(marks(&b), 1);
        b.finish_cast(&a, crate::entity::FinishReason::Normal, true);
        pass(&mut b, &a, 1);
        assert_eq!(marks(&b), stays);
        b.detach_ability(&a);
        assert_eq!(marks(&b), 0);
    }
}

const UNIQUE: &str = "GloballUniqueBuffAbility";
/// 3091184: from its cast on enemy_5054_dqxi marks the nearest operator that it can target, and takes the mark from the
/// last one. Without any, the last one keeps it, unless `_removeBuffsIfNoValidTarget` is set.
#[test]
fn a_unique_buff_follows_the_first_target() {
    let dqxi = (Enemy, "enemy_5054_dqxi", UNIQUE);
    let clears = changed(dqxi, UNIQUE, &[("_removeBuffsIfNoValidTarget", json!(1))]);
    for (shipped, stays) in [(&*SHIPPED, 1), (&clears, 0)] {
        let (mut b, one, other) = two();
        let id = b.enemies().next().unwrap().0;
        deployed(&mut b, other);
        let [near, far] = by_distance(&b, id, [one, other]);
        let a = attach_of(shipped, &mut b, id, dqxi, &[]);
        let marks = |b: &BattleController| [near, far].map(|id| buffs(b, id, "enemy_xi_mark[a]"));
        pass(&mut b, &a, 2);
        assert_eq!(marks(&b), [0, 0], "it has not been cast");
        cast(&mut b, &a, near);
        pass(&mut b, &a, 2);
        assert_eq!(marks(&b), [1, 0]);
        flag(&mut b, near, Flag::TargetFree);
        pass(&mut b, &a, 1);
        assert_eq!(marks(&b), [0, 1]);
        flag(&mut b, far, Flag::TargetFree);
        pass(&mut b, &a, 1);
        assert_eq!(marks(&b), [0, stays]);
        b.detach_ability(&a);
        assert_eq!(marks(&b), [0, 0]);
    }
}
/// 3090DFC: only with `_interruptible` an interruption takes the buff and ends the search.
#[test]
fn a_unique_buff_ends_with_an_interruption_only_if_it_may() {
    let dqxi = (Enemy, "enemy_5054_dqxi", UNIQUE);
    let cut = changed(dqxi, UNIQUE, &[("_interruptible", json!(1))]);
    for (shipped, stays) in [(&*SHIPPED, 1), (&cut, 0)] {
        let (mut b, one, other) = two();
        let id = b.enemies().next().unwrap().0;
        let [near, _] = by_distance(&b, id, [one, other]);
        let a = attach_of(shipped, &mut b, id, dqxi, &[]);
        cast(&mut b, &a, near);
        pass(&mut b, &a, 2);
        assert_eq!(buffs(&b, near, "enemy_xi_mark[a]"), 1);
        b.interrupt_ability(&a);
        for _ in 0..2 {
            assert_eq!(buffs(&b, near, "enemy_xi_mark[a]"), stays);
            pass(&mut b, &a, 2);
        }
    }
}

/// 307DD48: the global aura of enemy_1319_wdfmpm first leaves its unit and takes its own buff (268A260), then those that
/// it has given. It still listens then, but knows whom it has (307E788), so nobody gets one again.
#[test]
fn a_global_aura_leaves_its_unit_before_it_clears_the_others() {
    let (mut b, _, id) = both();
    let detecting = Buff {
        key: "unit_mainline12[detecting]".into(),
        lifetime: None,
        modifiers: Vec::new(),
        flags: Vec::new(),
    };
    b.add_buff(id, None, detecting).unwrap().unwrap();
    let start = b.trace().unwrap().len();
    let wolf = (Enemy, "enemy_1319_wdfmpm", "GlobalAuraAbility");
    let a = attach(&mut b, id, wolf, &[]);
    // The buff that it gives is a flag. As that goes, the unit is born once more.
    let born: Listener =
        Arc::new(|b, (unit, _)| b.emit(BattleEvent::UnitBorn, unit.unwrap(), Arg::Nothing));
    let events = &mut b.unit_mut(id).events;
    events.listen(UnitEvent::AbnormalFlagDirty, false, &born);
    b.detach_ability(&a);
    let (mut keys, mut off) = (BTreeMap::new(), Vec::new());
    for row in &b.trace().unwrap()[start..] {
        match &row.event {
            Event::BuffNew { buff, key, .. } => drop(keys.insert(*buff, key.as_str())),
            Event::BuffOff { buff, .. } => off.push(keys[buff]),
            _ => {}
        }
    }
    let given = "enemy_wdfmpm[blockFree]";
    assert_eq!(off, ["enemy_wdfmpm[fx]", given]);
    assert_eq!(buffs(&b, id, given), 0);
}

/// 307F804: whichever birth it hears, `_tryRemoveBuffFirstWhenReborn` lets it give its buffs once more.
#[test]
fn a_global_aura_gives_again_at_every_birth_only_if_it_removes_first() {
    let wolf = (Enemy, "enemy_1319_wdfmpm", "GlobalAuraAbility");
    let given = "enemy_wdfmpm[blockFree]";
    for (first, again) in [(true, 1), (false, 0)] {
        let edits = [("_tryRemoveBuffFirstWhenReborn", json!(u8::from(first)))];
        let edited = changed(wolf, wolf.2, &edits);
        for event in [BattleEvent::UnitBorn, BattleEvent::RallypointReborn] {
            let (mut b, _, id) = both();
            let detecting = Buff {
                key: "unit_mainline12[detecting]".into(),
                lifetime: None,
                modifiers: Vec::new(),
                flags: Vec::new(),
            };
            b.add_buff(id, None, detecting).unwrap().unwrap();
            attach_of(&edited, &mut b, id, wolf, &[]);
            assert_eq!(buffs(&b, id, given), 1);
            let start = b.trace().unwrap().len();
            b.emit(event, id, Arg::Nothing);
            let rows = b.trace().unwrap()[start..].iter();
            let new =
                rows.filter(|row| matches!(&row.event, Event::BuffNew { key, .. } if key == given));
            assert_eq!(new.count(), again);
            assert_eq!(buffs(&b, id, given), 1);
        }
    }
}

/// 307D57C, 308039C: the interval gates refresh, not the initial grant.
#[test]
fn siege_global_aura_only_rechecks_with_a_positive_period() {
    let siege = (Character, "char_112_siege", "GlobalAuraAbility");
    let key = "siege_t_1";
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: siege.1.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        operations: vec![crate::stage::Operation {
            stamp: 0,
            op: 0,
            card: 1,
            tile: GridPosition { row: 3, col: 5 },
            direction: 1,
        }],
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let mut run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 30);
    let id = b.operators().next().unwrap().0;
    let buff = b.enabled_buffs(id, key, By::Only(Some(id))).next().unwrap();
    let a = b.buff_ability(buff).unwrap().lock(&b).unwrap().clone();
    for (period, left) in [(None, 1), (Some(-1_f32), 1), (Some(1_f32), 0)] {
        let mut b = b.clone();
        let a = if let Some(seconds) = period {
            b.detach_ability(&a);
            let edited = changed(
                siege,
                siege.2,
                &[("_interval", json!(format!("{:08x}", seconds.to_bits())))],
            );
            attach_of(&edited, &mut b, id, siege, &[])
        } else {
            a.clone()
        };
        assert_eq!(buffs(&b, id, key), 1);
        b.character_mut(id).category = 0;
        b.tick_ability(&a, Fp::from(1));
        assert_eq!(buffs(&b, id, key), left, "{period:?}");
    }
}

/// 30573F4 / 3371304: ThrowSoil keeps its object hit and only runs the spawn on the projectile tile.
#[test]
fn a6_throw_soil_keeps_the_object_hit_and_requires_a_snapshot_tile() {
    use crate::engine::action::FROM_PROJECTILE;
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act55side_05", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 30);
    let (owner, a) = b
        .enemies()
        .find_map(|(id, _)| b.named_ability(id, "ThrowSoil").map(|a| (id, a)))
        .unwrap();
    let at = b
        .all_tiles()
        .find(|&at| &*b.tile(at).key == "tile_trench" && b.bottom(at).is_none())
        .unwrap();
    assert_eq!(b.shot_actions(&a, 0).unwrap().len(), 1);
    assert!(b.shot_actions(&a, 1).is_none());
    let list = b.shot_actions(&a, 2).unwrap();
    let board = b.ability(&a).board.clone();
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.target = None;
    assert!(!b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
    s.tile = Some(at);
    let mut blank = b.clone();
    blank.boards.get_mut(&board).remove("token_key");
    assert!(blank.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
    assert!(blank.bottom(at).is_none());
    assert!(b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
    let trap = b.bottom(at).unwrap();
    assert_eq!(b.character_data(trap).member.character, "trap_342_dsjhye");
    assert_eq!(b.unit(trap).side, crate::entity::BattleSide::Enemy);

    let class = "ProjectileToTileWithExtraActionsAbility";
    let from = (Enemy, "enemy_10257_dsjtsz", class);
    for (replace, count) in [(1, 1), (0, 2)] {
        let fields = [
            ("_extraActionEvent", json!(0)),
            ("_overwriteHitObjectActions", json!(replace)),
        ];
        let edited = changed(from, class, &fields);
        let (mut b, _, owner) = both();
        let a = attach_of(&edited, &mut b, owner, from, &[]);
        assert!(b.shot_actions(&a, 2).is_none());
        assert_eq!(b.shot_actions(&a, 0).unwrap().len(), count);
        assert_eq!(b.purpose(&a) == 0, replace == 1);
    }
}

const ACTIONS: &str = "RangedAttackWithExtraActions";
/// 30191D4, 29EB4B4, 2ECA6AC: the self hit exists, but the tile hit outlives its owner.
#[test]
fn b5_inverter_withdraws_before_the_forced_hit_but_still_flips_tiles() {
    use crate::engine::{PlayerSide, Spawn, SpawnResult};
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act16d5_04", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.record_trace();
    b.start_game(run.into());
    frames(&mut b, 1);
    let at = GridPosition { row: 3, col: 2 };
    let before = b.tile_mode(at).unwrap();
    let card = b.hand(PlayerSide::Default).next().unwrap();
    let how = Spawn {
        free: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(owner)) = b.spawn_card(card, at, 1, how) else {
        panic!("inverter did not deploy");
    };
    let uid = b.instance_uid(owner);
    let a = b.named_ability(owner, "InvertAlly").unwrap();
    let hit = b.damage_node(&a).unwrap();
    assert_eq!(
        b.shot_actions(&a, 0)
            .unwrap()
            .nodes()
            .next()
            .unwrap()
            .damage_hit(),
        Some(&hit)
    );
    assert_eq!(b.shot_actions(&a, 2).unwrap().len(), 1);
    frames(&mut b, 90);
    let rows = b.trace().unwrap();
    let shot = rows
        .iter()
        .find_map(|r| match &r.event {
            Event::Launch {
                source,
                uid: id,
                key,
                ..
            } if *source == uid && key == "projectile_inverter" => Some(*id),
            _ => None,
        })
        .unwrap();
    let stop = rows
        .iter()
        .position(|r| matches!(r.event, Event::ProjStop { uid, .. } if uid == shot))
        .unwrap();
    // 27AF010: withdrawal stops the FSM; recycling the character can happen later.
    assert!(rows[..stop].iter().any(|r| matches!(r.event,
        Event::UnitState { uid: id, to: crate::entity::StateMachine::STOPPED, .. } if id == uid
    )));
    assert!(
        !rows
            .iter()
            .any(|r| matches!(r.event, Event::Impact { uid, .. } if uid == shot))
    );
    assert_eq!(b.tile_mode(at), Some(1 - before));
}

#[test]
#[should_panic(expected = "the attack has a DamageType (2735474)")]
fn b5_inverter_live_self_hit_reaches_the_native_none_error() {
    let (mut b, owner, _) = two();
    let a = attach(&mut b, owner, (Token, "trap_026_inverter", ACTIONS), &[]);
    let list = b.shot_actions(&a, 0).unwrap();
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.target = Some(owner);
    b.run_actions(&list, None, crate::engine::action::FROM_PROJECTILE, &mut s);
}

/// 3036BCC: a shot of enemy_1128_spmage hits its target, and its `_actions` switch the tile where it ends. Those wait for
/// `_actionEvent`, and `_overwriteAbilityActions`, which only the edited ones set, leaves out the hit of the shot itself.
#[test]
fn a_shot_can_bring_more_actions() {
    let mage = (Enemy, "enemy_1128_spmage", ACTIONS);
    let edited = |event, alone| {
        let fields = [
            ("_actionEvent", json!(event)),
            ("_overwriteAbilityActions", json!(alone)),
        ];
        changed(mage, ACTIONS, &fields)
    };
    for (shipped, hits, mode) in [
        (&*SHIPPED, 1, 1),
        (&edited(5, 0), 1, 0),
        (&edited(2, 1), 0, 1),
        (&edited(5, 1), 0, 0),
    ] {
        let (mut b, _, target) = two();
        deployed(&mut b, target);
        let id = b.enemies().next().unwrap().0;
        let at = b.root_tile(target).unwrap();
        let tiles = [at.col, at.col - 1].map(|col| GridPosition { col, ..at });
        for at in tiles {
            plant(&mut b, at, "tile_reed");
        }
        let a = attach_of(shipped, &mut b, id, mage, &[("atk_scale", 0.1)]);
        let start = b.trace().unwrap().len();
        strike(&mut b, &a, target);
        frames(&mut b, 60);
        let (from, to) = (b.instance_uid(id), b.instance_uid(target));
        let rows = b.trace().unwrap()[start..].iter();
        let hit = |row: &&Record| matches!(row.event, Event::Modify { uid, source, target_type: 0, .. } if (uid, source) == (to, from));
        assert_eq!(rows.filter(hit).count(), hits, "{hits} {mode}");
        assert_eq!(tiles.map(|at| b.tile_mode(at)), [Some(mode), Some(0)]);
    }
}

/// 2A52058 / 2A51174: both attack attachments belong to the same skill activation.
#[test]
fn frostleaf_attaches_both_roots_only_while_s2_is_active() {
    let mut b = super::funnels::posted("char_193_frostl", 1, 1, ((3, 5), 3));
    frames(&mut b, 90);
    let id = b.operators().next().unwrap().0;
    let main = b.main_skill(id);
    let [key] = b.skill(id).other_roots[..] else {
        panic!("expected a second root")
    };
    let second = b.unit(id).parts[key.0].clone();
    let attached = |b: &BattleController| {
        (0..)
            .map_while(|i| b.unit(id).attachment(Family::Attack, i))
            .filter(|entry| entry.by == main || entry.by == second)
            .map(|entry| entry.by.clone())
            .collect::<Vec<_>>()
    };
    assert!(attached(&b).is_empty());
    b.change_own_sp(id, Fp::from(100), true);
    assert!(b.op_trig_skill(id, false, false));
    frames(&mut b, 30);
    assert_eq!(attached(&b), [main.clone(), second.clone()]);
    let left = b.skill(id).state.remaining;
    b.tick_skill(id, left);
    assert!(attached(&b).is_empty());
}

const EXTRA: &str = "ExtraAbilities";
/// 3142200 and 31423CC: the passive of skchr_svash2_2 is there as long as the attack beside it is attached, and has its
/// board.
#[test]
fn extra_abilities_come_and_go_with_their_host() {
    let svash = (Skill, "skchr_svash2_2", "MeleeAttack");
    let mut own = Shipped::open();
    // The nodes of these three buffs have nothing to do with it.
    own.set(svash.0, svash.1, (svash.2, "_activeBuffs"), json!([]));
    own.set(
        svash.0,
        svash.1,
        ("BuffDuringCastingFixed", "_buffs"),
        json!([]),
    );
    let mut extra = plain("extra");
    extra[0][5] = json!([[1, 0, "00000000", 1, 0]]);
    own.set(
        svash.0,
        svash.1,
        ("PassiveBuffAbility", "_buffs"),
        json!([extra]),
    );
    for on in [1, 0] {
        if on == 0 {
            own.set(svash.0, svash.1, (EXTRA, "_abilities"), json!([]));
        }
        let (mut b, id, _) = two();
        let before = b.unit(id).atk();
        let a = attach_of(&own, &mut b, id, svash, &[("atk", 50.)]);
        assert_eq!(buffs(&b, id, "extra"), on);
        assert_eq!(b.unit(id).atk() > before, on == 1);
        b.detach_ability(&a);
        assert_eq!(buffs(&b, id, "extra"), 0);
        assert_eq!(b.unit(id).atk(), before);
    }
}

/// 3142324, 30ABCC0: extras attach before the numbered choices, but are never choices.
#[test]
fn blood_fountain_extra_keeps_its_signal_and_lifetime_separate() {
    let mut shipped = Shipped::open();
    let key = "enemy_1547_blord_2";
    let class = "AbilitySelectableGroup";
    for (flag, expected) in [(1, "skill.FountainDamage"), (0, "skill")] {
        if flag == 0 {
            shipped.set(Enemy, key, (EXTRA, "_useExtraAbilitySignal"), json!(0));
        }
        let loaded = shipped.ability(Enemy, key, class).unwrap();
        let (mut b, _, id) = both();
        b.unit_mut(id).searches = Arc::new(loaded.searches);
        b.set_up_searches(id);
        let a = b.make_abilities(id, &loaded.specs).pop().unwrap();
        assert_eq!(&*b.ability(&a).meta.object_name, "BloodFountain2");
        let mut input = data(&[("sample", 2.)]);
        input.signal = Some("skill".into());
        b.give_ability(&a, id, &input);
        let links = b.ability(&a).children.clone();
        assert_eq!(links.len(), 4);
        let extra = &links[3].0;
        assert_eq!(b.ability(extra).signal.as_deref(), Some(expected));
        let before = b.unit(id).attached.len();
        b.attach_ability(&a, id, false);
        assert_eq!(b.unit(id).attached[before + 1], *extra);
        b.assign_ability_board(&a, "sample", BlackboardValue::Number(3.));
        let sample = |a| b.board(Some(&b.ability(a).board)).number("sample");
        assert_eq!(sample(extra), Some(2.));
        for (i, signal) in ["skill.1", "skill.2", "skill.3"].into_iter().enumerate() {
            let child = &links[i].0;
            assert_eq!(b.ability(child).signal.as_deref(), Some(signal));
            assert_eq!(b.unit(id).attached[before + 2 + i], *child);
            assert_eq!(sample(child), Some(3.));
        }
        b.detach_ability(&a);
        assert_eq!(b.unit(id).attached.len(), before);
        assert!(links.iter().all(|(c, _)| !b.ability(c).attached));
    }
    shipped.set(Enemy, key, (EXTRA, "_abilities"), json!([]));
    let (mut b, _, id) = both();
    let a = attach_of(&shipped, &mut b, id, (Enemy, key, class), &[]);
    let links = &b.ability(&a).children;
    assert_eq!(links.len(), 3);
    assert_eq!(b.ability(&links[0].0).signal.as_deref(), Some(".1"));
}

/// 3097BF0 and 3097DE0: char_4015_spuria has a buff while it is stunned, from the very change of the flag on.
/// `_disableWhenAbnormalFlag` asks for the opposite.
#[test]
fn a_toggle_follows_the_flags_of_its_owner() {
    let class = "AbnormalFlagsToggleChecker";
    let spuria = (Character, "char_4015_spuria", TOGGLE);
    let without = changed(spuria, class, &[("_disableWhenAbnormalFlag", json!(1))]);
    for (shipped, on) in [(&*SHIPPED, 1), (&without, 0)] {
        let (mut b, id, _) = two();
        let a = attach_of(shipped, &mut b, id, spuria, &[]);
        let has = |b: &BattleController| buffs(b, id, "spuria_s_2[no_effect]");
        assert_eq!(has(&b), 1 - on);
        flag(&mut b, id, Flag::Silenced);
        assert_eq!(has(&b), 1 - on, "only a stun counts");
        let stun = flag(&mut b, id, Flag::Stunned);
        assert_eq!(has(&b), on);
        b.remove_buff(stun);
        assert_eq!(has(&b), 1 - on);
        b.detach_ability(&a);
        flag(&mut b, id, Flag::Stunned);
        assert_eq!(has(&b), 0);
    }
}

fn combo(
    b: &mut BattleController,
    id: InstanceId,
    key: &str,
    combos: u64,
    immune: u64,
) -> crate::engine::BuffId {
    let mut data = crate::entity::BuffData::from(Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.masks.combos = combos;
    data.masks.combo_immunes = immune;
    b.create_buff(
        (id, None),
        &Arc::new(data),
        Blackboard::default(),
        None,
        None,
    )
    .unwrap()
}

/// 3097F48: sleep alone brings flag 19. Removing one provider need not remove the flag.
#[test]
fn a_toggle_follows_a_flag_brought_by_sleep() {
    let (mut b, _, id) = both();
    let a = attach(&mut b, id, (Enemy, "enemy_1529_dsdevr", TOGGLE), &[]);
    let on = |b: &BattleController| buffs(b, id, "dsdevr_dsrunr_evade");
    assert_eq!(on(&b), 1);
    let first = combo(&mut b, id, "first", 1, 0);
    assert_eq!(on(&b), 0);
    let last = combo(&mut b, id, "last", 1, 0);
    b.remove_buff(first);
    assert_eq!(on(&b), 0);
    let immune = combo(&mut b, id, "awake", 0, 1);
    assert_eq!(on(&b), 1);
    b.remove_buff(immune);
    assert_eq!(on(&b), 0);
    b.remove_buff(last);
    assert_eq!(on(&b), 1);
    b.detach_ability(&a);
    let sleep = combo(&mut b, id, "sleep", 1, 0);
    b.remove_buff(sleep);
    assert_eq!(on(&b), 0);
}

/// 3097BF0: BLOCK_FREE also comes from shelter, but not from nightmare.
#[test]
fn a_toggle_watches_block_free_without_matching_every_combo() {
    let from = (Character, "char_4015_spuria", TOGGLE);
    let own = changed(
        from,
        "AbnormalFlagsToggleChecker",
        &[("_abnormalFlags", json!([3]))],
    );
    let (mut b, id, _) = two();
    attach_of(&own, &mut b, id, from, &[]);
    let has = |b: &BattleController| buffs(b, id, "spuria_s_2[no_effect]");
    combo(&mut b, id, "dream", 8, 0);
    assert_eq!(has(&b), 0);
    let shelter = combo(&mut b, id, "shelter", 2, 0);
    assert_eq!(has(&b), 1);
    b.remove_buff(shelter);
    assert_eq!(has(&b), 0);
}

/// 3097BF0 calls GetAbnormalCombo, which also counts nightmare as sleep (270063C).
#[test]
fn a_toggle_checks_combinations_as_alternatives_to_direct_flags() {
    let from = (Character, "char_4015_spuria", TOGGLE);
    let own = changed(
        from,
        "AbnormalFlagsToggleChecker",
        &[("_abnormalCombos", json!([0, 2]))],
    );
    let (mut b, id, _) = two();
    let a = attach_of(&own, &mut b, id, from, &[]);
    let has = |b: &BattleController| buffs(b, id, "spuria_s_2[no_effect]");
    assert_eq!(has(&b), 0);
    combo(&mut b, id, "shelter", 2, 0);
    assert_eq!(has(&b), 0);
    let dream = combo(&mut b, id, "dream", 8, 0);
    assert_eq!(has(&b), 1);
    let stun = flag(&mut b, id, Flag::Stunned);
    b.remove_buff(dream);
    assert_eq!(has(&b), 1);
    b.remove_buff(stun);
    assert_eq!(has(&b), 0);
    let isolate = combo(&mut b, id, "isolate", 4, 0);
    assert_eq!(has(&b), 1);
    b.remove_buff(isolate);
    b.detach_ability(&a);
    combo(&mut b, id, "sleep", 1, 0);
    assert_eq!(has(&b), 0);
}

/// 30A1268: char_348_ceylon has more ATK as long as the map has the tag that it asks for, which each tick finds out. The
/// buff takes only what is addressed to its key (273FB64), as her talent has it.
#[test]
fn a_toggle_follows_the_tags_of_the_map() {
    let ceylon = (Character, "char_348_ceylon", TOGGLE);
    for tagged in [false, true] {
        let (mut b, id, _) = two();
        b.set_map_tag("main_11", true);
        if tagged {
            b.set_map_tag("water", true);
        }
        let before = b.unit(id).atk();
        let a = attach(&mut b, id, ceylon, &[("celyon_t_1[map].atk", 0.18)]);
        assert_eq!(b.unit(id).atk() > before, tagged);
        for on in [!tagged, tagged] {
            // The tags are counted.
            b.set_map_tag("water", on);
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, "celyon_t_1[map]"), usize::from(on));
            assert_eq!(b.unit(id).atk() > before, on);
        }
    }
}

/// Makes this a tile `key` that has the modes of shipped reed.
fn plant(b: &mut BattleController, at: GridPosition, key: &str) {
    let reed = LEVEL_INPUTS
        .tile(&Log::default(), "tile_reed")
        .unwrap()
        .unwrap();
    let grants = reed.as_ref().unwrap().grants.as_ref().unwrap();
    let tile = b.tile_mut(at);
    (tile.key, tile.conditions) = (key.into(), 1);
    tile.terrain = Some(Arc::new(Terrain {
        options: grants.options.clone(),
        side: grants.side,
        clear: grants.clear,
        enemy_switch: grants.enemy_switch,
        mode: 0,
        groups: vec![Vec::new(); 4],
    }));
}
/// 30A248C and 30A2800: enemy_1288_duskls asks for `cnt` tiles of burning reed (mode 1) within `range_radius`, at first
/// and in each tick. Its attachment sets the range to the radius of the ability (268AE94), without `range_scale`.
#[test]
fn a_toggle_searches_a_range_for_tiles() {
    let duskls = (Enemy, "enemy_1288_duskls", TOGGLE);
    // Isolate the checker from the damage template, which is not installed by two().
    let own = changed(duskls, TOGGLE, &[("_buffs", json!([plain("ep_damage")]))]);
    // It stands on reed, beside which there is one more.
    for (key, mode, radius, least, on) in [
        ("tile_reed", 1, 1.5, 1., 1),
        ("tile_reed", 1, 1.5, 2., 1),
        ("tile_reed", 1, 1.5, 3., 0),
        ("tile_reed", 1, 0.5, 1., 1),
        ("tile_reed", 1, 0.5, 2., 0),
        ("tile_reed", 2, 1.5, 1., 0),
        ("tile_road", 1, 1.5, 1., 0),
    ] {
        // An operator, unlike an enemy, is in the middle of its tile.
        let (mut b, id, _) = two();
        let at = b.root_tile(id).unwrap();
        for col in [at.col - 1, at.col] {
            let at = GridPosition { col, ..at };
            plant(&mut b, at, key);
            assert!(b.switch_tile(at, mode));
        }
        let board = [
            ("range_radius", radius),
            ("range_scale", 2.),
            ("cnt", least),
        ];
        let a = attach_of(&own, &mut b, id, duskls, &board);
        let has = |b: &BattleController| buffs(b, id, "ep_damage");
        assert_eq!(has(&b), on, "{key} {mode} {radius} {least}");
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(has(&b), on, "{key} {mode} {radius} {least}");
        b.detach_ability(&a);
        assert_eq!(has(&b), 0);
    }
}

#[test]
fn a4_pepe_toggles_at_one_whole_charge() {
    let mut b = funnels::posted("char_284_spot", 1, 0, ((2, 2), 1));
    frames(&mut b, 30);
    let id = b.operators().next().unwrap().0;
    let cost = b.skill(id).config.cost;
    assert!(cost > 0);
    b.unit_mut(id).sp.max = cost;
    let pepe = (Skill, "skchr_pepe_1", TOGGLE);
    let shipped = changed(pepe, TOGGLE, &[("_buffs", json!([]))]);
    let a = attach_of(&shipped, &mut b, id, pepe, &[]);
    for sp in [cost - 1, cost] {
        b.unit_mut(id).sp.set(Fp::from(sp));
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(crate::parts::ability::toggle::toggled(&b, &a), sp == cost);
    }
}

/// 30A48B8: char_422_aurora has its buff as long as its SP are at most `sp_ratio` of the whole, without which
/// `_maxSpRatio` holds.
#[test]
fn a_toggle_follows_the_sp_of_its_owner() {
    let aurora = (Character, "char_422_aurora", TOGGLE);
    for (board, on) in [(&[("sp_ratio", 0.5)][..], [1, 1, 0, 0]), (&[][..], [1; 4])] {
        let (mut b, id, _) = two();
        b.unit_mut(id).sp.max = 10;
        let a = attach(&mut b, id, aurora, board);
        for (sp, on) in [0, 5, 6, 10].into_iter().zip(on) {
            b.unit_mut(id).sp.set(Fp::from(sp));
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, "aurora_t_1"), on, "{sp}");
        }
    }
}
/// With `_waitForAttackFinished` skchr_blkkgt_1 also asks for the end of an attack.
#[test]
fn a_toggle_can_wait_for_the_end_of_an_attack() {
    let blkkgt = (Skill, "skchr_blkkgt_1", TOGGLE);
    let class = "SpRatioToggleChecker";
    // The nodes of its own buff have nothing to do with it.
    let fields = [
        ("_buffs", json!([plain("full")])),
        ("_unmanagedBuffsWhenToggleOn", json!([])),
    ];
    let mut own = changed(blkkgt, TOGGLE, &fields);
    for waits in [1, 0] {
        own.set(
            blkkgt.0,
            blkkgt.1,
            (class, "_waitForAttackFinished"),
            json!(waits),
        );
        let (mut b, id, _) = two();
        b.unit_mut(id).sp.max = 10;
        b.unit_mut(id).sp.set(Fp::from(10));
        for kind in [Channel::Attack, Channel::Combat] {
            b.interrupt_channel(id, kind);
        }
        let a = attach_of(&own, &mut b, id, blkkgt, &[]);
        assert_eq!(buffs(&b, id, "full"), 1);
        let attack = b.channel(id, Channel::Attack).unwrap();
        for (attacks, on) in [(true, 1 - waits), (false, 1)] {
            b.ability_mut(&attack).cast.active = attacks;
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, "full"), on, "{waits} {attacks}");
        }
        b.unit_mut(id).sp.set(Fp::from(9));
        b.tick_ability(&a, b.delta_play_time_fp());
        assert_eq!(buffs(&b, id, "full"), 0);
    }
}

const GROUP: &str = "ToggleablePassiveAbilityGroup";
/// 30A5C8C and 30A5E28: the aura of char_4195_radian is attached while the map has its tag, with the board of the group. The
/// signals of the children count from 1 (30A5D94).
/// Without `_setToggleFalseOnDetached` it outlasts the group.
#[test]
fn a_toggle_can_attach_other_abilities() {
    let radian = (Character, "char_4195_radian", GROUP);
    let stays = changed(radian, GROUP, &[("_setToggleFalseOnDetached", json!(0))]);
    for (shipped, left) in [(&*SHIPPED, 0), (&stays, 1)] {
        let (mut b, id, _) = two();
        let before = b.unit(id).max_hp();
        let a = attach_of(shipped, &mut b, id, radian, &[("max_hp", 0.5)]);
        let has = |b: &BattleController| buffs(b, id, "radian_master_1[char_attribute]");
        let child = b.ability(&a).children[0].0.clone();
        assert_eq!(b.ability(&child).signal.as_deref(), Some(".1"));
        assert_eq!((has(&b), b.ability(&child).attached), (0, false));
        for on in [true, false, true] {
            b.set_map_tag("rogue_yan", on);
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!((has(&b), b.ability(&child).attached), (usize::from(on), on));
            assert_eq!(b.unit(id).max_hp() > before, on);
        }
        b.detach_ability(&a);
        assert_eq!(has(&b), left);
        b.detach_ability(&child);
        assert_eq!(has(&b), 0);
    }
}

/// 2E9E228: the chain of the mage has a range of its own, besides its element damage.
#[test]
fn chains_with_element_damage_and_an_own_range_load() {
    for (kind, key) in [(Character, "char_306_leizi"), (Enemy, "enemy_1225_dkmage")] {
        SHIPPED.ability(kind, key, "RangedAttack").unwrap();
    }
}

#[test]
fn an_extra_part_refuses_what_it_does_not_read() {
    let dqxi = (Enemy, "enemy_5054_dqxi", UNIQUE);
    let mage = (Enemy, "enemy_1128_spmage", ACTIONS);
    let svash = (Skill, "skchr_svash2_2", "MeleeAttack");
    let spuria = (Character, "char_4015_spuria", TOGGLE);
    let flags = "AbnormalFlagsToggleChecker";
    let aurora = (Character, "char_422_aurora", TOGGLE);
    let radian = (Character, "char_4195_radian", GROUP);
    // One copy of the data for all of them.
    let mut own = Shipped::open();
    for (from, class, field, value) in [
        (dqxi, UNIQUE, "_useTileSelectorForSearchCharacter", json!(1)),
        (mage, ACTIONS, "_actionEvent", json!(7)),
        (mage, ACTIONS, "_damageType", json!(99)),
        (svash, EXTRA, "_useExtraAbilitySignal", json!(2)),
        (spuria, flags, "_abnormalCombos", json!([4])),
        (spuria, flags, "_abnormalCombos", json!([-1])),
        (spuria, flags, "_abnormalFlags", json!([46])),
        (
            aurora,
            "SpRatioToggleChecker",
            "_maxSpRatio",
            json!("7f800000"),
        ),
        (radian, GROUP, "_abilities", json!([])),
    ] {
        own.set(from.0, from.1, (class, field), value);
        let why = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(why.to_string().contains(field), "{field}: {why}");
    }
    own.set(
        Skill,
        "sktok_gractrl",
        (EXTRA, "_abilities"),
        json!([[0, 0]]),
    );
    let why = own
        .ability(Skill, "sktok_gractrl", "AbilityParallelGroup")
        .err()
        .unwrap();
    assert!(why.to_string().contains("require a child ability"), "{why}");
}

#[test]
fn gractrl_attaches_the_extra_before_the_auras_but_does_not_cast_it_in_parallel() {
    let level = Run::load(
        &GameData::open(Path::new("data")).unwrap(),
        "act25side_03",
        &LEVEL_INPUTS,
        &Input::default(),
    )
    .unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(level.templates));
    let before = b.unit(id).attached.len();
    let a = attach(
        &mut b,
        id,
        (Skill, "sktok_gractrl", "AbilityParallelGroup"),
        &[],
    );
    let links = b.ability(&a).children.clone();
    assert_eq!(links.len(), 4);
    let extra = &links[3].0;
    assert_eq!(
        b.named_ability(id, "ristar_slow_start").as_ref(),
        Some(extra)
    );
    assert_eq!(&b.unit(id).attached[before + 1], extra);
    assert!(b.ready(extra));
    assert!(!b.active_category(&a));
    assert!(!b.cast_direct(&a, None, true));
    b.assign_ability_board(&a, "sample", BlackboardValue::Number(3.));
    for (i, (child, _)) in links.iter().enumerate() {
        let board = b.board(Some(&b.ability(child).board));
        assert_eq!(board.number("sample"), (i < 3).then_some(3.));
    }
    b.detach_ability(&a);
    assert_eq!(b.unit(id).attached.len(), before);
}
#[test]
fn duskls_loads_its_fire_passive_and_checks_the_ratio() {
    let key = "enemy_1288_duskls";
    let loaded = SHIPPED.ability(Enemy, key, TOGGLE).unwrap();
    let buffs = &loaded.specs.last().unwrap().meta.passive;
    assert_eq!(buffs[0].template.as_deref(), Some("enemy_duskls_ep_damage"));
    let bad = data(&[("ep_damage_ratio", f32::MAX)]);
    let why = SHIPPED
        .ability_on(Enemy, key, TOGGLE, &bad.board)
        .err()
        .unwrap()
        .to_string();
    assert!(
        why.contains("enemy_duskls_ep_damage") && why.contains("blackboard[ep_damage_ratio]"),
        "{why}"
    );
}

/// 268BFF8, 322387C, 3223A4C: a forced hit may replace the handout cache before checking its target.
#[test]
fn shared_extra_damage_can_force_the_cache_and_keep_the_source() {
    use crate::engine::action::FROM_PROJECTILE;
    let from = (Skill, "skchr_bgsnow_2", ACTIONS);
    let record = LEVEL_INPUTS.asset_record(from.0, from.1).unwrap();
    let rows: Vec<Value> = serde_json::from_str(record).unwrap();
    let serialized = rows
        .iter()
        .flat_map(|r| r[2].as_array().unwrap())
        .find_map(|v| v[0].as_str().filter(|s| s.contains("AdvancedApplyDamage")))
        .unwrap();
    let mut list: Vec<Value> = serde_json::from_str(serialized).unwrap();
    list[1]["_forceUseProjectileCachedAtk"] = json!(true);
    for (from_board, with_source) in [(false, false), (true, false), (true, true)] {
        list[1]["_getCachedAtkFromBlackboard"] = json!(from_board);
        list[1]["_useSourceWhenUseCachedAtk"] = json!(with_source);
        let json = serde_json::to_string(&list).unwrap();
        let fields = [("_actions", json!([json, []]))];
        let edited = changed(from, ACTIONS, &fields);
        if from_board {
            // 3036D90 preprocesses this list for its projectile, whose handout is the only cache. No record asks for more.
            let why = edited.ability(from.0, from.1, from.2).err().unwrap();
            assert!(why.to_string().contains("carrier's handout cache"), "{why}");
            continue;
        }
        let (mut b, owner, target) = both();
        let a = attach_of(&edited, &mut b, owner, from, &[]);
        let actions = b.shot_actions(&a, 0).unwrap();
        let hit = actions.node(actions.len() - 1);
        let board = b.ability(&a).board.clone();
        let launched = b.unit(owner).atk();
        b.unit_mut(owner).overwrite(Attribute::Atk, Fp::from(300));
        let mut s = b.snapshot();
        s.source = Some(owner);
        s.target = None;
        b.write(Some(&board), "atk", BlackboardValue::Number(200.));
        assert!(!hit.execute(&mut b, Some(&board), FROM_PROJECTILE, &mut s));
        b.remove_board_key(&board, "atk");
        s.target = Some(target);
        let atk = if from_board { Fp::from(200) } else { launched };
        let info = AttackInfo::new(atk, DamageType::Physical, Fp::from(1));
        let by = with_source.then(|| b.unit(owner));
        let expected = b.unit(target).calculate(&info, by);
        let before = b.unit(target).hp;
        let start = b.trace().unwrap().len();
        assert!(hit.execute(&mut b, Some(&board), FROM_PROJECTILE, &mut s));
        assert_eq!(before - b.unit(target).hp, expected);
        let uid = if with_source {
            b.instance_uid(owner)
        } else {
            0
        };
        let mut rows = b.trace().unwrap()[start..].iter();
        assert!(rows.any(|r| matches!(r.event, Event::Modify { source, .. } if source == uid)));
    }
}

/// 9303BEC: the last action reuses the damage node, not just its JSON.
#[test]
fn bgsnow_shares_one_shot_hit_per_serialized_array() {
    for key in ["skchr_bgsnow_2", "sktok_bgsnow_2"] {
        let from = (Skill, key, ACTIONS);
        let (mut b, owner, _) = both();
        let a = attach(&mut b, owner, from, &[]);
        let shots = b.shot_actions(&a, 0).unwrap();
        let last = shots.len() - 1;
        assert!(Arc::ptr_eq(&shots.shared(last - 2), &shots.shared(last)));
        assert!(!Arc::ptr_eq(
            &shots.shared(last - 3),
            &shots.shared(last - 1)
        ));

        let rows: Vec<Value> =
            serde_json::from_str(LEVEL_INPUTS.asset_record(Skill, key).unwrap()).unwrap();
        let state = rows
            .iter()
            .flat_map(|r| r[2].as_array().unwrap())
            .find_map(|v| v[0].as_str().filter(|s| s.contains("$ref")))
            .unwrap();
        for (index, field) in [(1, "$id"), (3, "$ref")] {
            let mut list: Value = serde_json::from_str(state).unwrap();
            list[index][field] = json!("2");
            let edited = changed(
                from,
                ACTIONS,
                &[("_actions", json!([list.to_string(), []]))],
            );
            let why = edited
                .ability(Skill, key, ACTIONS)
                .err()
                .unwrap()
                .to_string();
            assert!(why.contains("SerializedState[3].$ref"), "{why}");
        }
    }
}

#[test]
fn other_shipped_extra_actions_and_projectiles_load() {
    for key in ["sktok_fcanon", "sktok_fxdtwr_1"] {
        SHIPPED.ability(Skill, key, ACTIONS).unwrap();
    }
    for key in ["projectile_fcanon", "projectile_trap_fxdtwr"] {
        SHIPPED.projectile(key).unwrap();
    }
}
