use super::*;
use crate::engine::{Attribute, Buff};
use crate::entity::{AbilityPtr, BuffData, Terms};

#[test]
fn deploy_cost_checks_the_buff_owners_live_born_state() {
    let list = node(
        "common_apply_deploy_cost_post_delta",
        "CheckCharacterInBornState",
        "_ownerType",
    );
    let (mut b, _, c, mut s) = owner();
    s.buff = Some(attach(&mut b, c, c));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    for _ in 0..40 {
        b.on_tick(|_, _| {});
    }
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn dufrbl_trail_and_death_effects_need_their_owner_but_no_draws() {
    let events = &template("enemy_dufrbl_t")["eventToActions"];
    for event in ["ON_BUFF_START", "ON_BUFF_FINISH"] {
        let list = load(json!([events[event][0]])).unwrap();
        let (mut b, _, _, mut s) = owner();
        let before = b.random_trivial().drawn;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.random_trivial().drawn, before);
        s.buff = None;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}

#[test]
fn dufrbl_scales_only_ui_and_requires_a_buff() {
    let list = node(
        "enemy_dufrbl_t",
        "UpdateObjectScaleViaRemainingRatio",
        "_mountPointType",
    );
    let (mut b, id, _, mut s) = owner();
    let pos = b.root_position(id);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.root_position(id), pos);
    s.buff = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let mut wrong = row("enemy_dufrbl_t", "UpdateObjectScaleViaRemainingRatio");
    wrong["_mountPointType"] = json!("ROOT");
    assert!(load(json!([wrong])).is_err());
}

#[test]
fn bouncy_restores_friction_instead_of_reading_the_board_again() {
    let actions = &template("enemy_bouncy_friction")["eventToActions"];
    let start = checked_node(
        actions["ON_BUFF_START"][0].clone(),
        "_restoreFrictionFactor",
    );
    let finish = checked_node(
        actions["ON_BUFF_FINISH"][0].clone(),
        "_restoreFrictionFactor",
    );
    let (mut b, _, _, mut s) = owner();
    let mut board = Blackboard::default();
    board.put(
        "friction_factor",
        crate::engine::BlackboardValue::Number(0.25),
    );
    let board = b.boards.insert(board);
    assert!(!b.run_actions(&start, Some(&board), BUFF, &mut s));
    let id = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, id));
    for (list, expected) in [(&start, 0.25), (&finish, 1.)] {
        assert!(b.run_actions(list, Some(&board), BUFF, &mut s));
        assert_eq!(b.enemy(id).forced.friction, expected);
    }
}

#[test]
fn chiave_checks_the_robot_deck_grant_not_the_held_card_buff() {
    use crate::engine::{PlayerSide, Spawn, SpawnResult};
    use crate::stage::{GameData, GridPosition, Input, Member, Run};
    let check = node("chiave_t_1", "CheckContainsDeckBuff", "_key");
    let add = node(
        "chiave_t_1[deck]",
        "CreateCardBuffFilterByDeckBuff",
        "_buffKey",
    );
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_285_medic2".into(),
            phase: 0,
            level: 30,
            favor: 0,
            potential: 5,
            skill: -1,
            skill_level: 0,
            skin: None,
            module: None,
        }],
        ..Default::default()
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let card = b.find_card(PlayerSide::Default, 1).unwrap();
    let how = Spawn {
        free: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(id)) =
        b.spawn_card(card, GridPosition { row: 4, col: 5 }, 2, how)
    else {
        panic!("medic2 did not deploy");
    };
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let h = b.boards.insert(Blackboard::default());
    for present in [true, false] {
        if !present {
            b.finish_grants(card, "supmech_t[flag]");
        }
        assert_eq!(b.run_actions(&check, Some(&h), BUFF, &mut s), present);
        let count = b.card(card).buffs.len();
        assert!(b.run_actions(&add, Some(&h), BUFF, &mut s));
        assert_eq!(b.card(card).buffs.len(), count + usize::from(present));
        assert_eq!(b.card(card).buffs.last().unwrap().source, s.buff);
    }
}

#[test]
fn dhtl_restores_hp_from_dynamic_only_for_a_nonzero_change() {
    let list = node("trap_dhtl_s", "FetchHpToBlackboard", "_isHpRatio");
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let hp = Fp::from(100);
    b.unit_mut(id).hp = hp;
    for (delta, applied) in [(0, false), (-10, true)] {
        let wanted = hp + Fp::from(delta);
        b.write(Some(&board), "dynamic", V::Number(wanted.as_float()));
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), applied);
        assert_eq!(b.unit(id).hp, wanted);
    }
}

#[test]
fn stmpq_board_effect_overrides_even_a_nonempty_default() {
    let list = node(
        "stmpq_tile_effect",
        "CreateEffectToSurroundingTiles",
        "_targetType",
    );
    let (mut b, _, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "effect", V::String(String::new()));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn dhtbgj_hit_rotation_draws_once_only_with_a_target() {
    for key in ["enemy_dhtbgj_damage", "enemy_dhtbgj_damage_2"] {
        let list = node(key, "CreateEffect", "_targetType");
        let (mut b, _, _, mut s) = owner();
        let before = b.random_trivial().drawn;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.random_trivial().drawn - before, 1);
        s.target = None;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.random_trivial().drawn - before, 1);
    }
}

#[test]
fn surfer_accepts_compact_category_flags_but_not_unknown_members() {
    let asset = LEVEL_INPUTS
        .asset_record(crate::stage::AssetKind::Module, "surfer_equip_1_3_p2")
        .unwrap();
    let record: Value = serde_json::from_str(asset).unwrap();
    let actions: Value = serde_json::from_str(record[3][2][11][0].as_str().unwrap()).unwrap();
    let mut options = pick(&actions, "CreateBuffInCircleRange").unwrap()["_targetOptions"].clone();
    let read = |value: &Value| {
        Log::load(|log| {
            let mut o = Field::root(log, Path::new("surfer_equip_1_3_p2"), value).object()?;
            o.serialized();
            crate::parts::target::options::target_options(&mut o)
        })
    };
    assert_eq!(read(&options).unwrap().category, 1);
    options["targetCategory"] = json!("NONE,UNKNOWN");
    assert!(read(&options).is_err());
}

#[test]
fn dupilr_and_dusk_treat_two_empty_targets_differently() {
    let same = node("trap_dupilr_trait[ondead]", "IfTargetEqual", "_target2");
    let equal = node("dusk_token_t", "CheckEntityEquals", "_lhsType");
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&same, None, BUFF, &mut s));
    let p = ObjectPtr::new(&b, id);
    s.modifier = Modifier::heal(Fp::from(1), Some(p), p);
    assert!(b.run_actions(&same, None, BUFF, &mut s));
    assert!(!b.run_actions(&equal, None, BUFF, &mut s));
    s.target = s.source;
    assert!(b.run_actions(&equal, None, BUFF, &mut s));
    s.source = None;
    s.target = None;
    assert!(b.run_actions(&equal, None, BUFF, &mut s));
}

#[test]
fn muwiz_reads_live_hp_and_gravel_consumes_one_interval() {
    let from = node(
        "enemy_muwiz_t[shield]",
        "AssignAttributeAsDynamicVarToBB",
        "_attributeType",
    );
    let decay = load(json!([row("shield_atten", "ModifyDynamicVar")])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    let hp = b.unit(id).max_hp();
    assert!(b.run_actions(&from, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("dynamic"), Some(hp.as_float()));
    b.write(h, "hp_ratio", V::Number(0.25));
    assert!(b.run_actions(&from, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("dynamic"), Some(hp.as_float() * 0.25));
    let own = s.buff.unwrap();
    b.unit_mut(id).buffs.restart_timer(own.uid, Fp::from(2));
    b.write(h, "dynamic", V::Number(10.));
    assert!(!b.run_actions(&decay, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("dynamic"), Some(10));
    b.write(h, "dynamic_spd", V::Number(3.));
    for value in [4, 0] {
        assert!(b.run_actions(&decay, h, BUFF, &mut s));
        assert_eq!(b.board(h).int("dynamic"), Some(value));
    }
}

#[test]
fn amgoat_draws_only_with_both_limits_even_if_equal() {
    let set = node("amgoat_t_2", "RandomSetter", "_convertToInt");
    let (mut b, _, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "sp_min", V::Number(7.));
    let mut reference = b.clone();
    assert!(!b.run_actions(&set, h, BUFF, &mut s));
    for hi in [16, 7] {
        b.write(h, "sp_max", V::Number(hi as f32));
        let expected = reference.random_imp().range_fp(Fp::from(7), Fp::from(hi));
        assert!(b.run_actions(&set, h, BUFF, &mut s));
        assert_eq!(b.board(h).number("sp"), Some(expected.as_float()));
    }
    let integer = node("chen3_t2[timer]", "RandomSetter", "_convertToInt");
    for key in ["heal_atk_scale_min", "heal_atk_scale_max"] {
        b.write(h, key, V::Number(2.75));
    }
    assert!(b.run_actions(&integer, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("heal_atk_scale"), Some(2.));
    reference
        .random_imp()
        .range_fp(Fp::from_float(2.75), Fp::from_float(2.75));
    assert_eq!(b.random_imp().next(), reference.random_imp().next());
}

#[test]
fn gravel_attenuation_reads_the_buff_not_the_event_and_replaces_all_terms() {
    let list = node(
        "def_atten",
        "RemainingRatioToAttributeModifier",
        "_formulaType",
    );
    let (mut b, id, _, mut s) = owner();
    let own = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "def_atten".into(),
                lifetime: Some(Fp::from(10)),
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
    s.buff = Some(own);
    let h = b.unit(id).buffs.board(own.uid).unwrap().clone();
    let event = b.boards.insert(Blackboard::default());
    b.write(Some(&event), "def", V::Number(2.));
    assert!(!b.run_actions(&list, Some(&event), BUFF, &mut s));
    b.write(Some(&h), "def", V::Number(0.5));
    b.update_terms(own, Attribute::Def, |terms| terms.addition = Fp::from(7));
    for (by, scale) in [(5., 0.25), (2.5, 0.125)] {
        b.unit_mut(id).buffs.count_down(own.uid, Fp::from_float(by));
        assert!(b.run_actions(&list, Some(&event), BUFF, &mut s));
        assert_eq!(
            b.unit(id).buffs.terms(own.uid, Attribute::Def),
            Some(&Terms {
                multiplier: Fp::from_float(scale),
                ..Default::default()
            })
        );
    }
    let mut raw = row("huang_s_3", "RemainingRatioToAttributeModifier");
    raw["_endTime"] = json!(2.);
    b.write(Some(&h), "atk", V::Number(1.));
    for (inverted, want) in [(false, 0.0625), (true, 0.9375)] {
        raw["_isInversed"] = json!(inverted);
        let list = load(json!([raw])).unwrap();
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(
            b.unit(id)
                .buffs
                .terms(own.uid, Attribute::Atk)
                .unwrap()
                .multiplier,
            Fp::from_float(want)
        );
    }
    b.unit_mut(id).buffs.count_down(own.uid, Fp::from(2));
    let list = node("huang_s_3", "RemainingRatioToAttributeModifier", "_endTime");
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(
        b.unit(id)
            .buffs
            .terms(own.uid, Attribute::Atk)
            .unwrap()
            .multiplier,
        Fp::from(1)
    );
}

#[test]
fn nhapos_last_finish_bypasses_the_cap_and_empty_scheduler_fails() {
    let key = "enemy_nhapos_t[born]";
    let set = node(key, "AttributeModifierWithLevelProgress", "_attributeType");
    let check = node(key, "CheckCurrentLevelProgressRatio", "_condType");
    let (mut b, id, _, mut s) = owner();
    let own = attach(&mut b, id, id);
    s.buff = Some(own);
    let h = b.boards.insert(Blackboard::default());
    let sid = b.current_sid();
    b.scheduler_mut(sid).total = 0;
    assert!(!b.run_actions(&set, Some(&h), BUFF, &mut s));
    b.scheduler_mut(sid).total = 10;
    for (count, ratio) in [(0, 0.1), (9, 0.8), (10, 1.)] {
        b.scheduler_mut(sid).counts.finished = count;
        assert!(b.run_actions(&set, Some(&h), BUFF, &mut s));
        let terms = b
            .unit(id)
            .buffs
            .terms(own.uid, Attribute::Atk)
            .copied()
            .unwrap_or_default();
        assert_eq!(terms.multiplier, Fp::from_float(ratio - 1.));
        assert_eq!(b.run_actions(&check, Some(&h), BUFF, &mut s), count == 10);
    }
    b.scheduler_mut(sid).counts.finished = 5;
    let mut before = b.clone();
    b.write(Some(&h), "add_weapon_effect", V::Number(0.5));
    assert!(b.run_actions(&check, Some(&h), BUFF, &mut s));
    b.remove_board_key(&h, "add_weapon_effect");
    assert!(b.run_actions(&check, Some(&h), BUFF, &mut s));
    assert!(!before.run_actions(&check, Some(&h), BUFF, &mut s));
    b.scheduler_mut(sid).counts.finished = 4;
    assert!(!b.run_actions(&check, Some(&h), BUFF, &mut s));
}

#[test]
fn weak_block_defaults_respect_previous_entries_and_string_priority() {
    let key = "act54side_common[weak_block_handler]";
    let name = "EnsureBlackboardDefaultValue";
    let list = node(key, name, "_defaultSettings");
    let (mut b, _, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "immune_scale", V::Number(0.7));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("immune_scale"), Some(0.));
    let mut raw = row(key, name);
    raw["_defaultSettings"][0]["overrideIfExists"] = json!(false);
    raw["_defaultSettings"][0]["valStr"] = json!("first");
    let list = load(json!([raw])).unwrap();
    b.write(h, "immune_scale", V::Number(0.7));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("immune_scale"), Some(0.7));
    b.remove_board_key(&board, "immune_scale");
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).text("immune_scale"), Some("first"));
}

pub(super) fn with_skill() -> (Battle, InstanceId, Snapshot) {
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_284_spot".into(),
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
            stamp: (1_f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 2, col: 2 },
            direction: 1,
        }],
    };
    let mut run = Run::load(&DATA, "main_00-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    let mut s = b.snapshot();
    s.ability = Some(b.main_skill(id));
    let ptr = AbilityPtr::new(&b, s.ability.as_ref().unwrap());
    s.buff = Some(charges(&mut b, id, &ptr));
    (b, id, s)
}

fn charges(b: &mut Battle, id: InstanceId, ptr: &AbilityPtr) -> crate::engine::BuffId {
    let data = BuffData::from(Buff {
        key: "charges".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    b.create_buff(
        (id, Some(id)),
        &data.into(),
        Blackboard::default(),
        Some(ptr),
        None,
    )
    .unwrap()
}

#[test]
fn prtrop_retimes_the_named_ability_from_its_own_board() {
    let list = node(
        "prtrop_m0_s1[cooldown]",
        "ModifyAbilityAttackTime",
        "_value",
    );
    let (mut b, id, _, mut s) = owner();
    let a = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let event = b.boards.insert(Blackboard::default());
    b.write(Some(&event), "skill_time", V::Number(9.));
    assert!(!b.run_actions(&list, Some(&event), BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "Building".into();
    b.assign_ability_board(&a, "skill_time", V::Number(6.));
    b.change_cooldown(&a, Fp::from(4), true, false);
    b.ability_mut(&a).cooldown.update(Fp::from(1));
    assert!(b.run_actions(&list, Some(&event), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(6));
    assert_eq!(b.ability(&a).cooldown.remaining, Fp::from_float(4.5));
}

#[test]
fn marcil_chant_uses_the_buff_ability_not_the_snapshot() {
    let list = node("marcil_3_extra_chant", "ModifyAbilityAttackTime", "_bbKey");
    let (mut b, id, mut s) = with_skill();
    let skill = s.ability.clone().unwrap();
    let period = b.ability(&skill).cooldown.period;
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.ability(&skill).cooldown.period, period);
    let a = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let ptr = AbilityPtr::new(&b, &a);
    b.remove_buff(s.buff.take().unwrap());
    s.buff = Some(charges(&mut b, id, &ptr));
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(99));
    s.buff = None;
    s.ability = Some(a.clone());
    b.change_cooldown(&a, Fp::from(1), true, false);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.ability(&a).cooldown.period, Fp::from(1));
}

#[test]
fn takila_checks_whole_charges_and_updates_the_buff_ability() {
    let key = "takila_s_2_enhance_judge";
    let gate = node(key, "CompareCharSkillAvailableCnt", "_condType");
    let start = &template(key)["eventToActions"]["ON_BUFF_START"][0];
    let modify = checked_node(start["_succeedNodes"][1].clone(), "_isUpdateSelector");
    let ordinary = load(start["_failNodes"].clone()).unwrap();
    let (mut b, id, mut s) = with_skill();
    let a = s.ability.take().unwrap();
    let dest = b.ability(&a).board.clone();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.skill_mut(id).config.cost = 20;
    b.unit_mut(id).sp.max = 50;
    for (sp, expected) in [(39.9, false), (40., true)] {
        b.unit_mut(id).sp.set(Fp::from_float(sp));
        assert_eq!(b.run_actions(&gate, h, BUFF, &mut s), expected);
    }
    b.write(h, "duration", V::Number(12.));
    b.write(h, "enhance_duration", V::Number(30.));
    assert!(b.run_actions(&ordinary, h, BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).int("duration_plus"), Some(12));
    assert!(b.run_actions(&modify, h, BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).int("duration_plus"), Some(30));
    b.remove_board_key(&board, "enhance_duration");
    assert!(b.run_actions(&modify, h, BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).int("duration_plus"), Some(0));
    s.buff = None;
    assert!(!b.run_actions(&modify, h, BUFF, &mut s));
}

#[test]
fn snapshot_selector_refresh_reads_the_new_count_from_the_chosen_board() {
    let (mut b, id, mut s) = values::with_skill();
    let attack = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let selector = b.mode_selector(id).unwrap();
    b.ability_mut(&attack).selector = Some(selector.clone());
    let dest = b.ability(&attack).board.clone();
    let buff = b.unit(id).buffs.board(s.buff.unwrap().uid).unwrap().clone();
    let mut raw = row("takila_s_2_enhance_judge", "ModifyAbilityBlackboard");
    raw["_blackboardKeys"] = json!("max_target");
    raw["_fromBlackboardKeys"] = json!("count");
    raw["_useSnapshotAbility"] = json!(true);
    raw["_fromBuffBlackboard"] = json!(true);
    raw["_buffKey"] = json!("charges");
    b.write(Some(&buff), "count", V::Number(2.));
    b.write(Some(&dest), "count", V::Number(3.));
    s.ability = None;
    let copy = load(json!([raw])).unwrap();
    assert!(!b.run_actions(&copy, None, BUFF, &mut s));
    s.ability = Some(attack);
    assert!(b.run_actions(&copy, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).int("max_target"), Some(2));
    assert_eq!(b.selector(&selector).given.most, 1);
    raw["_isUpdateSelector"] = json!(true);
    for (ability, expected) in [(false, 2), (true, 3)] {
        raw["fromAbilityBlackBoard"] = json!(ability);
        let copy = load(json!([raw])).unwrap();
        assert!(b.run_actions(&copy, None, BUFF, &mut s));
        assert_eq!(b.selector(&selector).given.most, expected);
    }
}
