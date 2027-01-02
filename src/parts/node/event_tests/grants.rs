use super::*;
use crate::engine::{BuffEvent, action::FROM_PROJECTILE};

#[test]
fn yukari_can_give_levitate_from_a_shot_without_a_parent_buff() {
    use crate::{
        engine::projectile::{Launch, Origin},
        entity::{Aim, ProjectileEvent},
        stage::prefab::shipped::Shipped,
    };
    let data = Shipped::open()
        .projectile("projectile_chr_yukari_s1_final")
        .unwrap();
    let loaded = templates(&["empty"], &Blackboard::default()).unwrap();
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    s.source = Some(id);
    let to = moving_enemy(&mut b);
    let attack = b.unit(id).modes[b.unit(id).mode].attack.clone().unwrap();
    let p = b
        .launch(Launch {
            data: &data,
            from: Origin::Unit(id, attack),
            start: Aim::Tile(b.grid(id)),
            target: Aim::Unit(ObjectPtr::new(&b, to)),
        })
        .unwrap();
    let payload = &b.shot(p).payload;
    let list = payload.actions[ProjectileEvent::HitObject as usize].clone();
    let h = payload.board.clone();
    b.write(Some(&h), "levitate", V::Number(1.));
    s.projectile = Some(p);
    s.buff = None;
    s.target = None;
    assert_eq!(
        b.run_node(&list, 2, true, Some(&h), FROM_PROJECTILE, &mut s),
        Some(false)
    );
    s.target = Some(to);
    assert_eq!(
        b.run_node(&list, 2, true, Some(&h), FROM_PROJECTILE, &mut s),
        Some(true)
    );
    assert_eq!(
        b.enabled_buffs(to, "yukari_s_2[levitate]", By::Only(Some(id)))
            .count(),
        1
    );
    let mut bad = row("dcttur_phase_commit", "CreateBuffAllowAll");
    bad["_hookEffectKeyFromSourceProjectile"] = json!(true);
    assert!(
        load(json!([bad]))
            .unwrap_err()
            .to_string()
            .contains("_hookEffectKeyFromSourceProjectile")
    );
}

#[test]
fn r4_a1_humus_uses_both_indexed_peak_effects_and_rejects_unknown_ones() {
    // 31B21B0: each peak supplies its own effect through the parent board.
    let (mut b, id, _) = w3_r3::deployed("char_491_humus", 1, 3);
    let cost = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(cost);
    assert!(b.op_trig_skill(id, false, false));
    for _ in 0..15 {
        b.on_tick(|_, _| {});
    }
    for key in ["humus_buff_01", "humus_buff_02"] {
        assert!(b.unit(id).buffs.effects.contains_key(key), "{key}");
    }
    let mut board = Blackboard::default();
    board.put("effect", V::String("not_indexed".into()));
    let error = templates(&["peak_performance", "empty"], &board)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("blackboard[effect]") && error.contains("effects/index.json"),
        "{error}"
    );
}

#[test]
fn r4_a1_humus_caps_new_stacks_at_block_capacity_and_finishes_at_zero() {
    use crate::engine::{Attribute, Buff, BuffData};
    use crate::entity::OverrideType;
    use std::sync::Arc;
    let key = "humus_trait[heal_fake]";
    let check = load(json!([row(key, "SetStackCountViaBlockNum")])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let mut data = BuffData::from(Buff {
        key: key.into(),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    });
    data.alone = false;
    data.limits.kind = OverrideType::Stack;
    data.limits.most = -1;
    let data = Arc::new(data);
    let add =
        |b: &mut Battle| b.create_buff((id, Some(id)), &data, Blackboard::default(), None, None);
    let buff = add(&mut b).unwrap();
    s.target = Some(id);
    s.buff = Some(buff);
    for capacity in [0, 1, 2] {
        let mut b = b.clone();
        b.unit_mut(id)
            .overwrite(Attribute::BlockCnt, Fp::from(capacity));
        assert!(b.run_actions(&check, None, BUFF, &mut s));
        if capacity == 0 {
            assert!(b.unit(id).buffs.is_marked(buff.uid));
        } else {
            add(&mut b);
            add(&mut b);
            assert_eq!(b.stack_of(id, key, By::Anyone, false), capacity);
        }
    }
}

#[test]
fn ltniak_gives_the_last_registered_operator_the_first_hit() {
    use crate::trace::Event;
    let key = "enemy_ltniak[AOE_dmg_s2]";
    let hit = "enemy_ltniak[magic_dmg_s2]";
    let loaded = templates(&[key, hit, "empty"], &Blackboard::default()).unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffStart].clone();
    let (mut b, first, last) = edited_neighbours(|run| run.templates.extend(loaded));
    // The second operator is still in its birth animation at frame 700.
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
    let enemy = moving_enemy(&mut b);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, enemy, enemy));
    let h = b.boards.insert(Blackboard::default());
    let order = |b: &mut Battle| {
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s.clone()));
        b.trace()
            .unwrap()
            .iter()
            .filter_map(|row| match &row.event {
                Event::BuffNew { uid, key, .. } if key == hit => Some(*uid),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        order(&mut b.clone()),
        [b.instance_uid(last), b.instance_uid(first)]
    );
    b.unregister_unit(first);
    let join: crate::engine::Listener = std::sync::Arc::new(move |b, _| b.register_unit(first));
    b.unit_mut(last)
        .events
        .listen(crate::engine::UnitEvent::BuffStart, false, &join);
    assert_eq!(order(&mut b), [b.instance_uid(last)]);
    assert_eq!(b.tables().all().last(), Some(&first));
}

#[test]
fn nasti_shield_uses_the_buff_sources_live_host() {
    use crate::engine::{Buff, ability::Channel};
    use crate::entity::AbilityPtr;
    let key = "nasti_nstchr_m2[update_shield]";
    let core = "nasti_nstchr_m2[shield_core]";
    let loaded = templates(&[key, core, "empty"], &Blackboard::default()).unwrap();
    let grant = loaded[key].lists[&BuffEvent::BuffStart].clone();
    let (mut b, host, owner) = edited_neighbours(|run| run.templates.extend(loaded));
    let source = moving_enemy(&mut b);
    b.enemy_mut(source).host_uid = b.instance_uid(host);
    let ability = b.channel(host, Channel::Attack).unwrap();
    let parent = Buff {
        key: "parent".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let mut s = b.snapshot();
    s.ability = b.channel(owner, Channel::Attack);
    s.buff = b.create_buff(
        (owner, Some(source)),
        &std::sync::Arc::new(parent.into()),
        Blackboard::default(),
        Some(&AbilityPtr::new(&b, &ability)),
        None,
    );
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "probe", V::Number(3.));
    for summoned in [false, true] {
        b.enemy_mut(source).options.summon = summoned;
        assert_eq!(
            grant.node(2).execute(&mut b, Some(&board), BUFF, &mut s),
            summoned
        );
        assert_eq!(
            b.enabled_buffs(owner, core, By::Anyone).count(),
            usize::from(summoned)
        );
    }
    let child = b
        .enabled_buffs(owner, core, By::Only(Some(host)))
        .next()
        .unwrap();
    assert_eq!(b.buff_ability(child).unwrap().lock(&b), Some(&ability));
    b.write(Some(&board), "probe", V::Number(5.));
    let copy = b.board(b.unit(owner).buffs.board(child.uid));
    assert_eq!(copy.number("probe"), Some(3.));
    assert_eq!(copy.number("interval"), Some(999999.));
}

#[test]
fn host_nodes_follow_the_summoned_source_and_copy_the_board() {
    let key = "nasti_nstbld_m3[host_mark]";
    let loaded = templates(&[key, "empty"], &Blackboard::default()).unwrap();
    let grant = loaded[key].lists[&BuffEvent::BuffStart].clone();
    let shield = node(
        "catsld_t_1[core]",
        "AssignHostAttributeToBB",
        "_attributeType",
    );
    let hp = node(
        "enemy_ubbplwq[craze]",
        "AssignHostAttributeToBB",
        "_targetType",
    );
    let (mut b, host, other) = edited_neighbours(|run| run.templates.extend(loaded));
    let child = moving_enemy(&mut b);
    b.enemy_mut(child).host_uid = b.instance_uid(host);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, other, child));
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "max_shield_ratio", V::Number(0.5));
    for summoned in [false, true] {
        b.enemy_mut(child).options.summon = summoned;
        assert_eq!(b.run_actions(&shield, h, BUFF, &mut s), summoned);
        assert_eq!(b.run_actions(&grant, h, BUFF, &mut s), summoned);
        assert_eq!(
            b.board(h).number("max_shield_amount"),
            summoned.then(|| b.unit(host).max_hp().as_float() * 0.5)
        );
    }
    let mark = b
        .enabled_buffs(host, "nasti_nstbld[m3_exist]", By::Only(Some(child)))
        .next()
        .unwrap();
    b.write(h, "max_shield_ratio", V::Number(1.));
    let copy = b.unit(host).buffs.board(mark.uid);
    assert_eq!(b.board(copy).number("max_shield_ratio"), Some(0.5));
    s.buff = Some(attach(&mut b, child, other));
    b.unit_mut(host).hp = Fp::from(17);
    assert!(!b.run_actions(&hp, None, BUFF, &mut s));
    assert!(b.run_actions(&hp, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("hp"), Some(17.));
}

#[test]
fn supctl_delivers_only_to_allies_in_the_sources_layer() {
    let key = "supctl_t_2[trigger]";
    let mut board = Blackboard::default();
    board.put("buff_duration", V::Number(3.));
    let loaded = templates(&[key, "empty"], &board).unwrap();
    let list = loaded[key].lists[&BuffEvent::OwnerPostBorn].clone();
    let (mut base, from, to) = edited_neighbours(|run| run.templates.extend(loaded));
    let enemy = moving_enemy(&mut base);
    let mut s = base.snapshot();
    let h = base.boards.insert(board);
    assert!(!base.run_actions(&list, Some(&h), BUFF, &mut s));
    s.buff = Some(attach(&mut base, from, to));
    for same in [false, true] {
        let mut b = base.clone();
        if !same {
            b.unit_mut(to).map_layer = crate::engine::PlayerSide::SideB;
        }
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        let given = |id| {
            b.enabled_buffs(id, "supctl_t_2[buff]", By::Only(Some(from)))
                .count()
        };
        assert_eq!(given(to), usize::from(same));
        assert_eq!(given(enemy), 0);
    }
    let mut bad = row(key, "CreateBuffToUnitInCurrentMapLayer");
    bad["_targetOptions"]["targetSide"] = json!("INVALID");
    assert!(
        load(json!([bad]))
            .unwrap_err()
            .to_string()
            .contains("targetSide")
    );
}

#[test]
fn cjgtow_picks_the_branch_phase_even_if_the_index_misses() {
    use crate::{
        engine::{BattleEvent, Listener},
        entity::cursor::{At, Slot},
        stage::schedule::{Fragment, read_action},
    };
    use std::sync::{Arc, Mutex};
    let file = Path::new("data/gamedata/levels/activities/act40side/level_act40side_ex03.json");
    let log = Log::default();
    let level = log.json(file).unwrap();
    let key = level["predefines"]["tokenInsts"][1]["overrideSkillBlackboard"][0]["valueStr"]
        .as_str()
        .unwrap();
    let phase = &level["branches"][key]["phases"][0];
    let action = read_action(Field::root(&log, file, &phase["actions"][0])).unwrap();
    let index = action.route_index as usize;
    let (mut b, _, _) = edited_neighbours(|run| {
        let route = run.stage.routes.level.iter().flatten().next().unwrap();
        run.stage.routes.extra = vec![Some(route.clone()); index + 1];
        run.stage.branches.insert(
            key.into(),
            vec![Fragment {
                pre_delay: 0.,
                actions: vec![action],
            }],
        );
    });
    let show = node(
        "trap_cjgtow_show_cursor",
        "ShowRoutePreviewCursor",
        "_showType",
    );
    let mut unknown = Blackboard::default();
    unknown.put("effect", V::String("missing_preview_effect".into()));
    let refused = templates(&["trap_cjgtow_show_cursor"], &unknown)
        .unwrap_err()
        .to_string();
    assert!(
        refused.contains("_overridePreviewEffect") && refused.contains("missing_preview_effect")
    );
    let expected = b.stage().routes.extra[index].clone().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let events = seen.clone();
    let listen: Listener = Arc::new(move |b, (id, _)| {
        let at = At {
            id: id.unwrap(),
            slot: Slot::Main,
        };
        events.lock().unwrap().push(b.cursor(at).route.clone());
    });
    b.events.listen(BattleEvent::PreviewCreated, false, &listen);
    let mut s = b.snapshot();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "branch_id", V::String(key.into()));
    b.write(Some(&h), "action_index", V::Number(1.));
    assert!(!b.run_actions(&show, Some(&h), BUFF, &mut s));
    assert!(!b.scheduler(b.current_sid()).branch_ready(key, false));
    b.remove_board_key(&h, "action_index");
    assert!(b.run_actions(&show, Some(&h), BUFF, &mut s));
    assert_eq!(*seen.lock().unwrap(), [expected]);
}
