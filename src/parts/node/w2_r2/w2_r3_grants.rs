use super::*;
use crate::engine::By;

fn mark(b: &mut Battle, to: Id, from: Id, key: &str) -> BuffId {
    b.add_buff(
        to,
        Some(from),
        Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap()
}

#[test]
fn mortis_checks_time_on_the_snapshot_or_first_enabled_buff() {
    let (key, e) = ("mortis_standin[switch]", Event::BuffTrigger);
    let loaded = read(key, e, &[], |l| only(l, 1)).unwrap();
    let check = loaded[key].lists[&e].node(0);
    let (mut b, id, other) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    let board = b.boards.insert(Blackboard::default());
    assert!(!check.execute(&mut b, Some(&board), BUFF, &mut s));
    let make = |b: &mut Battle, owner, time| {
        b.add_buff(
            owner,
            Some(id),
            Buff {
                key: key.into(),
                lifetime: Some(Fp::from(time)),
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap()
    };
    let buff = make(&mut b, id, 1);
    s.buff = Some(buff);
    assert!(!check.execute(&mut b, Some(&board), BUFF, &mut s));
    b.write(Some(&board), "revert_remaining_time_delta", V::Number(1.));
    assert!(check.execute(&mut b, Some(&board), BUFF, &mut s));
    b.set_buff_time(buff, Fp::from(2));
    assert!(!check.execute(&mut b, Some(&board), BUFF, &mut s));
    for snapshot in [false, true] {
        let loaded = read(key, e, &[], |l| {
            only(l, 1);
            l[0]["_ownerType"] = json!("TARGET");
            l[0]["_useSnapshotBuff"] = json!(snapshot);
            l[0]["_buffKey"] = json!(key);
        })
        .unwrap();
        let check = loaded[key].lists[&e].node(0);
        s.target = Some(other);
        s.buff = None;
        assert!(check.execute(&mut b, Some(&board), BUFF, &mut s));
        s.buff = Some(buff);
        assert_eq!(check.execute(&mut b, Some(&board), BUFF, &mut s), !snapshot);
        if !snapshot {
            make(&mut b, other, 2);
            assert!(!check.execute(&mut b, Some(&board), BUFF, &mut s));
        }
    }
    reject(key, e, "_condType", |l| {
        only(l, 1);
        l[0]["_condType"] = json!("INVALID");
    });
}

#[test]
fn peak_performance_uses_the_action_board_or_the_literal_for_each_grant() {
    let (key, e) = ("peak_performance", Event::BuffTrigger);
    let (atk, speed) = ("peak_performance[atk]", "peak_performance[attack_speed]");
    let base = talent("char_4083_chimes", 2);
    assert_eq!(base.number("atk"), Some(0.2));
    let mut alternate = base.clone();
    alternate.put("BUFF_KEY", V::String(speed.into()));
    let file = Path::new("data/gamedata/battle/buff_template_data.json");
    let templates = Table::new(file.into());
    let mut raw = Log::load(|log| {
        let mut row = templates.get(log, key)?.unwrap();
        let nodes = &mut row["eventToActions"]["ON_BUFF_TRIGGER"];
        let grants = &mut nodes[0]["_succeedNodes"][2]["_nodes"];
        *nodes = json!([
            grants[0][0]["_succeedNodes"][0],
            grants[1][0]["_succeedNodes"][0]
        ]);
        Ok(BTreeMap::from([
            (key.to_owned(), row),
            ("empty".into(), templates.get(log, "empty")?.unwrap()),
        ]))
    })
    .unwrap();
    let load = |raw: &BTreeMap<String, Value>, boards: &[&Blackboard]| {
        Log::load(|log| {
            let root = Path::new("data/gamedata");
            let buffs = BuffTable::new(root);
            let rows = BTreeMap::new();
            let mut t = Templates::new(NODES, raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
            for board in boards {
                t.read(
                    &[(key, Subject { own: true })],
                    board,
                    User {
                        log,
                        file,
                        path: key,
                    },
                )?;
            }
            Ok((t.read, t.breaks))
        })
    };
    let (loaded, entries) = load(&raw, &[&base, &alternate]).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, to) = edited_neighbours(|r| {
        r.templates.extend(loaded);
        r.breaks.extend(entries);
    });
    let parent = attach(&mut b, to, from, key, base.clone());
    let mut s = b.snapshot();
    s.buff = Some(parent);
    let board = b.boards.insert(alternate);
    for (i, expected) in [(0, speed), (0, atk), (1, speed)] {
        let mut branch = b.clone();
        assert!(
            list.node(i)
                .execute(&mut branch, Some(&board), BUFF, &mut s)
        );
        let child = branch
            .enabled_buffs(to, expected, By::Only(Some(from)))
            .next()
            .unwrap();
        assert_eq!(branch.unit(to).buffs.derived(parent.uid, 0), Some(child));
        assert_eq!(
            branch
                .board(branch.unit(to).buffs.board(child.uid))
                .number("atk"),
            Some(0.2)
        );
        b.remove_board_key(&board, "buff_key");
    }
    let mut bad = base.clone();
    bad.put("buff_key", V::String("not_in_the_buff_table".into()));
    let runtime = b.boards.insert(bad.clone());
    let mut missing = b.snapshot();
    assert!(
        !list
            .node(0)
            .execute(&mut b, Some(&runtime), BUFF, &mut missing)
    );
    assert!(b.game().unwrap().checked_result().is_ok());
    assert!(!list.node(0).execute(&mut b, Some(&runtime), BUFF, &mut s));
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(
        error.contains("not_in_the_buff_table")
            && error.contains(&format!("F{}", b.fixed_frame_cnt())),
        "{error}"
    );
    let why = load(&raw, &[&base, &bad]).err().unwrap().to_string();
    assert!(
        why.contains("blackboard[buff_key]") && why.contains("not_in_the_buff_table"),
        "{why}"
    );
    let events = &mut raw.get_mut(key).unwrap()["eventToActions"];
    events["ON_BUFF_START"] = json!([{
        "$type": "EnsureBlackboardDefaultValue",
        "_defaultSettings": [{"key":"buff_key", "val":0., "valStr":"sluggish", "overrideIfExists":true}]
    }]);
    let (_, entries) = load(&raw, &[&base]).unwrap();
    assert!(entries.contains_key("sluggish"));
    raw.get_mut(key).unwrap()["eventToActions"]["ON_BUFF_START"] = json!([{
        "$type": "AssignValueToBB", "_blackboardSource":"CURRENT", "_keySource":"CONSTANT",
        "_blackboardKey":"Buff_Key", "_keyTargetType":"TARGET", "_value":0.,
        "_copyFromKey":"other", "_assignString":true
    }]);
    let why = load(&raw, &[&base]).err().unwrap().to_string();
    assert!(
        why.contains("buff_template_data.json")
            && why.contains("_blackboardKey")
            && why.contains("buff_key"),
        "{why}"
    );
}

#[test]
fn etouch_links_the_child_or_marks_an_orphan_for_finish() {
    let (key, e) = ("enemy_etouch_ally_buff", Event::BuffStart);
    let loaded = read(key, e, &[], |_| {}).unwrap();
    let (base, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    for present in [false, true] {
        let mut b = base.clone();
        let parent = present.then(|| mark(&mut b, from, from, "enemy_etouch_ally_buff[trigger]"));
        let mut data = BuffData::from(Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        });
        data.template = Some(key.into());
        let child = b.create_buff(
            (to, Some(from)),
            &Arc::new(data),
            Blackboard::default(),
            None,
            None,
        );
        assert_eq!(child.is_some(), present);
        if let Some(parent) = parent {
            let child = child.unwrap();
            assert_eq!(b.unit(from).buffs.derived(parent.uid, 0), Some(child));
            b.remove_buff(parent);
            b.finish_buffs(from);
            assert!(b.unit(to).buffs.is_finished(child.uid));
        }
    }
    reject(key, e, "_loadFromBlackboard", |l| {
        l[0]["_loadFromBlackboard"] = json!(true)
    });
}

#[test]
fn bbrain_marks_the_source_with_the_target_as_giver() {
    let (key, e) = ("enemy_bbrain[buff_mark]", Event::BuffStart);
    let loaded = read(key, e, &["empty"], |l| only(l, 0)).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, to, from, key, Blackboard::default()));
    let child = "mark_bbrain[damage_split_target]";
    assert_eq!(b.enabled_buffs(from, child, By::Only(Some(to))).count(), 1);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    reject(key, e, "_target", |l| {
        only(l, 0);
        l[0]["_target"] = json!("INVALID");
    });
}

#[test]
fn lmlee_finishes_paper_only_on_enemies() {
    let (key, e) = ("lmlee_s_2[end]", Event::BuffFinish);
    let loaded = read(key, e, &["lmlee_s_2[remove]"], |l| only(l, 0)).unwrap();
    let (mut b, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let [foe, ally] = [enemy, to].map(|id| mark(&mut b, id, from, "lmlee_s_2[paper]"));
    let buff = attach(&mut b, from, from, key, Blackboard::default());
    b.remove_buff(buff);
    b.finish_buffs(from);
    assert!(b.unit(enemy).buffs.is_finished(foe.uid));
    assert!(!b.unit(to).buffs.is_finished(ally.uid));
    reject(key, e, "_sideMask", |l| l[0]["_sideMask"] = json!("ALL"));
}

#[test]
fn allady_missing_source_keeps_absolute_side_and_drops_the_layer_check() {
    let (key, e) = ("trap_allady_protected", Event::BuffStart);
    let loaded = read(key, e, &["trap_allady_shield"], |_| {}).unwrap();
    let (mut base, from, to) = edited_neighbours(|r| r.templates.extend(loaded));
    base.unit_mut(to).map_layer = crate::engine::PlayerSide::SideB;
    for source in [None, Some(from)] {
        let mut b = base.clone();
        let mut data = BuffData::from(Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        });
        data.template = Some(key.into());
        let mut bb = Blackboard::default();
        bb.put("shield_duration", V::Number(3.));
        b.create_buff((from, source), &Arc::new(data), bb, None, None)
            .unwrap();
        assert_eq!(
            b.enabled_buffs(to, "allady_shield", By::Only(source))
                .count(),
            usize::from(source.is_none())
        );
    }
    reject(key, e, "_sourceType", |l| {
        l[0]["_sourceType"] = json!("INVALID")
    });
}

#[test]
fn hadiya_display_range_rechecks_the_current_target_position() {
    let (key, e) = ("hadiya_t_1", Event::OwnerBorn);
    let loaded = read(key, e, &["empty"], |l| only(l, 1)).unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut base, _, from) = edited_neighbours(|r| r.templates.extend(loaded));
    let enemy = base.enemies().find(|&(id, _)| base.alive(id)).unwrap().0;
    let mut s = base.snapshot();
    s.buff = Some(attach(&mut base, from, from, key, Blackboard::default()));
    let mut bb = talent("char_394_hadiya", 0);
    bb.put("duration", V::Number(1.));
    let bb = base.boards.insert(bb);
    let tile = base.attack_range_tiles(from, false)[0];
    for inside in [false, true] {
        let mut b = base.clone();
        b.enemy_mut(enemy)
            .place(if inside { tile.center() } else { (-20., -20.) });
        assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
        assert_eq!(
            b.enabled_buffs(enemy, "stun", By::Only(Some(from))).count(),
            usize::from(inside)
        );
    }
    let other = read(key, e, &["empty"], |l| {
        only(l, 1);
        l[0]["_sourceType"] = json!("SOURCE");
    })
    .unwrap();
    let list = &other[key].lists[&e];
    for source in [None, Some(enemy)] {
        s.source = source;
        assert!(base.run_actions(list, Some(&bb), BUFF, &mut s));
        assert_eq!(base.enabled_buffs(enemy, "stun", By::Anyone).count(), 0);
    }
    reject(key, e, "_rangeTargetSideType", |l| {
        only(l, 1);
        l[0]["_rangeTargetSideType"] = json!("ALL");
    });
}

#[test]
fn ltrock_decrements_empty_tiles_and_counts_only_changes() {
    let (key, e) = ("ltrock_boom[tile]", Event::BuffStart);
    let loaded = read(key, e, &[], |l| {
        only(l, 0);
        l[0]["_assignChangedCountToBb"] = json!(true);
    })
    .unwrap();
    let list = loaded[key].lists[&e].clone();
    let (mut b, from, _) = edited_neighbours(|r| r.templates.extend(loaded));
    let def = LEVEL_INPUTS
        .tile(&Log::default(), "tile_toxicroad")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    let d = def.grants.as_ref().unwrap();
    let tiles = b.footprint("x-5", b.grid(from), b.unit(from).direction);
    let empty = tiles
        .into_iter()
        .find(|&g| b.on_map(g) && b.bottom(g).is_none())
        .unwrap();
    let occupied = b.grid(from);
    for g in [empty, occupied] {
        b.tile_mut(g).terrain = Some(Arc::new(crate::stage::effects::Terrain {
            side: d.side,
            options: d.options.clone(),
            clear: d.clear,
            enemy_switch: d.enemy_switch,
            mode: 0,
            groups: vec![vec![]; 2],
        }));
        assert!(b.switch_tile(g, 1));
    }
    let mut s = b.snapshot();
    s.buff = Some(mark(&mut b, from, from, "ltrock"));
    let bb = b.boards.insert(Blackboard::default());
    for changed in [1, 0] {
        assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
        assert_eq!(b.board(Some(&bb)).int("count"), Some(changed));
        assert_eq!(
            (b.tile_mode(empty), b.tile_mode(occupied)),
            (Some(0), Some(1))
        );
    }
    b.write(Some(&bb), "count", V::Number(9.));
    b.write(Some(&bb), "range_id", V::String("missing_range".into()));
    assert!(b.run_actions(&list, Some(&bb), BUFF, &mut s));
    assert_eq!(b.board(Some(&bb)).int("count"), Some(0));
    assert_eq!(b.tile_mode(occupied), Some(1));
    reject(key, e, "_operation", |l| {
        only(l, 0);
        l[0]["_operation"] = json!("BAD");
    });
}
