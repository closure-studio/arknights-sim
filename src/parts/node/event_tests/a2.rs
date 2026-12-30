use super::*;
use crate::engine::{Attribute, CancelReason, SpawnResult};
use crate::entity::DamageType::{Arts, Physical};
use crate::stage::GridPosition;

#[test]
fn rockr_stun_reads_elapsed_time_even_on_an_unlimited_buff() {
    let list = node(
        "rockr_s_2[overload]",
        "AssignBuffExistingTimeIntoBlackboard",
        "_extraDurationKey",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_4040_rockr", 1, 4);
    for _ in 0..10 {
        b.on_tick(|_, _| {});
    }
    let elapsed = b
        .unit(id)
        .buffs
        .state(s.buff.unwrap().uid)
        .unwrap()
        .existing;
    assert!(elapsed > Fp::default());
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("stun"), Some(elapsed.as_float()));
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn rockr_overload_changes_the_limit_not_the_current_target_or_stack() {
    use crate::parts::ability::funnel::remote;
    let events = &template("rockr_s_2[overload]")["eventToActions"];
    let raise = checked_node(events["ON_BUFF_START"][0].clone(), "_resetToOne");
    let reset = checked_node(events["ON_BUFF_FINISH"][3].clone(), "_resetToOne");
    let (mut b, id, mut s) = w3_r3::deployed("char_4040_rockr", 1, 4);
    let h = b.boards.insert((*b.skill(id).board).clone());
    let scale = b.board(Some(&h)).number("scale").unwrap();
    let talent = remote::talent(&b, id).unwrap();
    let attack = b.main_skill(id);
    let target = moving_enemy(&mut b);
    let hit = |b: &mut Battle| remote::scale(b, &talent, &attack, target);
    for _ in 0..10 {
        hit(&mut b);
    }
    let base = hit(&mut b);
    for _ in 0..2 {
        assert!(b.run_actions(&raise, Some(&h), BUFF, &mut s));
        assert!(hit(&mut b) > base);
        for _ in 0..10 {
            hit(&mut b);
        }
        assert_eq!(hit(&mut b), base * scale);
    }
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(hit(&mut b), base);
    s.source = Some(target);
    assert!(!b.run_actions(&raise, Some(&h), BUFF, &mut s));
}

#[test]
fn provence_uses_body_direction_and_excludes_only_the_exact_forward_tile() {
    let name = "CheckModifierDirectionOffset";
    let front = node("prove_t_1[b]", name, "_offset");
    let other = node("prove_t_1[a]", name, "_exceptThisOffset");
    let (mut b, id, mut s) = w3_r3::deployed("char_145_prove", 0, 4);
    let target = moving_enemy(&mut b);
    s.target = Some(target);
    let (x, y) = b.grid(id).center();
    for (dir, dx, dy) in [(0, 0., 1.), (1, 1., 0.), (2, 0., -1.), (3, -1., 0.)] {
        b.set_direction(id, dir);
        for d in [1., 2.] {
            b.set_position(target, (x + dx * d, y + dy * d));
            assert_eq!(b.run_actions(&front, None, BUFF, &mut s), d == 1.);
            assert_eq!(b.run_actions(&other, None, BUFF, &mut s), d != 1.);
        }
    }
    s.target = None;
    assert!(!b.run_actions(&other, None, BUFF, &mut s));
}

#[test]
fn provence_adds_a_continuous_bonus_only_for_positive_loss_and_step() {
    let list = node(
        "hp_ratio_to_atk_scale",
        "TargetHpRatioToAtkScale",
        "_startHpRatio",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_145_prove", 0, 4);
    let h = b.boards.insert((*b.skill(id).board).clone());
    let step = b.fp(Some(&h), "hp_ratio_drop", 0.);
    let up = b.fp(Some(&h), "atk_scale_up", 0.);
    assert!(step > Fp::default() && up > Fp::default());
    let half = Fp::from_float(0.5);
    let max = b.unit(id).max_hp();
    for (hp, bonus) in [(max, Fp::default()), (max * half, half * up / step)] {
        b.unit_mut(id).hp = hp;
        s.atk_info.atk_scale = Fp::from(2);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(s.atk_info.atk_scale, Fp::from(2) + bonus);
    }
    b.write(Some(&h), "hp_ratio_drop", V::Number(0.000001));
    s.atk_info.atk_scale = Fp::from(2);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(s.atk_info.atk_scale, Fp::from(2));
    s.target = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn melanite_replaces_the_prior_miss_mask_instead_of_extending_it() {
    let list = node("melnte_e_002_tr", "SetIgnoreMissFlag", "_ignoreMissFlag");
    let (mut b, _, _, mut s) = owner();
    for kind in [Physical, Arts] {
        s.modifier.damage = Some(kind);
        s.modifier.ignore_miss = 4;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(s.modifier.ignores(CancelReason::Miss), kind == Physical);
    }
}

#[test]
fn mayer_module_grants_only_the_first_slot_and_counts_other_live_instances_on_finish() {
    use crate::engine::{PlayerSide, Reason, Spawn};
    use crate::stage::{GameData, Input, Member, Module, Run};
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0003,
            character: "char_242_otter".into(),
            phase: 2,
            level: 50,
            favor: 100,
            potential: 0,
            skill: 0,
            skill_level: 7,
            module: Some(Module {
                id: "uniequip_002_otter".into(),
                level: 1,
            }),
        }],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let spawn = |b: &mut Battle, card, row, col| {
        let how = Spawn {
            free: true,
            force: true,
            ..Default::default()
        };
        let SpawnResult::Succeeded(Some(id)) =
            b.spawn_card(card, GridPosition { row, col }, 2, how)
        else {
            panic!("failed to deploy");
        };
        for _ in 0..30 {
            b.on_tick(|_, _| {});
        }
        id
    };
    let card = b
        .find_card(PlayerSide::Default, input.squad[0].card)
        .unwrap();
    let host = spawn(&mut b, card, 4, 5);
    let token = b.token_card(host).unwrap();
    let free = |b: &Battle| {
        b.enabled_buffs(host, "otter_equip_1_1_p1[card]", By::Anyone)
            .next()
            .is_some()
    };
    assert!(free(&b));
    let first = spawn(&mut b, token, 3, 4);
    assert!(!free(&b));
    let buff = b
        .enabled_buffs(first, "otter_equip_1_1_p1[token]", By::Anyone)
        .next()
        .unwrap();
    let board = b.unit(first).buffs.board(buff.uid).unwrap().clone();
    let mut s = b.snapshot();
    s.buff = Some(buff);
    let list = node(
        "free_summon[token]",
        "CheckTheLeftSameDeployedToken",
        "_minCnt",
    );
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let second = spawn(&mut b, token, 3, 5);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    b.finish_me(second, Reason::Withdraw);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(!free(&b));
    b.finish_me(first, Reason::Withdraw);
    assert!(free(&b));
}

#[test]
fn mayer_blast_samples_the_host_at_cast_start_but_not_with_zero_token_atk() {
    let (mut b, host, how) = token_projectile::deploy("char_242_otter", 1);
    let card = b.token_card(host).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("token did not deploy");
    };
    let a = b.main_skill(token);
    let hit = b.damage_node(&a).unwrap();
    let base = b.hit_state(&hit).scale;
    b.overwrite_raw(host, Attribute::Atk, Fp::from(300), true);
    for (atk, factor) in [(100, 3), (0, 1)] {
        let mut b = b.clone();
        b.overwrite_raw(token, Attribute::Atk, Fp::from(atk), true);
        b.behaviours(&a, |b, c, i| c.cast_start(b, &a, i));
        assert_eq!(b.hit_state(&hit).scale, base * Fp::from(factor));
    }
}
