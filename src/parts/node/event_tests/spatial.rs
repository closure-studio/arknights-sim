use super::*;

#[test]
fn r4_a1_chestnut_forces_only_a_character_back_to_its_direction() {
    let key = "chnut_s_2[switch_mode]";
    let name = "ForceCharacterFaceDefaultDirection";
    let force = node(key, name, "_force");
    let mut raw = row(key, name);
    raw["_force"] = json!(false);
    let soft = load(json!([raw])).unwrap();
    let (mut b, _, id, mut s) = owner();
    b.set_direction(id, 1);
    b.unit_mut(id).fixed = true;
    b.unit_mut(id).face_to = (-1., 0.);
    assert!(b.run_actions(&soft, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (-1., 0.));
    assert!(b.run_actions(&force, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (1., 0.));
    s.target = Some(moving_enemy(&mut b));
    assert!(!b.run_actions(&force, None, BUFF, &mut s));
    s.target = None;
    assert!(!b.run_actions(&force, None, BUFF, &mut s));
}

#[test]
fn mcreep_uses_the_registered_root_in_the_targets_live_tiles() {
    let ask = node(
        "mcreep_t[get_heal]",
        "CheckUnitRootTileInTargetAttackRange",
        "_ownerType",
    );
    let (mut b, _, target, mut s) = owner();
    let source = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, target, source));
    let tiles = b.attack_range_tiles(target, false);
    let outside = b.all_tiles().find(|at| !tiles.contains(at)).unwrap();
    b.set_position(source, outside.center());
    for (root, want) in [
        (Some(tiles[0]), true),
        (Some(outside), false),
        (None, false),
    ] {
        b.enemy_mut(source).registered = root;
        assert_eq!(b.run_actions(&ask, None, BUFF, &mut s), want);
    }
}

#[test]
fn uasnip_checks_other_units_at_the_exact_board_radius() {
    let listener = template("uasnip_t[power_listener]");
    let pair =
        &listener["eventToActions"]["ON_BUFF_TRIGGER"][0]["_succeedNodes"][1]["_conditionsNode"];
    let ask = checked_node(pair[0].clone(), "_targetSide");
    let marked = checked_node(pair[1].clone(), "_checkContainsBuff");
    let (mut b, _, other, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    assert!(b.run_actions(&ask, h, BUFF, &mut s));
    for (radius, want) in [(0.99, false), (1., true)] {
        b.write(h, "radius_2", V::Number(radius));
        assert_eq!(b.run_actions(&ask, h, BUFF, &mut s), want);
    }
    b.switch_side(other, crate::entity::BattleSide::Neutral);
    assert!(!b.run_actions(&ask, h, BUFF, &mut s));
    assert!(!b.run_actions(&marked, h, BUFF, &mut s));
    b.add_buff(
        other,
        None,
        crate::engine::Buff {
            key: "enemy_mcreep_self_mark".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert!(b.run_actions(&marked, h, BUFF, &mut s));
}

#[test]
fn uacann_empty_requires_the_previous_action_to_succeed() {
    let empty = load(json!([row("uacann_ma[emit_projectile]", "Empty")])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let from = crate::engine::action::FROM_PROJECTILE;
    assert_eq!(b.run_node(&empty, 0, true, None, from, &mut s), Some(true));
    assert_eq!(b.run_node(&empty, 0, false, None, from, &mut s), None);
}

#[test]
fn stormcoord_compares_start_with_final_target_and_tjgly_writes_row_first() {
    let key = "enemy_stormcoord[lock_hp]";
    node(key, "AssignGridPositionToBlackboard", "_targetType");
    node(key, "FilterByGridManhattanDistance", "_condType");
    let events = &template(key)["eventToActions"];
    let begin = load(events["ON_BUFF_START"].clone()).unwrap();
    let end = load(events["ON_GAME_OVER"].clone()).unwrap();
    let text = node(
        "enemy_tjgly_dive",
        "AssignGridPositionToBlackboard",
        "_useConstLocationKey",
    );
    let (mut b, _, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, id));
    let h = b.boards.insert(Blackboard::default());
    let h = Some(&h);
    b.set_position(id, (5., 2.));
    assert!(b.run_actions(&begin, h, BUFF, &mut s));
    assert!(b.run_actions(&text, h, BUFF, &mut s));
    assert_eq!(b.board(h).text("location"), Some("(2,5)"));
    assert_eq!(b.board(h).int("begin_row"), Some(2));
    s.target = None;
    assert!(!b.run_actions(&end, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("end_col"), None);
    s.target = Some(id);
    for (col, want) in [(6, false), (7, true)] {
        b.set_position(id, (col as f32, 3.));
        assert_eq!(b.run_actions(&end, h, BUFF, &mut s), want);
        assert_eq!(b.board(h).int("end_col"), Some(col));
    }
}

#[test]
fn r4_b1_face_direction_reads_the_selected_face_not_the_body() {
    let up = node("enemy_cliff_blink", "CheckFaceDirection", "_direction");
    let down = node("vulpis_s_3", "CheckFaceDirection", "_target");
    let (mut b, owner, target, mut s) = owner();
    b.set_direction(target, 2);
    b.unit_mut(owner).face_to = (0., -1.);
    for (y, pass) in [(1., true), (0.9, false)] {
        b.unit_mut(target).face_to = (1., y);
        assert_eq!(b.run_actions(&up, None, BUFF, &mut s), pass);
        assert!(b.run_actions(&down, None, BUFF, &mut s));
    }
    s.target = None;
    assert!(!b.run_actions(&up, None, BUFF, &mut s));
}

#[test]
fn horn_reads_body_direction_and_blower_uses_the_last_enemy_move() {
    let horn = node(
        "horn_s_3[overload_switch_effect]",
        "CheckCharacterDefaultDirection",
        "_direction",
    );
    let equal = node("blower_s_character[equal]", "CheckDirection", "_judgeType");
    let opposite = node("blower_s_character[opposite]", "CheckDirection", "_source");
    let vertical = node("blower_s_character[vertical]", "CheckDirection", "_target");
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, other, id));
    b.set_direction(id, 1);
    for (dir, want) in [(0, 2), (1, 0), (3, 1)] {
        b.set_direction(other, dir);
        b.unit_mut(other).face_to = (0., 1.);
        assert_eq!(b.run_actions(&horn, None, BUFF, &mut s), dir == 0);
        for (i, test) in [&equal, &opposite, &vertical].into_iter().enumerate() {
            assert_eq!(b.run_actions(test, None, BUFF, &mut s), i == want);
        }
    }
    let face = node("ling_soul3_face_checker", "CheckDirection", "_judgeType");
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let (x, y) = b.ability_position(id);
    b.enemy_mut(enemy).last_direction = (-1., 0.);
    for dx in [-0.2, 0., 0.2] {
        b.set_position(enemy, (x + dx, y));
        assert_eq!(b.run_actions(&face, None, BUFF, &mut s), dx > 0.);
    }
    b.unit_mut(enemy).direction = 1;
    assert!(b.run_actions(&opposite, None, BUFF, &mut s));
    assert!(!b.run_actions(&equal, None, BUFF, &mut s));
}

#[test]
fn etouch_tests_a_circle_not_a_diamond() {
    let key = "enemy_etouch_summoned[trace]";
    let near = node(key, "CheckDistance", "_radius");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let (x, y) = b.ability_position(id);
    for (dx, want) in [(0.4, true), (0.5, false)] {
        b.set_position(enemy, (x + dx, y + 0.4));
        assert_eq!(b.run_actions(&near, None, BUFF, &mut s), want);
    }
    let mut raw = row(key, "CheckDistance");
    raw["_radiusBbKey"] = json!("distance");
    let scaled = load(json!([raw])).unwrap();
    let h = b.boards.insert(Blackboard::default());
    for radius in [0.7, 0.6] {
        b.write(Some(&h), "distance", V::Number(radius));
        assert_eq!(b.run_actions(&scaled, Some(&h), BUFF, &mut s), radius > 0.6);
    }
    raw["_checkCertainPosition"] = json!(true);
    assert!(
        load(json!([raw]))
            .unwrap_err()
            .to_string()
            .contains("_checkCertainPosition")
    );
}

#[test]
fn lumen_compares_the_ability_object_not_its_alias() {
    let key = "lumen_s_3[ammo]";
    let object = node(key, "FilterAbilityName", "_abilityName");
    let mut raw = row(key, "FilterAbilityName");
    raw["_useSearchName"] = json!(true);
    let alias = load(json!([raw])).unwrap();
    let (mut b, _, mut s) = values::with_skill();
    let meta = std::sync::Arc::make_mut(&mut b.ability_mut(s.ability.as_ref().unwrap()).meta);
    meta.object_name = "Special".into();
    meta.name = "special".into();
    assert!(b.run_actions(&object, None, BUFF, &mut s));
    assert!(!b.run_actions(&alias, None, BUFF, &mut s));
    s.ability = None;
    assert!(!b.run_actions(&object, None, BUFF, &mut s));
}

#[test]
fn odda_requires_exact_sp_type_and_vvana_counts_only_this_deployment() {
    let sp = node("odda_s1_fx_ctrl", "FilterByTargetSPType", "_spType");
    let local = node("vvana_s_3[check]", "FilterSkillTriggerdCnt", "_compareType");
    let all = node("almond_t_1", "FilterSkillTriggerdCnt", "_useCurTriggerCnt");
    let (mut b, id, mut s) = values::with_skill();
    for (kind, want) in [(2, true), (3, false)] {
        b.unit_mut(id).sp.kinds = kind;
        assert_eq!(b.run_actions(&sp, None, BUFF, &mut s), want);
    }
    assert!(!b.run_actions(&all, None, BUFF, &mut s));
    b.cast_succeeds(id);
    assert!(b.run_actions(&local, None, BUFF, &mut s));
    b.skill_mut(id).state.count = 0;
    assert!(!b.run_actions(&local, None, BUFF, &mut s));
    assert!(b.run_actions(&all, None, BUFF, &mut s));
    b.character_mut(id).skill = None;
    assert!(b.run_actions(&local, None, BUFF, &mut s));
}

#[test]
fn fortress_requires_a_unit_but_dhtbgj_requires_an_enemy() {
    let mesh = node(
        "multi_fortress_p[mesh]",
        "ChangeAnimatorMeshRenderer",
        "_rendererIndex",
    );
    let hide = node("enemy_dhtbgj_passive", "DisableEnemyHud", "_target");
    let (mut b, id, _, mut s) = owner();
    let mode = b.unit(id).mode;
    assert!(b.run_actions(&mesh, None, BUFF, &mut s));
    assert_eq!(b.unit(id).mode, mode);
    assert!(!b.run_actions(&hide, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&mesh, None, BUFF, &mut s));
    let e = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, e, id));
    for _ in 0..2 {
        assert!(b.run_actions(&hide, None, BUFF, &mut s));
    }
}

#[test]
fn dupilr_uses_the_shot_position_before_the_modifier_and_event_sources() {
    use crate::{
        engine::{
            HitRangeProvider,
            projectile::{Launch, Origin},
        },
        entity::Aim,
        stage::{GridPosition, prefab::shipped::Shipped},
    };
    #[derive(Debug)]
    struct Only(GridPosition);
    impl HitRangeProvider for Only {
        fn reaches(
            &self,
            _: &Battle,
            _: InstanceId,
            source: Option<InstanceId>,
            from: GridPosition,
        ) -> bool {
            assert_eq!(source, None);
            self.0 == from
        }
    }
    let name = "CheckSourceInHitRange";
    let gate = node("trap_dupilr_trait", name, "_targetType");
    let (mut b, id, other, mut s) = owner();
    let origin = b.grid(id);
    b.limit_hits(other, "test".into(), std::sync::Arc::new(Only(origin)));
    assert!(b.run_actions(&gate, None, BUFF, &mut s));
    let target = ObjectPtr::new(&b, other);
    s.modifier = Modifier::heal(Fp::from(1), None, target);
    assert!(b.run_actions(&gate, None, BUFF, &mut s));
    s.modifier = Modifier::heal(Fp::from(1), Some(target), target);
    assert!(!b.run_actions(&gate, None, BUFF, &mut s));
    let attack = b.unit(id).modes[b.unit(id).mode].attack.clone().unwrap();
    let data = Shipped::open().projectile("projectile_arrow").unwrap();
    let p = b
        .launch(Launch {
            data: &data,
            from: Origin::Unit(id, attack),
            start: Aim::Tile(origin),
            target: Aim::Unit(target),
        })
        .unwrap();
    s.projectile = Some(p);
    assert!(b.run_actions(&gate, None, BUFF, &mut s));
    b.shot_mut(p).source_at = b.grid(other).center();
    assert!(!b.run_actions(&gate, None, BUFF, &mut s));
    let mut raw = row("trap_dupilr_trait", name);
    raw["_includeSourceContext"] = json!(true);
    raw["_sourceType"] = json!("SOURCE");
    raw["_purposeMask"] = json!("DAMAGE");
    let with_ctx = load(json!([raw.clone()])).unwrap();
    #[derive(Debug)]
    struct NeedsSource(InstanceId);
    impl HitRangeProvider for NeedsSource {
        fn reaches(
            &self,
            _: &Battle,
            _: InstanceId,
            source: Option<InstanceId>,
            _: GridPosition,
        ) -> bool {
            source == Some(self.0)
        }
    }
    b.unit_mut(other).hit_ranges.clear();
    b.limit_hits(other, "src".into(), std::sync::Arc::new(NeedsSource(id)));
    assert!(!b.run_actions(&gate, None, BUFF, &mut s));
    assert!(b.run_actions(&with_ctx, None, BUFF, &mut s));
    s.source = None;
    assert!(!b.run_actions(&with_ctx, None, BUFF, &mut s));
    raw["_purposeMask"] = json!("HEAL");
    assert!(
        load(json!([raw]))
            .unwrap_err()
            .to_string()
            .contains("_purposeMask")
    );
}

#[test]
fn mhkryk_uses_the_face_sign_and_flash_offsets_the_attackers_column() {
    let name = "CheckIfSourceGridPosFaceTargetGridPos";
    let events = &template("enemy_mhkryk_weakness")["eventToActions"];
    let front = checked_node(events["ON_TAKE_DAMAGE"][0].clone(), "_faceType");
    let back = checked_node(events["ON_APPLIED_MODIFIER"][1].clone(), "_faceIfSameCol");
    let flash = node("trap_mhflsb_flash", name, "_faceIfSameCol");
    let (mut b, id, _, mut s) = owner();
    let e = moving_enemy(&mut b);
    let (x, y) = b.grid(id).center();
    s.buff = Some(attach(&mut b, e, id));
    s.modifier = Modifier::heal(
        Fp::from(1),
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, e),
    );
    b.unit_mut(e).direction = 3;
    b.face_to(e, (1., 0.), true, false);
    for (dx, want) in [(-1., true), (0., false), (1., false)] {
        b.set_position(e, (x + dx, y + 1.));
        assert_eq!(b.run_actions(&front, None, BUFF, &mut s), want);
        assert_eq!(b.run_actions(&back, None, BUFF, &mut s), !want);
    }
    for (dir, want) in [((1., 0.), true), ((0., 1.), false)] {
        b.face_to(id, dir, true, false);
        assert_eq!(b.run_actions(&flash, None, BUFF, &mut s), want);
    }
    b.face_to(e, (-1., 0.), true, false);
    assert!(b.run_actions(&front, None, BUFF, &mut s));
}

#[test]
fn brownb_rechecks_triggerable_without_consuming_the_second_charge() {
    use crate::{engine::BuffEvent, stage::prefab::shipped::inline_buff};
    let key = "brownb_s_2";
    let data = inline_buff("skill/skchr_brownb_2", "ActiveBuffAbility", key);
    let mut bb = Blackboard::default();
    bb.put("duration", V::Number(10.));
    bb.put("trig_cnt", V::Number(2.));
    let loaded = templates(&[key], &bb).unwrap();
    let list = loaded[key].lists[&BuffEvent::OutputModifier].clone();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    s.buff = b.create_buff((id, Some(id)), &data, data.join(&bb), None, None);
    for want in [true, false] {
        assert_eq!(b.run_node(&list, 0, true, None, BUFF, &mut s), Some(true));
        for _ in 0..2 {
            assert_eq!(b.run_node(&list, 1, true, None, BUFF, &mut s), Some(want));
        }
    }
}
