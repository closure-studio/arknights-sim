use crate::engine::{
    Attribute, BattleController, Buff, Fp, InstanceId, RangeOptions, SelectorRef, edited_neighbours,
};
use crate::entity::{AbilityRef, Assignment, Family, Searches, Targeting};
use crate::stage::AssetKind;
use crate::stage::prefab::shipped::{Shipped, shipped_selector, shipped_trigger};

fn selector(b: &mut BattleController, owner: InstanceId, key: &str, path: i64) -> SelectorRef {
    let mut searches = Searches::default();
    let slot = shipped_selector(key, path, &mut searches);
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    b.unit(owner).selectors[slot.0].clone()
}

#[test]
fn b4_empgrd_prefers_damage_unless_marked() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        enemy,
        "enemy/enemy_1520_empgrd",
        8817523360950911275,
    );
    let class = b.selector(&s).class.clone();
    let mut found = Vec::new();
    class.post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [enemy]);
    let key = "empgrd_damage_buffer";
    mark(&mut b, enemy, key);
    let buff = b
        .enabled_buffs(enemy, key, crate::engine::By::Anyone)
        .next()
        .unwrap();
    let board = b.unit(enemy).buffs.board(buff.uid).cloned();
    b.write(
        board.as_ref(),
        &b.instance_uid(a).to_string(),
        crate::engine::BlackboardValue::Number(20.),
    );
    for expected in [a, c] {
        let mut found = vec![c, a];
        class.post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
        if expected == a {
            mark(&mut b, a, "empgrd_blackfog");
        }
    }
    // Through its own GlobalRange: with the other one marked too, the damage decides again.
    mark(&mut b, c, "empgrd_blackfog");
    let attack = b.unit(enemy).modes[0].combat.clone().unwrap();
    let targeting = b.targeting(&attack);
    b.reset_selector(&s, &targeting, None);
    let (x, y) = b.enemy(enemy).map_position();
    assert_eq!(b.find_targets_at(&s, (x, y), None), Some(vec![a]));
}

/// skchr_clemnt_3 wants the mark of the break, refuses the mark of the hurt, and leaves a tile with a rocket alone.
#[test]
fn b4_clemnt_leaves_out_marked_ones_and_tiles_with_a_rocket() {
    use crate::engine::ObjectPtr;
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_clemnt_3", -2408131212478566707);
    b.selector_mut(&s).given.most = 9;
    let class = b.selector(&s).class.clone();
    let chosen = |b: &BattleController| {
        let mut found = vec![a, c];
        class.post_filter(&mut b.clone(), &s, &mut found);
        found
    };
    let give = |b: &mut BattleController, id, source, key: &str| {
        let buff = Buff {
            key: key.into(),
            flags: vec![],
            modifiers: vec![],
            lifetime: None,
        };
        b.add_buff(id, Some(source), buff).unwrap().unwrap();
    };
    assert!(chosen(&b).is_empty());
    let need = "clemnt_s3[ep_break_mark]";
    give(&mut b, a, a, need);
    let mut other = b.clone();
    give(&mut other, c, c, need);
    assert_eq!(chosen(&other), [a], "the mark of another source");
    give(&mut b, c, a, need);
    assert_eq!(chosen(&b).len(), 2);
    let hurt = "clemnt_s3[hurt_mark]";
    let mut other = b.clone();
    give(&mut other, c, c, hurt);
    assert_eq!(chosen(&other).len(), 2);
    let mut other = b.clone();
    give(&mut other, c, a, hurt);
    assert_eq!(chosen(&other), [a]);
    let attack = b.unit(a).modes[b.unit(a).mode].attack.clone().unwrap();
    for (key, left) in [
        ("projectile_chr_clemnt_s3", vec![a]),
        ("projectile_chr_clemnt_s2_lr", vec![a, c]),
    ] {
        let data = Shipped::open().projectile(key).unwrap();
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Unit(a, attack.clone()),
                start: Aim::Tile(b.grid(c)),
                target: Aim::Tile(b.grid(a)),
            })
            .unwrap();
        // The rocket itself starts above its tile.
        let (x, y) = b.grid(c).center();
        b.shot_mut(shot).position = [x, y, 0.];
        assert_eq!(chosen(&b).len(), 2, "not managed");
        let ptr = ObjectPtr::new(&b, shot);
        b.managed_shots(a).push(ptr);
        let found = chosen(&b);
        assert_eq!(
            found.len(),
            left.len(),
            "{key} {:?} {:?}",
            b.shot(shot).position,
            b.grid(c)
        );
        assert!(left.iter().all(|id| found.contains(id)), "{key}");
    }
}

#[test]
fn a4_martyr_orders_columns_before_descending_rows() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_enemy_martyr_scan",
        2690677162430811746,
    );
    let at = b.grid(owner);
    for (col, first) in [(at.col, other), (at.col + 1, owner)] {
        b.character_mut(other).tile = crate::stage::GridPosition {
            col,
            row: at.row + 1,
        };
        let mut found = vec![owner, other];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found[0], first);
    }
}

#[test]
fn a4_xi_duplicates_the_last_before_truncation() {
    let (mut b, owner, id) = edited_neighbours(|_| {});
    let s = selector(&mut b, owner, "enemy/enemy_1517_xi", 1690917297072151237);
    for cap in [1, 2] {
        b.selector_mut(&s).given.most = cap;
        let mut found = vec![id];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, vec![id; cap]);
    }
}

#[test]
fn a4_cello_excludes_recovering_targets_before_ranking() {
    let (mut b, owner, id) = edited_neighbours(|_| {});
    let s = selector(&mut b, owner, "skill/skchr_cello_1", -5649663231431694221);
    for recovering in [false, true] {
        b.unit_mut(id).ep.recovering = recovering;
        let mut found = vec![id];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found.is_empty(), recovering);
    }
}

#[test]
fn a4_electric_checks_tag_after_time_and_uid() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "token/trap_019_electric", 464403851046762726);
    let targeting = b.targeting(b.unit(owner).modes[0].attack.as_ref().unwrap());
    b.unit_mut(owner).created = Fp::from(2);
    b.reset_selector(&s, &targeting, None);
    b.unit_mut(owner).created = Fp::from(0);
    for (time, tagged, keep) in [
        (1, false, false),
        (1, true, true),
        (2, true, b.instance_uid(id) < b.instance_uid(owner)),
        (3, true, false),
    ] {
        b.unit_mut(id).created = Fp::from(time);
        b.enemy_mut(id).tags = if tagged {
            vec!["electric".into()]
        } else {
            vec![]
        }
        .into();
        let mut found = vec![id];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(!found.is_empty(), keep);
    }
}

#[test]
fn turdus_skill_prefers_low_hp_before_distance_even_at_full_hp() {
    let (mut b, far, near) = edited_neighbours(|_| {});
    let s = selector(&mut b, near, "skill/skchr_turdus_2", 5396064924380344434);
    let targeting = b.targeting(b.unit(near).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    b.unit_mut(near).hp = b.unit(near).max_hp();
    for (loss, expected) in [(0, near), (1, far)] {
        b.unit_mut(far).hp = b.unit(far).max_hp() - Fp::from(loss);
        let mut found = vec![far, near];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
    }
}

#[test]
fn b3_lrwzrd_excludes_diagonal_even_with_greater_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1429_lrwzrd",
        -4045937719937793984,
    );
    b.reset_selector(
        &s,
        &Targeting {
            ability: None,
            board: Default::default(),
            purpose: 1,
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
        None,
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    let (x, y) = b.ability_position(a);
    assert_eq!(x, b.ability_position(c).0);
    for (dx, expected) in [(0., c), (1., a)] {
        b.set_position(owner, (x + dx, y));
        assert_eq!(b.find_targets(&s).unwrap(), [expected]);
    }
}

#[test]
fn b4_dsshtr_appends_only_verified_creep_units_before_the_hatred_limit() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        enemy,
        "enemy/enemy_1233_dsshtr",
        4043228079393367600,
    );
    let targeting = b.targeting(b.unit(a).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(1));
    let pick = |b: &mut BattleController| {
        let mut found = vec![a];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    mark(&mut b, enemy, "buff_creep[tile]");
    assert_eq!(pick(&mut b), [a]);
    mark(&mut b, c, "buff_creep[tile]");
    assert_eq!(pick(&mut b), [c]);
    mark(&mut b, a, "buff_creep[tile]");
    assert_eq!(pick(&mut b), [a]);
}

#[test]
fn b4_dsdevr_swallow_orders_marks_by_time_then_uid() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "enemy/enemy_1529_dsdevr", 4607886908387071524);
    for id in [a, c] {
        mark(&mut b, id, "buff_dsdevr_mark");
    }
    assert!(b.instance_uid(a) < b.instance_uid(c));
    for (delta, expected) in [(0, a), (-1, c), (1, a)] {
        b.unit_mut(c).created = b.unit(a).created + Fp::from(delta);
        let mut found = vec![c, a];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
    }
}

#[test]
fn b5_spbow_prefers_the_opposite_mark_only_when_the_owner_matches() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1124_spbow",
        -3817395277780398533,
    );
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    let first = pick(&mut b)[0];
    let other = if first == a { c } else { a };
    mark(&mut b, first, "buff_yang");
    mark(&mut b, other, "buff_yin");
    assert_eq!(pick(&mut b), [first]);
    mark(&mut b, owner, "buff_yang");
    assert_eq!(pick(&mut b), [other]);
    b.unit_mut(first)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(pick(&mut b), [first]);
}

#[test]
fn b5_sglink_filters_by_tag_without_the_base_limit_or_sort() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(&mut b, owner, "token/trap_182_sglink", -3757633847324741273);
    let a = b.enemies().next().unwrap().0;
    let route = b.cursor(b.main_cursor(a)).route.clone();
    let c = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    let pick = |b: &mut BattleController| {
        let mut found = vec![c, a];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.enemy_mut(a).tags = vec!["SANDBOX_RES".into()].into();
    assert_eq!(pick(&mut b), [a]);
    b.enemy_mut(c).tags = b.enemy(a).tags.clone();
    assert_eq!(pick(&mut b), [c, a]);
}

#[test]
fn b5_sandbox_transfer_does_not_read_sort_18_and_outset_only_keeps_nearest() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let enemy = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "token/trap_409_xbwood", 7586628147907362525);
    let mut found = vec![enemy, other];
    b.unit_mut(enemy)
        .overwrite(Attribute::TauntLevel, Fp::from(5));
    b.selector(&s)
        .class
        .clone()
        .post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [other]);

    let s = selector(&mut b, owner, "token/trap_126_outset", 5845805013433357468);
    let route = b.cursor(b.main_cursor(enemy)).route.clone();
    let rival = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    for id in [enemy, rival] {
        b.enemy_mut(id).tags = vec!["SANDBOX_RES".into()].into();
    }
    let (x, y) = b.grid(owner).center();
    b.set_position(enemy, (x + 1., y));
    b.set_position(rival, (x + 2., y));
    let mut found = vec![rival, enemy];
    b.selector(&s)
        .class
        .clone()
        .post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [enemy]);
}

#[test]
fn b3_dsflys_ranks_highland_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1435_dsflys",
        -1383785931014318600,
    );
    let at = b.grid(a);
    let other = b.grid(c);
    b.tile_mut(at).highland = false;
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(1));
    for (high, winner) in [(false, a), (true, c)] {
        b.tile_mut(other).highland = high;
        let mut found = vec![a, c];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [winner]);
    }
}

#[test]
fn b3_patrt_requires_exact_buildable_type_then_prefers_farther_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "enemy/enemy_1506_patrt", 1386826373912127690);
    let at = b.grid(a);
    let other = b.grid(c);
    b.tile_mut(at).buildable = 2;
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.set_position(owner, at.center());
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.tile_mut(other).buildable = 3;
    assert_eq!(pick(&mut b), [a]);
    b.tile_mut(other).buildable = 2;
    assert_eq!(pick(&mut b), [c]);
    b.set_position(owner, other.center());
    assert_eq!(pick(&mut b), [a]);
}

#[test]
fn b3_cbsisy_ignores_hit_range_but_still_requires_the_counter() {
    let (mut b, owner, id) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1331_cbsisy",
        -4192610357552681811,
    );
    let class = b.selector(&s).class.clone();
    assert!(class.ignores_hit_range());
    let mut found = vec![id];
    class.post_filter(&mut b, &s, &mut found);
    assert!(found.is_empty());
    mark(&mut b, id, "enemy_ristar_hit_counter");
    found.push(id);
    class.post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [id]);
}

#[test]
fn b4_cnnon_limits_enemy_mass_before_sort() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(&mut b, owner, "token/trap_196_cnnon", 4542108042165514724);
    for (mass, expected) in [(3, vec![id]), (4, vec![])] {
        b.unit_mut(id)
            .overwrite(Attribute::MassLevel, Fp::from(mass));
        let mut found = vec![other, id];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, expected);
    }
}

#[test]
fn b4_cnnon_tile_needs_a_marked_enemy() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(&mut b, owner, "token/trap_196_cnnon", 623339085997044196);
    let targeting = b.targeting(b.unit(owner).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    let tile = b.root_tile(id).unwrap();
    let mark = Buff {
        key: "enemy_crzjdg_2_self_mark".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let buff = b.add_buff(id, None, mark).unwrap().unwrap();
    for expected in [vec![tile], vec![]] {
        let mut found = vec![tile];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut found);
        assert_eq!(found, expected);
        b.remove_buff(buff);
    }
}

#[test]
fn b4_shpkg_prefers_lowland_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "enemy/enemy_1545_shpkg", 3064962061187171104);
    let at = b.root_tile(a).unwrap();
    let other = b.root_tile(c).unwrap();
    b.tile_mut(at).highland = false;
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    assert!(b.hatred(c) > b.hatred(a));
    for (high, expected) in [(false, c), (true, a)] {
        b.tile_mut(other).highland = high;
        let mut found = vec![a, c];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
    }
}

#[test]
fn b1_fyshp_prefers_lowland_before_creation_and_ymcnon_height_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let at = b.root_tile(a).unwrap();
    let other = b.root_tile(c).unwrap();
    b.tile_mut(at).highland = false;
    b.tile_mut(other).highland = false;
    b.unit_mut(a).created = Fp::from(1);
    b.unit_mut(c).created = Fp::from(2);
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(1));
    let pick = |b: &mut BattleController, s: &SelectorRef| {
        let mut found = vec![a, c];
        b.selector(s).class.clone().post_filter(b, s, &mut found);
        found[0]
    };
    let s = selector(&mut b, owner, "enemy/enemy_1347_fyshp", 1447437310707100248);
    assert_eq!(pick(&mut b, &s), c);
    b.tile_mut(other).highland = true;
    assert_eq!(pick(&mut b, &s), a);

    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1301_ymcnon",
        2442571700413935880,
    );
    b.tile_mut(other).height = b.tile(at).height;
    assert_eq!(pick(&mut b, &s), a);
    b.tile_mut(other).rise += 0.5;
    assert_eq!(pick(&mut b, &s), c);
}

#[test]
fn a1_ctrail_prefers_only_its_own_blockee() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(id)).route.clone();
    let rival = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    b.unit_mut(rival)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    let s = selector(
        &mut b,
        owner,
        "character/char_4165_ctrail",
        6545768909944732538,
    );
    for (blocker, expected) in [(owner, id), (other, rival)] {
        b.release_from_blocker(id);
        b.set_position(id, b.ability_position(blocker));
        b.add_blockee(blocker, id);
        assert_eq!(b.blocker(id), Some(blocker));
        let mut found = vec![rival, id];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
    }
}

#[test]
fn b5_all_keeps_every_candidate_in_creation_order_before_breaking_ties_by_uid() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        c,
        "character/char_4222_taraxa",
        -7464911285042612036,
    );
    assert!(b.instance_uid(a) < b.instance_uid(c));
    b.unit_mut(c).created = Fp::from(2);
    for (time, expected) in [(3, [c, a]), (2, [a, c])] {
        b.unit_mut(a).created = Fp::from(time);
        let mut found = vec![a, c];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, expected);
    }
}

#[test]
fn a1_taraxa_prefers_flying_block_mode_but_never_full_hp() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "character/char_4222_taraxa", 5064085090217097404);
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(3);
    b.unit_mut(c).hp = b.unit(c).max_hp() / Fp::from(2);
    assert_eq!(pick(&mut b), [a]);
    b.change_block_mode(c, Some(crate::stage::map::MotionMode::Fly));
    assert_eq!(pick(&mut b), [c]);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    assert_eq!(pick(&mut b), [a]);
}

#[test]
fn a1_elysm_spares_invisibility_but_not_target_freedom() {
    use crate::entity::Flag;
    let (mut b, a, c) = edited_neighbours(|_| {});
    // Finish the second deployment before testing target freedom.
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "skill/skchr_elysm_2", 7049696127201179292);
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(pick(&mut b), [c, a]);
    let add = |b: &mut BattleController, flag: Flag| {
        let buff = Buff {
            key: format!("{flag:?}"),
            flags: vec![flag],
            lifetime: None,
            modifiers: vec![],
        };
        b.add_buff(a, Some(a), buff).unwrap().unwrap();
        assert!(b.unit(a).has(flag));
    };
    add(&mut b, Flag::Invisible);
    assert_eq!(pick(&mut b), [a, c]);
    add(&mut b, Flag::TargetFree);
    assert_eq!(pick(&mut b), [c]);
}

#[test]
fn a1_kafka_rejects_sleep_immunity_not_sleep() {
    use crate::entity::{Masks, Provider, Spared};
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "skill/skchr_kafka_1", -632599811205511737);
    let pick = |b: &mut BattleController| {
        let mut found = vec![id];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    let sleep = Masks {
        combos: Spared::SLEEP.combos,
        ..Masks::default()
    };
    let immune = Masks {
        combo_immunes: Spared::SLEEP.combos,
        ..Masks::default()
    };
    b.unit_mut(id)
        .attributes
        .flags
        .add(Provider::Buff(1), &sleep);
    assert_eq!(pick(&mut b), [id]);
    b.unit_mut(id)
        .attributes
        .flags
        .add(Provider::Buff(2), &immune);
    assert!(pick(&mut b).is_empty());
}

#[test]
fn a5_yukari_prioritizes_unmarked_targets_before_the_group_limit() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_yukari_2", -3827349351850627530);
    let class = b.selector(&s).class.clone();
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        assert!(class.verify_target(b, &s, &mut found));
        found
    };
    assert_eq!(pick(&mut b), [a]);
    mark(&mut b, a, "yukari_s_2");
    assert_eq!(pick(&mut b), [c]);
    mark(&mut b, c, "yukari_s_2");
    assert_eq!(pick(&mut b), [a]);

    let unmarked = b.enemies().next().unwrap().0;
    let mut board = crate::engine::Blackboard::default();
    board.put("max_target", crate::engine::BlackboardValue::Number(3.));
    b.read_selector_board(&s, &board);
    let mut found = vec![a, c, unmarked];
    class.post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [unmarked, a, c]);
}

#[test]
fn a5_bdhkgt_counts_the_origin_and_falls_back_to_the_farthest_in_line() {
    use crate::stage::GridPosition;
    let (mut b, a, _) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_bdhkgt_2", -3564501022459145873);
    let class = b.selector(&s).class.clone();
    class.bound(&mut b, &s);
    b.unit_mut(a).direction = 1;
    let GridPosition { row, col } = b.grid(a);
    let at = |n| GridPosition { row, col: col + n };
    let pick = |b: &mut BattleController, mut tiles: Vec<GridPosition>| {
        let before = b.random_imp().drawn;
        class.post_filter_tiles(b, &s, &mut tiles);
        assert_eq!(b.random_imp().drawn, before);
        tiles
    };
    let diagonal = GridPosition {
        row: row + 1,
        col: col + 2,
    };
    let mut tiles = vec![at(1), at(4), at(2), at(3), at(-1), diagonal];
    assert_eq!(pick(&mut b, tiles.clone()), [at(4)]);
    tiles.push(at(0));
    assert_eq!(pick(&mut b, tiles), [at(3)]);
    assert_eq!(pick(&mut b, vec![at(0), at(2)]), [at(2)]);
}

#[test]
fn a3_mlyss_filters_neighbours_in_facing_order_before_trimming() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "token/token_10030_mlyss_wtrman",
        2281662192274790507,
    );
    let root = b.grid(owner);
    let tile = |dx| crate::stage::GridPosition {
        row: root.row,
        col: root.col + dx,
    };
    b.selector_mut(&s).given.most = 1;
    for (direction, expected) in [(1, 1), (3, -1)] {
        b.unit_mut(owner).direction = direction;
        let mut found = vec![tile(-1), tile(2), tile(1)];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut found);
        assert_eq!(found, [tile(expected)]);
    }
}

#[test]
fn tinman_prefers_the_farthest_tile_in_front_before_shuffling() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(&mut b, owner, "skill/skchr_tinman_2", -6219421552040567171);
    let root = b.root_tile(owner).unwrap();
    let tile = |dx| crate::stage::GridPosition {
        row: root.row,
        col: root.col + dx,
    };
    for (direction, expected) in [(1, 2), (3, -2)] {
        b.unit_mut(owner).direction = direction;
        let mut found = vec![tile(1), tile(-1), tile(-2), tile(2)];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut found);
        assert_eq!(found, [tile(expected)]);
    }
}

#[test]
fn a5_blitz_ranks_all_blocked_enemies_before_the_single_target_limit() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let first = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let second = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    let s = selector(
        &mut b,
        owner,
        "character/char_457_blitz",
        2110661877854212024,
    );
    let targeting = b.targeting(b.unit(owner).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    b.hold(owner, &[first, second]);
    b.unit_mut(first)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(b.find_targets(&s).unwrap(), [first]);
    b.add_buff(
        second,
        Some(owner),
        Buff {
            key: "stun".into(),
            flags: vec![crate::engine::Flag::Stunned],
            modifiers: vec![],
            lifetime: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(b.find_targets(&s).unwrap(), [second]);
}

#[test]
fn r4_a1_chestnut_prefers_low_ep_but_treats_recovery_as_full() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_chnut_1", 5150379605545327938);
    let pick = |b: &mut BattleController| {
        let mut found = vec![a, c];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    b.unit_mut(c).hp = b.unit(c).max_hp();
    b.unit_mut(c)
        .ep
        .set(crate::entity::Element::Fire, Fp::from(1));
    assert_eq!(pick(&mut b), [c]);
    b.unit_mut(c).ep.recovering = true;
    assert_eq!(pick(&mut b), [a]);
    b.unit_mut(a).hp = b.unit(a).max_hp();
    assert!(pick(&mut b).is_empty());
}

#[test]
fn r4_a1_bobb_prefers_a_target_outside_recovery_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "skill/skchr_bobb_1", -4698823171685194998);
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    assert!(b.hatred(c) > b.hatred(a));
    for (recovering, expected) in [(false, c), (true, a)] {
        b.unit_mut(c).ep.recovering = recovering;
        let mut found = vec![a, c];
        b.selector(&s)
            .class
            .clone()
            .post_filter(&mut b, &s, &mut found);
        assert_eq!(found, [expected]);
    }
}

#[test]
fn milu_prefers_lower_defence_before_hatred() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let a = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(a)).route.clone();
    let c = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    assert!(b.alive(c));
    let s = selector(
        &mut b,
        owner,
        "character/char_158_milu",
        -7823345818652210787,
    );
    let pick = |b: &mut BattleController| {
        let mut found = vec![c, a];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.unit_mut(c).overwrite(Attribute::Def, Fp::from(50));
    b.unit_mut(a).overwrite(Attribute::Def, Fp::from(49));
    assert!(b.hatred(c) > b.hatred(a));
    assert_eq!(pick(&mut b), [a]);
    b.unit_mut(a).overwrite(Attribute::Def, Fp::from(50));
    assert_eq!(pick(&mut b), [c]);
}

#[test]
fn mugnfu_approaches_the_nearest_character_with_block_capacity() {
    let (mut b, near, far) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    b.set_position(owner, (5., 2.));
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_4014_mugnfu",
        -557106199954827913,
    );
    let pick = |b: &mut BattleController| {
        let mut found = vec![owner, far, near];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    b.unit_mut(far).overwrite(Attribute::BlockCnt, Fp::from(1));
    assert_eq!(pick(&mut b), [near]);
    b.unit_mut(near).overwrite(Attribute::BlockCnt, Fp::from(0));
    assert_eq!(pick(&mut b), [far]);
    b.unit_mut(far).overwrite(Attribute::BlockCnt, Fp::from(0));
    assert!(pick(&mut b).is_empty());
}

fn mark(b: &mut BattleController, id: InstanceId, key: &str) {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            flags: vec![],
            modifiers: vec![],
            lifetime: None,
        },
    )
    .unwrap()
    .unwrap();
}

fn global_aura(
    b: &mut BattleController,
    owner: InstanceId,
    shipped: &Shipped,
    key: &str,
) -> AbilityRef {
    let aura = shipped
        .ability(AssetKind::Enemy, key, "GlobalAuraAbility")
        .unwrap();
    let a = b.make_abilities(owner, &aura.specs).pop().unwrap();
    b.give_ability(
        &a,
        owner,
        &Assignment {
            family: Family::Talent,
            signal: None,
            board: Default::default(),
            range: RangeOptions {
                id: None,
                radius: -1.,
            },
        },
    );
    a
}

#[test]
fn single_id_accepts_only_the_named_unit() {
    let (mut b, first, second) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut shipped = Shipped::open();
    let key = "enemy_1513_dekght";
    shipped.set(
        AssetKind::Enemy,
        key,
        ("SingleIdTargetValidator", "_targetId"),
        serde_json::json!(b.unit_key(second)),
    );
    let a = global_aura(&mut b, owner, &shipped, key);
    let (check, mut state) = b.ability(&a).validators[0].clone();
    assert!(check.check(&mut b, &mut state, Some(owner), second));
    assert!(!check.check(&mut b, &mut state, Some(owner), first));
}

#[test]
fn global_dy_buff_checks_the_enabled_marker_again() {
    let (mut b, owner, target) = edited_neighbours(|_| {});
    let a = global_aura(&mut b, owner, &Shipped::open(), "enemy_2114_dylbgg");
    let (check, mut state) = b.ability(&a).validators[0].clone();
    let key = "dy_group_flag_buff";
    mark(&mut b, target, key);
    assert!(check.check(&mut b, &mut state, Some(owner), target));
    b.remove_buff_by_key(target, key);
    assert!(!check.check(&mut b, &mut state, Some(owner), target));
}

#[test]
fn courage_checks_the_owner_again_only_when_searching() {
    let (mut b, ..) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut searches = Searches::default();
    let slot = shipped_trigger(
        "enemy/enemy_8014_mcnelp",
        3819176028057969680,
        &mut searches,
    );
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let trigger = b.unit(owner).triggers[slot.0].clone();
    let targeting = Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: None,
            radius: -1.,
        },
    };
    b.reset_trigger(&trigger, &targeting);
    assert!(b.search_trigger(&trigger, false));
    assert_eq!(b.trigger_target(&trigger), Some(owner));
    let key = "enemy_mcnelp[blocked]";
    mark(&mut b, owner, key);
    assert!(!b.search_trigger(&trigger, false));
    assert_eq!(b.trigger_target(&trigger), Some(owner));
    assert!(!b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), None);
    b.remove_buff_by_key(owner, key);
    assert!(b.search_trigger(&trigger, true));
}

#[test]
fn the_self_hp_gate_excludes_equality() {
    let (mut b, ..) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_10001_trslim",
        -6831074158333763599,
    );
    b.unit_mut(owner).hp = b.unit(owner).max_hp() / Fp::from(2);
    assert!(b.find_targets(&s).unwrap().is_empty());
    b.unit_mut(owner).hp = b.unit(owner).hp - Fp::from(1);
    assert_eq!(b.find_targets(&s).unwrap(), [owner]);
}

#[test]
fn target_root_tile_selector_drives_unit_selector_trigger_with_tile_post_filter() {
    let (mut b, first, second) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut searches = Searches::default();
    let slot = shipped_trigger(
        "enemy/enemy_10047_shrknt_2",
        -4225817563341114940,
        &mut searches,
    );
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let trigger = b.unit(owner).triggers[slot.0].clone();
    let targeting = Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: None,
            radius: 3.0,
        },
    };
    b.reset_trigger(&trigger, &targeting);
    let at = b.ability_position(first);
    b.set_position(owner, at);
    assert!(b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), Some(first));
    b.set_position(owner, (99., 99.));
    assert!(!b.search_trigger(&trigger, true));
    assert_eq!(b.trigger_target(&trigger), None);
    let s = b.trigger(&trigger).selector.clone().unwrap();
    b.unit_mut(second)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    let mut found = vec![first, second];
    b.selector(&s)
        .class
        .clone()
        .post_filter(&mut b, &s, &mut found);
    assert_eq!(found, [second, first]);
}

/// 2B06D18: who is in combat comes first, which 22 puts last.
#[test]
fn b3_glady_prefers_an_enemy_that_another_blocks_before_hatred() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let first = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let second = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    let s = selector(
        &mut b,
        owner,
        "character/char_474_glady",
        -2335327976636501261,
    );
    let targeting = b.targeting(b.unit(owner).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    b.selector_mut(&s).given.most = 1;
    b.release_from_blocker(first);
    let at = b.grid(owner).center();
    b.set_position(first, at);
    b.set_position(second, at);
    b.unit_mut(second)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(b.find_targets(&s).unwrap(), [second]);
    let other = crate::engine::ObjectPtr::new(&b, other);
    b.enemy_mut(first).blocker = other;
    assert_eq!(b.find_targets(&s).unwrap(), [first]);
}

/// Gives `id` an immunity to `flag`.
fn immune(b: &mut BattleController, id: InstanceId, flag: crate::engine::Flag) {
    let plain = Buff {
        key: format!("immune to {flag:?}"),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    };
    let mut data: crate::entity::BuffData = plain.into();
    data.masks.immunes = flag.bit();
    let given = crate::entity::AbilityBuff {
        data: std::sync::Arc::new(data),
        board: Default::default(),
    };
    b.new_buff(id, Some(id), &given, None).unwrap();
}

/// The first enemy and one more like it.
fn two_enemies(b: &mut BattleController) -> (InstanceId, InstanceId) {
    let first = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(first)).route.clone();
    let main = crate::engine::scheduler::MAIN;
    let second = b.spawn_with_route(main, "enemy_1000_gopro_2", route, &Default::default());
    (first, second.unwrap())
}

#[test]
fn titi_prefers_the_lower_hp_ratio_and_then_the_greater_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, "skill/skchr_titi_2", 2932801813659700579);
    b.selector_mut(&s).given.most = 1;
    let pick = |b: &mut BattleController| {
        let mut found = vec![c, a];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found
    };
    for id in [a, c] {
        b.unit_mut(id).hp = b.unit(id).max_hp();
    }
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    // Both at full HP are candidates still.
    assert_eq!(pick(&mut b), [c]);
    b.unit_mut(a).hp = b.unit(a).max_hp() - Fp::from(1);
    assert_eq!(pick(&mut b), [a]);
}

#[test]
fn sbell2_leaves_out_the_enemies_immune_to_the_attraction() {
    use crate::engine::Flag;
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let (first, second) = two_enemies(&mut b);
    let s = selector(
        &mut b,
        owner,
        "character/char_1046_sbell2",
        -8237745030788314295,
    );
    b.selector_mut(&s).given.most = 9;
    let pick = |b: &mut BattleController| {
        let mut found = vec![first, second];
        b.selector(&s).class.clone().post_filter(b, &s, &mut found);
        found.sort_by_key(|&id| id != first);
        found
    };
    immune(&mut b, first, Flag::Stunned);
    assert_eq!(pick(&mut b), [first, second]);
    immune(&mut b, first, Flag::Attracted);
    assert_eq!(pick(&mut b), [second]);
}

#[test]
fn sleach_ranks_occupied_tiles_by_hatred_and_fills_up_from_the_nearest() {
    use crate::stage::GridPosition;
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let (first, second) = two_enemies(&mut b);
    let s = selector(&mut b, owner, "skill/skchr_sleach_3", -772980811383170329);
    let everywhere = Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: Some("x-3".into()),
            radius: -1.,
        },
    };
    b.reset_selector(&s, &everywhere, None);
    // Until each stands on a tile of its own in range.
    let apart = |b: &mut BattleController| {
        let [x, y] = [first, second].map(|id| b.grid(id));
        let found = b.search_range(&s, b.ability_position(owner)).unwrap();
        x != y && [first, second].iter().all(|id| found.contains(id))
    };
    while !apart(&mut b) {
        assert!(b.fixed_frame_cnt() < 3000);
        b.on_tick(|_, _| {});
    }
    let [one, two] = [first, second].map(|id| b.grid(id));
    let pick = |b: &mut BattleController, most, tiles: &[GridPosition]| {
        b.selector_mut(&s).given.most = most;
        let before = b.random_imp().drawn;
        let mut found = tiles.to_vec();
        let class = b.selector(&s).class.clone();
        class.post_filter_tiles(b, &s, &mut found);
        // The shuffle at the end draws for more than one tile only.
        assert!(most > 1 || b.random_imp().drawn == before);
        found
    };
    let away = |b: &BattleController, at: GridPosition| {
        let (x, y) = b.ability_position(first);
        let (u, v) = at.center();
        (x - u).hypot(y - v)
    };
    let free = |b: &BattleController, at| b.bottom(at).is_none() && b.enemies_on(at).is_empty();
    let all: Vec<_> = b.all_tiles().filter(|&at| free(&b, at)).collect();
    let far = *all
        .iter()
        .max_by(|&&p, &&q| away(&b, p).total_cmp(&away(&b, q)))
        .unwrap();
    for (chief, tile) in [(first, one), (second, two)] {
        let mut b = b.clone();
        b.unit_mut(chief)
            .overwrite(Attribute::TauntLevel, Fp::from(1));
        assert_eq!(pick(&mut b, 1, &[far, one, two]), [tile]);
    }
    // Nobody stands on a candidate: the closest one to an enemy, but not that of the operator.
    let held = b.grid(other);
    let beside = *all
        .iter()
        .find(|at| (at.row - held.row).abs() + (at.col - held.col).abs() == 1)
        .unwrap();
    assert!(away(&b, held) < away(&b, far) && away(&b, beside) < away(&b, far));
    assert_eq!(pick(&mut b, 1, &[held, far]), [far]);
    assert_eq!(pick(&mut b, 1, &[far, beside]), [beside]);
    // The occupied tile stays a candidate, unlike with the filter 7.
    assert_eq!(pick(&mut b, 2, &[held, far]).len(), 2);
    // 2B332D0: nobody on a candidate and nobody in range leaves only the tile of the owner.
    let own = b.grid(owner);
    assert!(own != far && own != beside);
    let here = Targeting {
        range: RangeOptions {
            id: Some("0-1".into()),
            radius: -1.,
        },
        ..everywhere
    };
    b.reset_selector(&s, &here, None);
    assert!(
        b.search_range(&s, b.ability_position(owner))
            .unwrap()
            .is_empty()
    );
    assert_eq!(pick(&mut b, 1, &[far, beside]), [own]);
}

#[test]
fn pasngr_chains_from_one_enemy_only_to_those_around_it() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let (first, second) = two_enemies(&mut b);
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_chr_pasngr_s3",
        2065526691827095997,
    );
    let mut board = crate::engine::Blackboard::default();
    board.put(
        "chain.max_target",
        crate::engine::BlackboardValue::Number(9.),
    );
    let mut by = Targeting {
        ability: None,
        board: std::sync::Arc::new(board),
        purpose: 0,
        range: RangeOptions {
            id: None,
            radius: -1.,
        },
    };
    b.reset_selector(&s, &by, None);
    let find = |b: &mut BattleController, x: f32| {
        b.set_position(first, (2., 1.));
        b.set_position(second, (x, 1.));
        b.find_targets_at(&s, (3., 1.), None).unwrap()
    };
    let near = find(&mut b, 3.);
    assert!(near.len() == 2 && near.contains(&first) && near.contains(&second));
    // Both are in the first range, but the second circle is around the one chosen.
    assert_eq!(find(&mut b, 4.).len(), 1);
    // `_maxNum` without the key.
    by.board = Default::default();
    b.reset_selector(&s, &by, None);
    assert_eq!(find(&mut b, 3.).len(), 1);
}

/// 2B50B54: enemy_1563_fthlgj asks for who blocks it, not for anybody that blocks.
#[test]
fn b3_fthlgj_accepts_only_its_own_blocker() {
    let (mut b, first, second) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1563_fthlgj",
        -6854824363080096062,
    );
    let class = b.selector(&s).class.clone();
    class.bound(&mut b, &s);
    b.release_from_blocker(owner);
    let found = |b: &mut BattleController| {
        let ids = [first, second];
        ids.into_iter()
            .filter(|&id| b.validates(&s, id))
            .collect::<Vec<_>>()
    };
    assert!(found(&mut b).is_empty());
    b.enemy_mut(owner).blocker = crate::engine::ObjectPtr::new(&b, second);
    assert_eq!(found(&mut b), [second]);
}

/// 2B2EAB8 keeps the tiles of characters that the options take, 2B300F0 the empty ones in an order of the battle's.
#[test]
fn b3_fthlgj_filters_tiles_by_their_character() {
    let (mut b, id, _) = edited_neighbours(|_| {});
    let owner = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(&mut b, owner, "enemy/enemy_1563_fthlgj", 9269692860524226);
    let class = b.selector(&s).class.clone();
    class.bound(&mut b, &s);
    let targeting = b.targeting(b.unit(id).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    let at = b.grid(id);
    let free: Vec<_> = b.all_tiles().filter(|&g| b.bottom(g).is_none()).collect();
    let mut tiles = vec![free[0], at, free[1]];
    let filter = |number| crate::parts::tile_filters(number).unwrap().shorten;
    let all = tiles.clone();
    filter(1)(&mut b, &s, &mut tiles);
    assert_eq!(tiles, [at]);
    let drawn = b.random_imp().drawn;
    let mut tiles = all.clone();
    filter(21)(&mut b, &s, &mut tiles);
    // Two are left, and the last item of all takes no draw.
    assert_eq!(b.random_imp().drawn, drawn + 1);
    tiles.sort_by_key(|&g| free.iter().position(|&own| own == g));
    assert_eq!(tiles, [free[0], free[1]]);
    b.unit_mut(id).side = crate::entity::BattleSide::Enemy;
    let mut tiles = all;
    filter(1)(&mut b, &s, &mut tiles);
    assert!(tiles.is_empty());
}

/// 2B0AEF4: the most resistance first, and among equals the hatred.
#[test]
fn oblvns_seeks_the_highest_resistance_first() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let key = "projectile/projectile_chr_oblvns_s3_phy";
    let s = selector(&mut b, a, key, 624954705620235638);
    let class = b.selector(&s).class.clone();
    let mut first = |res: [i32; 2]| {
        for (id, res) in [a, c].into_iter().zip(res) {
            b.overwrite_raw(id, Attribute::Res, Fp::from(res), true);
        }
        [vec![a, c], vec![c, a]].map(|mut found| {
            class.post_filter(&mut b, &s, &mut found);
            found[0]
        })
    };
    assert_eq!(first([30, 20]), [a, a]);
    assert_eq!(first([20, 30]), [c, c]);
    let [one, other] = first([30, 30]);
    assert_eq!(one, other);
}

/// 2A9D5C0 on main_01-01: three steps over lowland, from a tile that need not be one. 2A9D290: only an update sees
/// that a tile has changed, and the boxes stay where they are on the map when she turns.
#[test]
fn leizi2_range_runs_along_the_lowland() {
    let key = "character/char_1043_leizi2";
    let (b, on_road, above) = edited_neighbours(|_| {});
    let sorted = |mut tiles: Vec<crate::stage::GridPosition>| {
        tiles.sort_unstable_by_key(|at| (at.row, at.col));
        tiles
            .into_iter()
            .map(|at| (at.row, at.col))
            .collect::<Vec<_>>()
    };
    let road = |cols: std::ops::RangeInclusive<i32>| cols.map(|col| (3, col)).collect::<Vec<_>>();
    let joined = |parts: [&[(i32, i32)]; 3]| parts.concat();
    let options = RangeOptions {
        id: None,
        radius: -1.,
    };
    // (3, 5) is on the road, (4, 5) on the wall above it.
    for (id, all, cut) in [
        (
            on_road,
            joined([&[(0, 5), (1, 5), (2, 5)], &road(2..=8), &[(4, 4), (5, 4)]]),
            joined([&[(0, 5), (1, 5), (2, 5)], &road(5..=8), &[]]),
        ),
        (
            above,
            joined([
                &[(1, 5), (2, 5)],
                &road(3..=7),
                &[(4, 4), (4, 5), (5, 4), (6, 4)],
            ]),
            joined([
                &[(1, 5), (2, 5)],
                &road(5..=7),
                &[(4, 4), (4, 5), (5, 4), (6, 4)],
            ]),
        ),
    ] {
        let mut b = b.clone();
        let s = selector(&mut b, id, key, -5467049662254557170);
        let range = b.selector(&s).range.clone().unwrap();
        b.reset_range(&range, &options, &Default::default());
        let at = b.grid(id).center();
        let reached = |b: &BattleController| sorted(b.grid_range(&range).tiles(b, at));
        assert_eq!(reached(&b), all);
        let gap = crate::stage::GridPosition { row: 3, col: 4 };
        b.tile_mut(gap).highland = true;
        assert_eq!(reached(&b), all);
        b.unit_mut(id).direction = 0;
        b.update_range_options(&range, &options);
        assert_eq!(reached(&b), cut);
    }
}

/// InfiniteLineRange 2AAA0BC on main_01-01, whose longer side has 9 tiles: that of skchr_yu_3 lies across the way
/// its unit faces, and that of fartth runs from its tile to the front.
#[test]
fn a_line_range_crosses_the_map_as_its_unit_faces() {
    let options = RangeOptions {
        id: None,
        radius: -1.,
    };
    let column = |rows: std::ops::RangeInclusive<i32>| rows.map(|row| (row, 5)).collect::<Vec<_>>();
    let road = |cols: std::ops::RangeInclusive<i32>| cols.map(|col| (3, col)).collect::<Vec<_>>();
    for (key, path, up, right) in [
        (
            "skill/skchr_yu_3",
            -6397724126329353932,
            road(0..=8),
            column(0..=6),
        ),
        (
            "character/char_430_fartth",
            174497351656964755,
            column(3..=6),
            road(5..=8),
        ),
    ] {
        for (direction, expected) in [(0, up), (1, right)] {
            let (mut b, id, _) = edited_neighbours(|_| {});
            b.unit_mut(id).direction = direction;
            let s = selector(&mut b, id, key, path);
            let range = b.selector(&s).range.clone().unwrap();
            b.reset_range(&range, &options, &Default::default());
            let at = b.grid(id).center();
            let mut tiles = b.grid_range(&range).tiles(&b, at);
            tiles.sort_unstable_by_key(|at| (at.row, at.col));
            let tiles: Vec<_> = tiles.into_iter().map(|at| (at.row, at.col)).collect();
            assert_eq!(tiles, expected, "{key} {direction}");
        }
    }
}

/// 2B0E870: whom nobody can heal is no target, although the options take them. Only Mon3tr is spared.
#[test]
fn kalts2_leaves_out_the_heal_free_except_mon3tr() {
    let key = "token_10002_kalts_mon3tr";
    for (free, mon3tr, kept) in [(false, false, 2), (true, false, 1), (true, true, 2)] {
        let (mut b, a, c) = edited_neighbours(|run| {
            if mon3tr {
                run.squad[1].member.character = key.into();
            }
        });
        let s = selector(
            &mut b,
            a,
            "character/char_1052_kalts2",
            -6437282102345179553,
        );
        for id in [a, c] {
            b.unit_mut(id).hp = Fp::from(1);
        }
        if free {
            let buff = Buff {
                key: "free".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![crate::entity::Flag::HealFree],
            };
            b.add_buff(c, None, buff).unwrap();
        }
        let attack = b.unit(a).modes[0].attack.clone().unwrap();
        let mut targeting = b.targeting(&attack);
        targeting.range.id = Some("x-4".into());
        b.reset_selector(&s, &targeting, None);
        b.selector_mut(&s).given.most = 9;
        let at = b.ability_position(a);
        let found = b.find_targets_at(&s, at, None).unwrap();
        assert_eq!(found.len(), kept, "{free} {mon3tr}");
        assert_eq!(found.contains(&c), !free || mon3tr);
    }
}

/// 2B1E09C: only characters, by the damage in the recorder; without it neither an order nor its limit of one.
#[test]
fn mirbst_throws_at_who_has_hurt_it_most() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let s = selector(
        &mut b,
        enemy,
        "enemy/enemy_1571_mirbst",
        -5287079986135213259,
    );
    b.selector_mut(&s).given.most = 9;
    let class = b.selector(&s).class.clone();
    let chosen = |b: &mut BattleController| {
        let mut found = vec![enemy, c, a];
        class.post_filter(b, &s, &mut found);
        found
    };
    let all = chosen(&mut b);
    assert!(all.len() == 2 && !all.contains(&enemy));
    let key = "mirbst_a[record_damage]";
    mark(&mut b, enemy, key);
    let buff = b
        .enabled_buffs(enemy, key, crate::engine::By::Anyone)
        .next()
        .unwrap();
    let board = b.unit(enemy).buffs.board(buff.uid).cloned();
    for (id, damage) in [(a, 20.), (c, 30.), (a, 40.)] {
        b.write(
            board.as_ref(),
            &b.instance_uid(id).to_string(),
            crate::engine::BlackboardValue::Number(damage),
        );
        assert_eq!(chosen(&mut b), [id]);
    }
}

/// 2B04CF0 and 2B0A2F4: who does not count for the order is left out, and draws a number all the same.
#[test]
fn chyue_and_whitw2_leave_out_who_walks() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let (first, second) = two_enemies(&mut b);
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    assert!([first, second].iter().all(|&id| b.moves_by_itself(id)));
    let up = Buff {
        key: "up".into(),
        flags: vec![crate::entity::Flag::Levitate],
        modifiers: vec![],
        lifetime: None,
    };
    for (key, path, draws) in [
        ("skill/skchr_chyue_2", -3367423628498580922, 0),
        ("character/char_1038_whitw2", 7723503446556049725, 2),
    ] {
        let mut b = b.clone();
        let s = selector(&mut b, owner, key, path);
        b.selector_mut(&s).given.most = 9;
        let pick = |b: &mut BattleController| {
            let drawn = b.random_imp().drawn;
            let mut found = vec![first, second];
            b.selector(&s).class.clone().post_filter(b, &s, &mut found);
            assert_eq!(b.random_imp().drawn, drawn + draws, "{key}");
            found
        };
        assert_eq!(pick(&mut b), [], "{key}");
        b.add_buff(second, None, up.clone()).unwrap();
        b.on_tick(|_, _| {});
        assert_eq!(pick(&mut b), [second], "{key}");
    }
}

/// 2AB91E4: around its owner, wherever the search was asked for.
#[test]
fn chen3_searches_around_herself() {
    let (mut b, a, _) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "skill/skchr_chen3_2", 3377923208129189322);
    let mut targeting = b.targeting(b.unit(a).modes[0].attack.as_ref().unwrap());
    targeting.range.id = Some("x-1".into());
    b.reset_selector(&s, &targeting, None);
    b.selector_mut(&s).given.most = 9;
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let own = b.ability_position(a);
    let away = (own.0, own.1 - 3.);
    for (at, found) in [(own, vec![enemy]), (away, vec![])] {
        b.enemy_mut(enemy).place(at);
        b.on_tick(|_, _| {});
        assert_eq!(b.find_targets_at(&s, away, None), Some(found));
    }
}

/// 2ABEBC8: the enemy whose instance UID the board of the ability names. Without a number everyone stays.
#[test]
fn the_tower_shoots_at_the_one_it_was_told() {
    let (mut b, a, _) = edited_neighbours(|_| {});
    let (first, second) = two_enemies(&mut b);
    let key = "token/token_10053_radian_tower3";
    let s = selector(&mut b, a, key, -263155587011366001);
    b.selector_mut(&s).given.most = 9;
    let attack = b.unit(a).modes[0].attack.clone().unwrap();
    b.selector_mut(&s).ability = Some(attack.clone());
    let board = b.ability(&attack).board.clone();
    let uid = b.instance_uid(second).to_string();
    for (text, expected) in [
        (None, vec![first, second]),
        (Some("none".to_owned()), vec![first, second]),
        (Some(uid), vec![second]),
        (Some("1".to_owned()), vec![]),
    ] {
        if let Some(text) = &text {
            let text = crate::engine::BlackboardValue::String(text.clone());
            b.write(Some(&board), "atk_target_uid", text);
        }
        let mut found = vec![first, second];
        let class = b.selector(&s).class.clone();
        class.post_filter(&mut b, &s, &mut found);
        found.sort_by_key(|&id| id != first);
        assert_eq!(found, expected, "{text:?}");
    }
}

/// 2B2EBE4: the order around the point, for each way the owner faces, and what stays without one.
#[test]
fn angel2_ranks_the_tiles_around_the_point() {
    use crate::parts::node::angel2::DeployPoint;
    let (mut b, id, other) = edited_neighbours(|_| {});
    let key = "character/char_1041_angel2";
    let s = selector(&mut b, id, key, -5105766862556502801);
    let grid = |row, col| crate::stage::GridPosition { row, col };
    let all: Vec<_> = b.all_tiles().filter(|&g| b.bottom(g).is_none()).collect();
    let rank = |b: &mut BattleController, most| {
        b.selector_mut(&s).given.most = most;
        let mut tiles = all.clone();
        tiles.push(b.grid(other));
        (crate::parts::tile_filters(36).unwrap().shorten)(b, &s, &mut tiles);
        tiles
    };
    // 2B2EC5C: no point is there, so not even the limit counts.
    assert_eq!(rank(&mut b, 1), all);
    let mid = grid(2, 3);
    let share = |b: &mut BattleController, at: crate::stage::GridPosition| {
        let point = b.extra_data.insert(Box::new(DeployPoint(at.center())));
        let c = b.card_of(id).unwrap();
        b.card_shared(c).extra = Some(point);
    };
    share(&mut b, mid);
    let (up, right, down, left) = (grid(3, 3), grid(2, 4), grid(1, 3), grid(2, 2));
    for (way, expected) in [
        (0, [mid, down, left, right, up]),
        (1, [mid, left, up, down, right]),
        (2, [mid, up, right, left, down]),
        (3, [mid, right, down, up, left]),
    ] {
        b.unit_mut(id).direction = way;
        assert_eq!(rank(&mut b, 9), expected, "{way}");
        assert_eq!(rank(&mut b, 1), [mid]);
    }
    share(&mut b, grid(-1, 3));
    assert_eq!(rank(&mut b, 1), all);
}

/// The validators of skchr_aglna2_3: 2B5097C, 2B53578 and 2B4D058.
#[test]
fn a_character_is_asked_for_its_blocking_and_its_shared_value() {
    use crate::engine::{BlackboardValue::Number, Validator};
    use crate::read::{Field, Log};
    use crate::stage::map::MotionMode;
    use serde_json::{Value, json};
    let read = |key: &str, mut fields: Value| -> Validator {
        fields["_targetOptions"] = json!({
            "targetSide": "ALL", "targetMotion": "ALL", "targetCategory": "DEFAULT",
            "enableAdvancedOptions": false, "ignoreTargetFree": false,
            "onlyIgnoreSomeOfTargetFreeCase": false, "abnormalFlag": "E_NUM",
            "abnormalCombo": "E_NUM", "ignoreAllyTargetFree": false, "ignoreHealFree": false,
            "ignoreMotionMode": false, "ignoreTargetSide": false,
            "excludeSomeAbnormalFlags": false, "excludeAbnormalFlag": "E_NUM",
            "containSomeAbnormalFlags": false, "containAbnormalFlag": "E_NUM",
            "excludedBuffKeys": null, "purposeMask": "NONE", "professionMask": "NONE",
            "checkUnitType": false, "unitTypeMask": "NONE",
        });
        let class = crate::parts::find(crate::parts::VALIDATORS, key).unwrap();
        let path = std::path::Path::new("test");
        Log::load(|log| class(&mut Field::root(log, path, &fields).object()?)).unwrap()
    };
    let (mut b, owner, _) = edited_neighbours(|_| {});
    for _ in 0..1500 {
        if !b.unit(owner).block.list.is_empty() {
            break;
        }
        b.on_tick(|_, _| {});
    }
    let enemy = b.unit(owner).block.list[0].enemy;
    let mode = b.unit(owner).mode;
    let a = b.unit(owner).modes[mode].attack.clone().unwrap();
    let takes = |b: &mut BattleController, v: &Validator, id| {
        b.ability_mut(&a).validators = Default::default();
        b.set_validator(&a, v);
        b.validator_takes(v, &a, id, false)
    };
    let blocking = read("IsCharacterBlockingValidator", json!({}));
    let ground = read("TargetBlockModeValidator", json!({"_blockMode": 0}));
    let high = read("TargetBlockModeValidator", json!({"_blockMode": 1}));
    assert!(takes(&mut b, &blocking, owner));
    assert!(!takes(&mut b, &blocking, enemy));
    for (mode, low) in [(MotionMode::Walk, true), (MotionMode::Fly, false)] {
        b.unit_mut(owner).block.mode = mode;
        assert_eq!(takes(&mut b, &ground, owner), low);
        assert_eq!(takes(&mut b, &high, owner), !low);
    }
    assert!(!takes(&mut b, &ground, enemy) && !takes(&mut b, &high, enemy));
    b.unit_mut(owner).block.list.clear();
    assert!(!takes(&mut b, &blocking, owner));

    let shared = read(
        "CharacterSharedBlackboardValueValidator",
        json!({
            "_blackboardKey": "aglna2_respawn", "_valueToCompare": 0.0,
            "_valueToCompareKey": "value", "_condType": 4,
        }),
    );
    // A key that is not there is zero.
    assert!(takes(&mut b, &shared, owner));
    assert!(!takes(&mut b, &shared, enemy));
    b.shared_data(owner).put("aglna2_respawn", Number(1.));
    assert!(!takes(&mut b, &shared, owner));
    // The board of the ability names what to compare with (2B4CF48).
    let board = b.ability(&a).board.clone();
    b.write(Some(&board), "value", Number(1.));
    assert!(takes(&mut b, &shared, owner));
}

const SFSUI: &str = "enemy/enemy_1526_sfsui";
/// Two operators and the boss that looks for them, with one of its selectors.
fn sfsui(path: i64) -> (BattleController, [InstanceId; 3], SelectorRef) {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = b.enemies().next().unwrap().0;
    let s = selector(&mut b, owner, SFSUI, path);
    b.selector_mut(&s).given.most = 2;
    (b, [a, c, owner], s)
}
fn left(b: &mut BattleController, s: &SelectorRef, mut found: Vec<InstanceId>) -> Vec<InstanceId> {
    b.selector(s).class.clone().post_filter(b, s, &mut found);
    found
}

/// The offset of all of them is (1, 1), and the operators are on (3, 5), which is lowland, and (4, 5).
#[test]
fn b5_sfsui_prefers_columns_only_among_the_wanted_buildable_type() {
    let (mut b, [a, c, owner], s) = sfsui(2377651708017712704);
    for (id, buildable) in [(a, 1), (c, 1)] {
        b.character_mut(id).build_condition.buildable = buildable;
    }
    // Level with the point is the upper one, and both are in its column.
    b.set_position(owner, (3., 3.));
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
    b.set_position(owner, (3., 2.));
    assert_eq!(left(&mut b, &s, vec![c, a]), [a, c]);
    // Without the type somebody comes after all that have it.
    b.character_mut(a).build_condition.buildable = 2;
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
    // Then only the hatred counts.
    b.character_mut(c).build_condition.buildable = 2;
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(left(&mut b, &s, vec![c, a]), [a, c]);
    b.unit_mut(a).overwrite(Attribute::TauntLevel, Fp::from(-1));
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
}

#[test]
fn b5_sfsui_measures_the_distance_and_adds_256_without_the_type() {
    let (mut b, [a, c, owner], s) = sfsui(4791319876694187584);
    for id in [a, c] {
        b.character_mut(id).build_condition.buildable = 2;
    }
    b.set_position(owner, (3., 4.));
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
    b.set_position(owner, (3., 1.));
    assert_eq!(left(&mut b, &s, vec![c, a]), [a, c]);
    // The distance still orders those without it, which the kind by columns leaves to the hatred.
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.character_mut(a).build_condition.buildable = 1;
    b.character_mut(c).build_condition.buildable = 1;
    assert_eq!(left(&mut b, &s, vec![c, a]), [a, c]);
    b.character_mut(c).build_condition.buildable = 2;
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
    b.selector_mut(&s).given.most = 1;
    assert_eq!(left(&mut b, &s, vec![a, c]), [c]);
}

#[test]
fn b5_sfsui_cuts_first_whoever_has_not_been_cut() {
    let (mut b, [a, c, owner], s) = sfsui(-3118660670653653440);
    for id in [a, c] {
        b.character_mut(id).build_condition.buildable = 1;
    }
    b.set_position(owner, (3., 2.));
    assert_eq!(left(&mut b, &s, vec![c, a]), [a, c]);
    let cut = Buff {
        key: "sfsui_power_slash_debuff".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    b.add_buff(a, None, cut).unwrap().unwrap();
    assert_eq!(left(&mut b, &s, vec![a, c]), [c, a]);
}

fn cells(b: &mut BattleController, s: &SelectorRef) -> Vec<(i32, i32)> {
    let tiles = b.find_tiles_at(s, (0., 0.));
    tiles.into_iter().map(|at| (at.row, at.col)).collect()
}

#[test]
fn b5_sfsui_takes_the_lowland_of_the_second_column_to_its_right() {
    let (mut b, [.., owner], s) = sfsui(6808672791641071168);
    b.set_position(owner, (2., 3.));
    let map = b.map();
    let (height, width) = (map.height as i32, map.width as i32);
    let expected: Vec<_> = (0..height)
        .filter(|&row| !b.tile(crate::stage::GridPosition { row, col: 4 }).highland)
        .map(|row| (row, 4))
        .collect();
    assert!(!expected.is_empty() && expected.len() < height as usize);
    let class = b.selector(&s).class.clone();
    assert!(class.finds_tiles() && !class.is_tile_selector());
    assert_eq!(cells(&mut b, &s), expected);
    b.set_position(owner, (width as f32 - 1., 3.));
    assert!(cells(&mut b, &s).is_empty());
}

#[test]
fn b5_sfsui_goes_right_until_an_operator_or_from_no_highland() {
    use crate::stage::GridPosition;
    let (mut b, [a, _, owner], s) = sfsui(2069231303352262208);
    // Two columns to the right of (3, 1), in the row of the first operator and the two around it.
    let width = b.map().width as i32;
    b.set_position(owner, (1., 3.));
    let row = |b: &mut BattleController, s: &SelectorRef, row| {
        let tiles = cells(b, s).into_iter();
        tiles
            .filter(|at| at.0 == row)
            .map(|at| at.1)
            .collect::<Vec<_>>()
    };
    for col in 3..width {
        b.tile_mut(GridPosition { row: 3, col }).highland = false;
    }
    assert_eq!(row(&mut b, &s, 3), [3, 4]);
    // Neither one that is not of the default category nor one of its own side ends the row; the latter keeps its tile.
    b.character_mut(a).category = 2;
    let whole: Vec<_> = (3..width).collect();
    assert_eq!(row(&mut b, &s, 3), whole);
    let side = b.unit(a).side;
    b.unit_mut(a).side = b.unit(owner).side;
    let without: Vec<_> = (3..width).filter(|&col| col != 5).collect();
    assert_eq!(row(&mut b, &s, 3), without);
    b.unit_mut(a).side = side;
    // Only the first tile must be lowland.
    b.tile_mut(GridPosition { row: 3, col: 4 }).highland = true;
    assert_eq!(row(&mut b, &s, 3), whole);
    b.tile_mut(GridPosition { row: 3, col: 3 }).highland = true;
    assert!(row(&mut b, &s, 3).is_empty());
}

/// The trigger of the token that the mandra calls asks its selector for tiles.
#[test]
fn b5_mandra_finds_every_tile_with_the_selector_of_the_input_alone() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1523_mandra",
        2381605633716693809,
    );
    let class = b.selector(&s).class.clone();
    assert!(class.finds_tiles() && class.finds_units() && !class.is_tile_selector());
    let mut tiles = vec![b.grid(other), b.grid(owner)];
    let before = tiles.clone();
    assert!(class.validates_tile(&b, b.selector(&s), tiles[0]));
    class.post_filter_tiles(&mut b, &s, &mut tiles);
    assert_eq!(tiles, before);
    // Of the units it still keeps the input alone.
    b.selector_mut(&s).input = Some(other);
    assert_eq!(left(&mut b, &s, vec![owner, other]), [other]);
}

/// 2B08DD4: cold, then neither, then frozen, and among equals the hatred.
#[test]
fn gnosis_heals_the_cold_first_and_the_frozen_last() {
    use crate::entity::Flag;
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(&mut b, a, "character/char_206_gnosis", 6808116061324404478);
    let class = b.selector(&s).class.clone();
    let first = |flags: [&[Flag]; 2]| {
        let mut b = b.clone();
        for (id, flags) in [a, c].into_iter().zip(flags) {
            let buff = crate::engine::Buff {
                key: "own".into(),
                lifetime: None,
                modifiers: vec![],
                flags: flags.to_vec(),
            };
            b.add_buff(id, None, buff).unwrap();
        }
        [vec![a, c], vec![c, a]].map(|mut found| {
            class.post_filter(&mut b, &s, &mut found);
            found[0]
        })
    };
    let (cold, frozen) = (&[Flag::Cold][..], &[Flag::Frozen][..]);
    assert_eq!(first([cold, &[]]), [a, a]);
    assert_eq!(first([&[], cold]), [c, c]);
    assert_eq!(first([frozen, &[]]), [c, c]);
    assert_eq!(first([&[], frozen]), [a, a]);
    assert_eq!(first([&[Flag::Cold, Flag::Frozen], &[]]), [c, c]);
    let [one, other] = first([&[], &[]]);
    assert_eq!(one, other);
}

/// 2B2F2F8: nothing but the tile of the owner goes, in the order found and without a draw.
#[test]
fn a_tile_filter_leaves_out_only_the_root_of_its_owner() {
    let (mut b, id, other) = edited_neighbours(|_| {});
    let s = selector(&mut b, id, "enemy/enemy_6029_solzac", -5338379210563737465);
    let class = b.selector(&s).class.clone();
    class.bound(&mut b, &s);
    let targeting = b.targeting(b.unit(id).modes[0].attack.as_ref().unwrap());
    b.reset_selector(&s, &targeting, None);
    let free = crate::stage::GridPosition { row: 1, col: 1 };
    let (own, next) = (b.grid(id), b.grid(other));
    let drawn = b.random_imp().drawn;
    let mut tiles = vec![next, own, free];
    (crate::parts::tile_filters(34).unwrap().shorten)(&mut b, &s, &mut tiles);
    assert_eq!(tiles, [next, free]);
    assert_eq!(b.random_imp().drawn, drawn);
}

/// 2ABAD94-2ABADF4: whoever could not walk to the doll is not drawn to it.
#[test]
fn an_enemy_that_cannot_come_to_the_owner_is_not_found() {
    use crate::stage::map::MotionMode;
    let (mut b, id, other) = edited_neighbours(|_| {});
    let key = "projectile/projectile_token_phatm2_encdool";
    let s = selector(&mut b, id, key, -7319848684153398234);
    let class = b.selector(&s).class.clone();
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut found = |motion, at: crate::stage::GridPosition| {
        b.enemy_mut(enemy).motion = motion;
        b.set_position(enemy, at.center());
        let mut found = vec![enemy];
        class.post_filter(&mut b, &s, &mut found);
        !found.is_empty()
    };
    let road = crate::stage::GridPosition { row: 3, col: 6 };
    let wall = crate::stage::GridPosition { row: 4, col: 5 };
    assert!(found(MotionMode::Walk, road));
    assert!(!found(MotionMode::Walk, wall));
    assert!(found(MotionMode::Fly, wall));
    assert_eq!(b.grid(other), wall);
}

/// 2ABA9A0, 2ABAC5C: ncrmcr sacrifices only who has the key on the board of the skill. Without one the key is that of
/// the prefab, here an empty one and so nobody's. The one of achunt excludes who has its key.
#[test]
fn a_selector_takes_or_excludes_the_enemies_of_its_key() {
    use crate::engine::{Blackboard, BlackboardValue};
    let (b, _, _) = edited_neighbours(|_| {});
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let own = b.unit_key(enemy).to_owned();
    for (key, path, includes) in [
        ("enemy/enemy_1536_ncrmcr", -664950610058187703, true),
        ("enemy/enemy_9017_achunt", -6751400603665370972, false),
    ] {
        let mut b = b.clone();
        if !includes {
            mark(&mut b, enemy, "achunt_mark_by_boss");
        }
        let s = selector(&mut b, enemy, key, path);
        let class = b.selector(&s).class.clone();
        let mut found = |key: Option<&str>| {
            let mut board = Blackboard::default();
            if let Some(key) = key {
                board.put("enemy_key", BlackboardValue::String(key.into()));
            }
            class.set_data(&mut b.selector_mut(&s).own, &board);
            let mut found = vec![enemy];
            class.post_filter(&mut b, &s, &mut found);
            !found.is_empty()
        };
        assert_eq!(found(Some(&own)), includes);
        assert_eq!(found(Some("enemy_1288_duskls")), !includes);
        assert_eq!(found(Some(&own)), includes);
        assert_eq!(found(None), !includes);
    }
}
