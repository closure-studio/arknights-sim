use super::{Faults, shipped::Shipped};
use crate::engine::{
    Attribute, BattleController, Buff, Flag, Fp, InstanceId, RangeOptions, SelectorRef,
    TargetOptions, Validator, edited_neighbours,
};
use crate::entity::{Searches, Targeting};
use crate::stage::map::MotionMode;
use serde_json::{Value, json};

fn selector(
    b: &mut BattleController,
    owner: InstanceId,
    key: &str,
    path: i64,
    changes: &[(&str, Value)],
) -> SelectorRef {
    let mut searches = Searches::default();
    let slot = Shipped::sample(key, changes, |_, _, h| {
        let tiles = h.components[&h.ids[&path]].name.ends_with("TileSelector");
        Faults::read(|f| Ok(super::selector(f, h, Some(path), tiles)?.set_up(&mut searches)))
            .unwrap()
    });
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let s = b.unit(owner).selectors[slot.0].clone();
    let targeting = Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: Some("0-1".into()),
            radius: -1.,
        },
    };
    b.reset_selector(&s, &targeting, None);
    s
}

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}
fn mark(b: &mut BattleController, id: InstanceId, key: &str, flags: Vec<Flag>) {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            flags,
            modifiers: vec![],
            lifetime: None,
        },
    )
    .unwrap()
    .unwrap();
}
fn pick(b: &mut BattleController, s: &SelectorRef, ids: &[InstanceId]) -> Vec<InstanceId> {
    let mut found = ids.to_vec();
    b.selector(s).class.clone().post_filter(b, s, &mut found);
    found
}
fn validator(key: &str, path: i64) -> Validator {
    Shipped::sample(key, &[], |_, _, h| {
        Faults::read(|f| {
            super::ability::read_validator(
                f,
                h,
                &h.components[&h.ids[&path]],
                None,
                &mut Vec::new(),
            )
        })
        .unwrap()
    })
}
fn takes(b: &mut BattleController, v: &Validator, owner: InstanceId, target: InstanceId) -> bool {
    let mut checks = vec![];
    v.set_data(&Default::default(), &mut checks);
    b.checks_take(
        v,
        &mut checks,
        &|b, o| Some(TargetOptions::bind(o, b, owner)),
        Some(owner),
        target,
        false,
    )
}

#[test]
fn resting_range_uses_the_aura_object_and_the_parent_of_an_enemy_circle() {
    for (key, class, inside, outside) in [
        (
            "character/char_391_rosmon",
            "RandomAuraAbility",
            (-32., 0.),
            (28., 0.),
        ),
        (
            "enemy/enemy_1152_dsurch",
            "CircleRange",
            (0., 2.5),
            (0., -1.5),
        ),
    ] {
        let data = Shipped::sample(key, &[], |_, _, h| {
            let c = h
                .components
                .values()
                .find(|c| super::short(c.name) == class)
                .unwrap();
            Faults::read(|f| {
                if class == "CircleRange" {
                    super::range(f, h, c.owner)
                } else {
                    super::touched(f, h, c, None)
                }
            })
            .unwrap()
        });
        let (mut b, owner, _) = edited_neighbours(|_| {});
        b.set_direction(owner, 0);
        let mut searches = Searches::default();
        let slot = searches.range(data);
        b.unit_mut(owner).searches = searches.into();
        b.set_up_searches(owner);
        let range = b.unit(owner).ranges[slot.0].clone();
        b.reset_range(
            &range,
            &RangeOptions {
                id: None,
                radius: -1.,
            },
            &Default::default(),
        );
        let (x, y) = b.ability_position(owner);
        assert!(b.range_holds(&range, (x + inside.0, y + inside.1)), "{key}");
        assert!(
            !b.range_holds(&range, (x + outside.0, y + outside.1)),
            "{key}"
        );
    }
}

#[test]
fn lisa_heal_aura_uses_the_two_boxes_of_its_child_selector() {
    use crate::engine::By;
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};

    let data = GameData::open(std::path::Path::new("data")).unwrap();
    let lisa = Member {
        card: 1,
        character: "char_358_lisa".into(),
        phase: 2,
        level: 90,
        favor: 0,
        potential: 0,
        skill: 2,
        skill_level: 10,
        skin: None,
        module: None,
    };
    let ally = Member {
        card: 2,
        character: "char_503_rang".into(),
        phase: 0,
        level: 1,
        skill: -1,
        skill_level: 0,
        ..lisa.clone()
    };
    let deploy = |card, col, row| Operation {
        stamp: (card as f32 / 30.).to_bits(),
        op: 0,
        card,
        tile: GridPosition { row, col },
        direction: 1,
    };
    for (row, inside) in [(2, true), (4, false)] {
        let input = Input {
            squad: vec![lisa.clone(), ally.clone()],
            operations: vec![deploy(1, 3, 2), deploy(2, 6, row)],
        };
        let mut run =
            Run::load(&data, "main_01-01", &super::shipped::LEVEL_INPUTS, &input).unwrap();
        run.initial = run.cap;
        let mut b = BattleController::new(0);
        b.start_game(run.into());
        for _ in 0..60 {
            b.on_tick(|_, _| {});
        }
        let [source, target] =
            [1, 2].map(|card| b.operators().find(|(_, m)| m.card == card).unwrap().0);
        let heals = |b: &BattleController| {
            b.enabled_buffs(target, "lisa_e_heal", By::Only(Some(source)))
                .count()
        };
        assert_eq!(heals(&b), 0);
        b.change_own_sp(source, Fp::from(b.skill(source).config.cost), true);
        assert!(b.op_trig_skill(source, false, false));
        for _ in 0..60 {
            b.on_tick(|_, _| {});
        }
        assert_eq!(b.unit(source).mode, 2);
        let heal = b.ability(b.unit(source).modes[2].attack.as_ref().unwrap());
        let range = b
            .selector(heal.selector.as_ref().unwrap())
            .range
            .as_ref()
            .unwrap();
        assert_eq!(b.grid_range(range).loaded.as_deref(), Some("y-8"));
        assert_eq!(b.range_shapes(range).len(), 2);
        assert_eq!(heals(&b), usize::from(inside), "ally at (+3, +{})", row - 2);
        assert_eq!(
            b.unit(target).get(Attribute::HpRecovery) > Fp::default(),
            inside
        );
        let own = heal.collider.as_ref().unwrap();
        assert_ne!(own, range);
        assert!(b.range_shapes(own).is_empty());
        assert_eq!(b.grid_range(range).solid(), None);
        assert!(b.switch_ability_mode(source, 0, true, false, false));
        assert_eq!(heals(&b), 0);
        assert_eq!(b.unit(target).get(Attribute::HpRecovery), Fp::default());
    }
}

/// 2A9BA08: the talent of `trap_075_bgarmn` sets the circle below its aura to `range_radius` 1; the prefab has 0.4.
#[test]
fn an_aura_has_the_radius_that_its_selector_gives_to_the_child_circle() {
    use crate::stage::{GameData, GridPosition, Input, Run};

    let data = GameData::open(std::path::Path::new("data")).unwrap();
    let run = Run::load(
        &data,
        "act19side_03",
        &super::shipped::LEVEL_INPUTS,
        &Input::default(),
    )
    .unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let device = b.bottom(GridPosition { row: 5, col: 8 }).unwrap();
    let mut parts = b.unit(device).attached.iter();
    let aura = parts.find(|a| b.ability(a).name == "AuraAbility").unwrap();
    let aura = aura.clone();
    let selector = b.ability(&aura).selector.clone().unwrap();
    assert_eq!(b.ability(&aura).collider, b.selector(&selector).range);
    // The first enemies of the stage pass at a distance of one tile, which 0.4 would never meet. The device itself
    // is inside all the time.
    let own = b.instance_uid(device);
    let met = (0..700).any(|_| {
        b.on_tick(|_, _| {});
        let rows = b.aura_rows(device);
        rows.iter().any(|row| {
            let crate::trace::Event::AuraEnd { targets, .. } = row else {
                return false;
            };
            targets.iter().any(|&(uid, _)| uid != own)
        })
    });
    assert!(met);
}

#[test]
fn b6_backstab_reads_the_candidates_rear_tile_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1185_nmekgt",
        -1259328252436158567,
        &[],
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    for id in [a, c] {
        b.unit_mut(id).direction = 1;
    }
    let rear = |mut at: crate::stage::GridPosition| {
        at.col -= 1;
        at
    };
    b.advanced_mask(rear(b.grid(a)), 8, true, false);
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.advanced_mask(rear(b.grid(c)), 8, true, false);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c, a]);
    b.unit_mut(c).direction = 3;
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
}

#[test]
fn b6_bonore_includes_the_same_line_but_only_within_the_offset() {
    let (mut b, owner, target) = edited_neighbours(|_| {});
    let v = validator("token/trap_125_bonore", -3875644230963153799);
    b.unit_mut(owner).direction = 1;
    assert!(takes(&mut b, &v, owner, target));
    b.unit_mut(owner).direction = 2;
    assert!(!takes(&mut b, &v, owner, target));
    let id = enemy(&b);
    b.unit_mut(id).side = b.unit(owner).side;
    let (x, y) = b.ability_position(owner);
    b.set_position(id, (x + 1., y - 1.));
    assert!(takes(&mut b, &v, owner, id));
    b.set_position(id, (x + 2., y - 1.));
    assert!(!takes(&mut b, &v, owner, id));
}

#[test]
fn b6_mousek_ranks_max_hp_before_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1509_mousek",
        5534424931305284921,
        &[],
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.unit_mut(c).hp = Fp::from(1);
    let max = b.unit(a).max_hp();
    b.unit_mut(c).overwrite(Attribute::MaxHp, max + Fp::from(1));
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.unit_mut(c).overwrite(Attribute::MaxHp, max);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn b6_dsmant_prefers_more_sanity_not_the_minimum_gauge() {
    use crate::entity::Element;
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_enemy_dsmant_s",
        -6165344945515587632,
        &[],
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(1));
    b.unit_mut(a).ep.set(Element::Fire, Fp::from(1));
    b.unit_mut(a).ep.set(Element::Sanity, Fp::from(100));
    b.unit_mut(c).ep.set(Element::Sanity, Fp::from(99));
    assert_eq!(pick(&mut b, &s, &[a, c]), [a]);
    b.unit_mut(c).ep.set(Element::Sanity, Fp::from(100));
    assert_eq!(pick(&mut b, &s, &[a, c]), [c]);
}

#[test]
fn w3_sorts_use_capacity_and_exclude_stuns() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    b.unit_mut(a).overwrite(Attribute::BlockCnt, Fp::from(3));
    b.unit_mut(c).overwrite(Attribute::BlockCnt, Fp::from(2));
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_2145_cadejo",
        -5189152512585137032,
        &[],
    );
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.unit_mut(a).overwrite(Attribute::BlockCnt, Fp::from(2));
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1022_dmage",
        6555588460083539341,
        &[],
    );
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    mark(&mut b, c, "stun", vec![Flag::StunnedNoAmplifyDamage]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    assert!(pick(&mut b, &s, &[c]).is_empty());
}

#[test]
fn w3_validators_check_live_units_and_their_root_tiles() {
    let (mut b, low, high) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let root = validator("enemy/enemy_1309_mhboar", -8687035367429690083);
    assert!(takes(&mut b, &root, id, low));
    assert!(!takes(&mut b, &root, id, high));
    let character = validator("character/char_4212_nasti", -6811677381383179945);
    assert!(takes(&mut b, &character, low, high));
    assert!(!takes(&mut b, &character, low, low));
    let tags = validator("character/char_4009_irene", 1236067826693205315);
    assert!(!takes(&mut b, &tags, low, id));
    b.enemy_mut(id).tags = vec!["seamonster".into()].into();
    assert!(takes(&mut b, &tags, low, id));
    let way = validator("character/char_4212_nasti", 7178361417577509207);
    b.enemy_mut(id).way = 2;
    assert!(takes(&mut b, &way, low, id));
    b.enemy_mut(id).way = 0;
    assert!(!takes(&mut b, &way, low, id));
}

#[test]
fn w3_validator_entries_have_independent_side_and_inversion() {
    let (mut b, owner, target) = edited_neighbours(|_| {});
    let key = "enemy/enemy_10016_sggint";
    let path = 598058282926809880;
    let s = selector(&mut b, owner, key, path, &[]);
    assert!(b.validates(&s, target));
    b.exclude_target(&s, target);
    assert!(!b.validates(&s, target));
    b.clear_excluded(&s);
    mark(&mut b, target, "enemy_sggint[block]", vec![]);
    assert!(!b.validates(&s, target));
    let id = enemy(&b);
    for (matched, ignore, expected) in [(0, 0, true), (1, 0, false), (1, 1, true)] {
        let settings = json!([[[0, -5752542510155357416i64], matched, ignore]]);
        let s = selector(
            &mut b,
            owner,
            key,
            path,
            &[("_validatorFilterSettings", settings)],
        );
        assert_eq!(b.validates(&s, id), expected);
    }
}

fn set_number(b: &mut BattleController, s: &SelectorRef, key: &str, value: f32) {
    let mut board = crate::engine::Blackboard::default();
    board.put(key, crate::engine::BlackboardValue::Number(value));
    b.read_selector_board(s, &board);
}

#[test]
fn w3_ansel_rolls_even_when_empty_and_bldsk_appends_self_after_shuffle() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        a,
        "character/char_212_ansel",
        -7984748191914207913,
        &[],
    );
    assert!(b.selector(&s).class.can_exclude());
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(5);
    b.unit_mut(c).hp = b.unit(c).max_hp() / Fp::from(2);
    let mut random = b.random_imp().clone();
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    set_number(&mut b, &s, "prob", 1.);
    assert!(pick(&mut b, &s, &[]).is_empty());
    assert_eq!(pick(&mut b, &s, &[c, a]), [a, c]);
    random.next();
    random.next();
    let s = selector(&mut b, a, "skill/skchr_bldsk_2", 5932946623601271549, &[]);
    assert!(b.selector(&s).range.is_some());
    assert_eq!(pick(&mut b, &s, &[a]), [a]);
    assert_eq!(pick(&mut b, &s, &[a, c]), [c, a]);
    assert_eq!(b.random_imp().next(), random.next());
}

#[test]
fn w3_hidden_limits_keep_their_own_geometry_and_chain_history_is_local() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    while !b.unit(c).located {
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
    let s = selector(
        &mut b,
        a,
        "character/char_4134_cetsyr",
        -113357077588508454,
        &[],
    );
    assert!(b.selector_contains(&s, b.ability_position(a), false));
    assert!(!b.selector_contains(&s, (100., 100.), false));
    assert!(b.find_targets(&s).unwrap().is_empty());
    let from = enemy(&b);
    for (repeat, expected) in [(0, vec![a, c]), (1, vec![a, c, a])] {
        let s = selector(
            &mut b,
            from,
            "projectile/projectile_leizi",
            -7247933102297145595,
            &[("_fixAllowRepetitionIfNoTarget", json!(repeat))],
        );
        set_number(&mut b, &s, "max_target", 3.);
        for _ in 0..2 {
            assert_eq!(
                b.find_targets_at(&s, b.ability_position(a), None).unwrap(),
                expected
            );
        }
    }
}

fn blocked_pair() -> (BattleController, InstanceId, InstanceId) {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    b.release_from_blocker(id);
    b.set_position(id, b.ability_position(owner));
    assert!(b.takes_blocker(owner, id));
    b.add_blockee(owner, id);
    assert_eq!(b.blocker(id), Some(owner));
    (b, owner, id)
}

#[test]
fn w3_blocked_search_and_enemy_blocker_read_the_live_relationship() {
    let (mut b, owner, id) = blocked_pair();
    let s = selector(
        &mut b,
        owner,
        "character/char_4039_horn",
        -6715448339084035197,
        &[],
    );
    let other = selector(
        &mut b,
        id,
        "enemy/enemy_10049_pcaptn",
        8243518343137425493,
        &[],
    );
    assert!(b.selector(&other).class.can_exclude());
    assert_eq!(b.find_targets(&s).unwrap(), [id]);
    assert!(b.selector_holds(&s, id));
    assert_eq!(
        b.find_targets_at(&other, (100., 100.), None).unwrap(),
        [owner]
    );
    b.release_from_blocker(id);
    assert!(!b.selector_holds(&s, id));
    assert!(b.find_targets(&s).unwrap().is_empty());
    assert!(
        b.find_targets_at(&other, (100., 100.), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn w3_blocked_search_accepts_an_invisible_but_not_an_invincible_blocker() {
    let (mut b, blocker, id) = blocked_pair();
    let s = selector(
        &mut b,
        id,
        "enemy/enemy_1557_trcerb",
        -1436714187351270437,
        &[],
    );
    assert_eq!(b.find_targets(&s).unwrap(), [blocker]);
    mark(&mut b, blocker, "invisible", vec![Flag::Invisible]);
    assert_eq!(b.find_targets(&s).unwrap(), [blocker]);
    mark(&mut b, blocker, "invincible", vec![Flag::Invincible]);
    assert!(b.find_targets(&s).unwrap().is_empty());
}

#[test]
fn w3_names_are_substrings_and_rest_filters_only_unblocked_targets() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let id = enemy(&b);
    for (key, expected) in [("201_moe", vec![owner]), ("201_MOE", vec![])] {
        let s = selector(
            &mut b,
            id,
            "enemy/enemy_1276_telex",
            3157177861073936012,
            &[("_filterID", json!(key))],
        );
        assert!(b.selector(&s).class.can_exclude());
        assert_eq!(pick(&mut b, &s, &[owner, other]), expected);
    }
    let s = selector(
        &mut b,
        owner,
        "character/char_362_saga",
        -2866180541724576699,
        &[],
    );
    assert!(b.selector(&s).class.can_exclude());
    assert_eq!(pick(&mut b, &s, &[id]), [id]);
    mark(&mut b, id, "cripple", vec![]);
    assert!(pick(&mut b, &s, &[id]).is_empty());
    b.hold(owner, &[id]);
    assert_eq!(b.find_targets(&s).unwrap(), [id]);
}

#[test]
fn w3_archetto_skips_invisible_targets_in_range() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let at = b.ability_position(id);
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_chr_archet_s1",
        8541221419317917970,
        &[],
    );
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [id]);
    mark(&mut b, id, "invisible", vec![Flag::Invisible]);
    assert!(!b.find_targets_at(&s, at, None).unwrap().contains(&id));
}

#[test]
fn w3_input_only_respects_the_prefabs_ignore_target_free() {
    for (key, path, ignores) in [
        ("enemy/enemy_1523_mandra", 2381605633716693809, false),
        ("enemy/enemy_6005_llstone", 3490540531585362667, true),
    ] {
        let (mut b, target, _) = edited_neighbours(|_| {});
        let owner = enemy(&b);
        let at = b.ability_position(target);
        let s = selector(&mut b, owner, key, path, &[]);
        assert_eq!(b.find_targets_at(&s, at, Some(target)).unwrap(), [target]);
        mark(&mut b, target, "invisible", vec![Flag::Invisible]);
        let found = b.find_targets_at(&s, at, Some(target)).unwrap();
        assert_eq!(found.contains(&target), ignores, "{key}");
    }
}

#[test]
fn w3_invalid_parameters_name_the_shipped_field() {
    for (key, path, field, bad) in [
        (
            "character/char_4212_nasti",
            7178361417577509207,
            "_motionMask",
            json!(4),
        ),
        (
            "character/char_4009_irene",
            1236067826693205315,
            "_isAnd",
            json!(2),
        ),
        (
            "character/char_212_ansel",
            -7984748191914207913,
            "_postFilter",
            json!(999),
        ),
        (
            "character/char_4039_horn",
            -6715448339084035197,
            "_maxTargetNum",
            json!(1.5),
        ),
        (
            "skill/skchr_bldsk_2",
            5932946623601271549,
            "_excludeSelf",
            json!(2),
        ),
        (
            "character/char_271_spikes",
            3821245705451242135,
            "_hasPriorAbnormalFlag",
            json!(2),
        ),
        (
            "enemy/enemy_1505_frstar",
            7712880139332712172,
            "_extraFilterTypeList",
            json!([2]),
        ),
        (
            "projectile/projectile_leizi",
            -7247933102297145595,
            "_maxTargetModifier",
            json!([0, 861001998431592197i64]),
        ),
    ] {
        Shipped::sample(key, &[(field, bad)], |_, _, h| {
            let component = &h.components[&h.ids[&path]];
            let errors = Faults::read(|f| {
                if component.name.ends_with("Validator") {
                    super::ability::read_validator(f, h, component, None, &mut Vec::new())?;
                } else {
                    super::selector(f, h, Some(path), component.name.ends_with("TileSelector"))?;
                }
                Ok(())
            })
            .unwrap_err();
            assert!(
                errors.iter().any(|(name, _)| name == field),
                "{key}: {errors:?}"
            );
        });
    }
}

#[test]
fn w3_dangling_selector_settings_report_the_entry() {
    let key = "enemy/enemy_10016_sggint";
    Shipped::sample(
        key,
        &[("_validatorFilterSettings", json!([[[0, 0], 1, 0]]))],
        |_, _, h| {
            let errors = Faults::read(|f| super::selector(f, h, Some(598058282926809880), false))
                .err()
                .unwrap();
            assert!(
                errors
                    .iter()
                    .any(|(field, _)| field == "_validatorFilterSettings[0].validator")
            );
        },
    );
}

#[test]
fn a6_cross_checks_owner_center_only_for_search_and_rush_uses_last_direction() {
    let (mut b, target, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let mut origin = b.grid(target);
    origin.col -= 1;
    let (x, y) = origin.center();
    b.set_position(id, (x, y));
    b.update_current_tile(id, true);
    let s = selector(
        &mut b,
        id,
        "enemy/enemy_2157_shadvr",
        -6782662415660626367,
        &[],
    );
    let r = b.selector(&s).range.clone().unwrap();
    let tiles = b.find_tiles_in_range(&r, (x, y));
    assert_eq!(tiles.len(), b.map().height + b.map().width - 1);
    assert_eq!(tiles.iter().filter(|&&t| t == origin).count(), 1);
    assert!(b.search_range(&s, (x, y)).unwrap().contains(&target));
    b.set_position(id, (x + 0.25, y));
    assert!(b.range_holds_target(&r, target));
    assert!(b.find_tiles_in_range(&r, (x, y)).is_empty());
    assert!(b.search_range(&s, (x, y)).unwrap().is_empty());

    let rush = selector(
        &mut b,
        id,
        "enemy/enemy_10258_dsjccs",
        2072177311605579925,
        &[],
    );
    for (dx, hit) in [(1., true), (-1., false)] {
        b.enemy_mut(id).last_direction = (dx, 0.);
        assert_eq!(
            b.search_range(&rush, (x, y)).unwrap().contains(&target),
            hit
        );
    }
}

#[test]
fn a6_throw_soil_keeps_occupied_trenches_and_sorts_only_the_cast() {
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let near = b.root_tile(other).unwrap();
    let far = b.all_tiles().find(|t| t.row == 0 && t.col == 0).unwrap();
    let cast = ("enemy/enemy_10257_dsjtsz", -5649948691900482925);
    let shot = (
        "projectile/projectile_enemy_dsjtsz_throw",
        4778156629046058394,
    );
    let pick = |b: &mut BattleController, (key, path), changes: &[(&str, Value)]| {
        let s = selector(b, owner, key, path, changes);
        let mut tiles = vec![far, near];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(b, &s, &mut tiles);
        tiles
    };
    b.tile_mut(far).key = "tile_trench".into();
    assert_eq!(pick(&mut b, cast, &[]), [far]);
    b.tile_mut(near).key = "tile_trench".into();
    let mut rng = b.random_imp().clone();
    assert_eq!(pick(&mut b, cast, &[]), [near]);
    assert_eq!(pick(&mut b, cast, &[("_alwaysSort", json!(0))]), [far]);
    assert_eq!(pick(&mut b, shot, &[]), [far]);
    assert_eq!(b.random_imp().next(), rng.next());
}

#[test]
fn b5_etlchi_ranks_blocked_and_range_targets_together_and_keeps_tiles() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let ranged = enemy(&b);
    let route = b
        .stage()
        .routes
        .level
        .iter()
        .flatten()
        .next()
        .unwrap()
        .clone();
    let held = b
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
        "character/char_4010_etlchi",
        2936788458692804558,
        &[],
    );
    let at = b.ability_position(ranged);
    assert_eq!(b.find_tiles(&s), [b.grid(owner)]);
    b.hold(owner, &[]);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [ranged]);
    b.hold(owner, &[held]);
    b.unit_mut(ranged).hp = Fp::from(2);
    for (hp, expected) in [(1, ranged), (3, held)] {
        b.unit_mut(held).hp = Fp::from(hp);
        assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [expected]);
    }
    b.selector_mut(&s).given.most = 3;
    b.hold(owner, &[held, ranged]);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [held, ranged]);
}

#[test]
fn b5_cjtaot_prefers_a_character_then_higher_hatred() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let other = enemy(&b);
    let s = selector(
        &mut b,
        other,
        "enemy/enemy_1562_cjtaot",
        -5805297551374690830,
        &[],
    );
    b.unit_mut(other)
        .overwrite(Attribute::TauntLevel, Fp::from(10));
    for (taunt, first) in [(-2, a), (2, c)] {
        b.unit_mut(c)
            .overwrite(Attribute::TauntLevel, Fp::from(taunt));
        assert_eq!(pick(&mut b, &s, &[other, a, c])[0], first);
    }
}

#[test]
fn b5_lydrty_excludes_mark_two_and_characters_independently() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1257_lydrty",
        -8146872416602796421,
        &[],
    );
    let occupied = b.grid(owner);
    let free = b
        .all_tiles()
        .find(|&at| b.bottom(at).is_none() && b.tile(at).key == b.tile(occupied).key)
        .unwrap();
    for (mask, want) in [(1, vec![free]), (2, vec![])] {
        b.mark_grid(free, mask);
        let mut tiles = vec![occupied, free];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(tiles, want);
        b.unmark_grid(free, mask);
    }
}

#[test]
fn w3_tile_filters() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let end = b
        .all_tiles()
        .find(|&at| &*b.tile(at).key == "tile_end")
        .unwrap();
    for flag in [0, 1] {
        let s = selector(
            &mut b,
            owner,
            "enemy/enemy_7054_xbsmi",
            5572237894066604017,
            &[("_ignoreBlackList", json!(flag))],
        );
        let mut tiles = vec![end];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(
            tiles.is_empty(),
            flag == 1,
            "2B3B498: false skips the blacklist"
        );
    }
    // MCGRAF_SKILL_3 (#46): stops before a highland tile ahead or falls back to the farthest.
    let s = selector(
        &mut b,
        owner,
        "skill/sktok_mcgraf",
        2893496192822870562,
        &[],
    );
    let orig = b.root_tile(owner).unwrap();
    let dir = b.unit(owner).direction;
    let (dr, dc) = match dir {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        _ => (0, -1),
    };
    let near = crate::stage::GridPosition {
        row: orig.row + dr,
        col: orig.col + dc,
    };
    let far = crate::stage::GridPosition {
        row: orig.row + 2 * dr,
        col: orig.col + 2 * dc,
    };
    if b.map().contains(near) && b.map().contains(far) {
        let mut tiles = vec![near, far];
        let far_highland = b.tile(far).highland;
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(tiles, vec![if far_highland { near } else { far }]);
        // Counterexample: flipping highland on the tile ahead changes the chosen tile.
        let mut flipped = b.tile(far).clone();
        let saved = flipped.clone();
        flipped.highland = !far_highland;
        b.try_tile(far, flipped, false);
        let mut tiles2 = vec![near, far];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles2);
        assert_eq!(tiles2, vec![if !far_highland { near } else { far }]);
        b.try_tile(far, saved, false);
    }
    let foe = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let enemy_s = selector(&mut b, foe, "skill/sktok_mcgraf", 2893496192822870562, &[]);
    let mut cleared = vec![orig];
    b.selector(&enemy_s)
        .class
        .clone()
        .post_filter_tiles(&mut b, &enemy_s, &mut cleared);
    assert!(cleared.is_empty(), "non-character owner clears candidates");
    let at = b.root_tile(owner).unwrap();
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    for (from, removed) in [(owner, true), (enemy, false)] {
        let s = selector(
            &mut b,
            from,
            "enemy/enemy_1505_frstar",
            7712880139332712172,
            &[],
        );
        let mut tiles = vec![at, end];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(!tiles.contains(&at), removed);
        assert!(tiles.contains(&end));
    }
    let key = "enemy/enemy_2123_dyjsww";
    let id = 339739611985193967;
    let empty = b
        .all_tiles()
        .find(|&at| {
            b.bottom(at).is_none() && !matches!(&*b.tile(at).key, "tile_end" | "tile_start")
        })
        .unwrap();
    for (name, other, expected) in [
        ("tile_end", empty, vec![end]),
        ("tile_start", empty, vec![]),
        ("tile_end", at, vec![end]),
    ] {
        let s = selector(
            &mut b,
            enemy,
            key,
            id,
            &[("_tileOrTokenIdListPreferred", json!([name]))],
        );
        let mut tiles = vec![other, end];
        let mut random = b.random_imp().clone();
        if other == empty {
            random.next();
        }
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(tiles, expected);
        assert_eq!(b.random_imp().next(), random.next());
    }
    Shipped::sample(key, &[("_tileSortType", json!(1))], |_, _, h| {
        let errors = Faults::read(|f| super::selector(f, h, Some(id), true))
            .err()
            .unwrap();
        assert!(errors.iter().any(|(field, _)| field == "_tileSortType"));
    });
}

/// 2B4CCFC: the buff is asked of the blocker, and nobody else than an enemy passes, whatever `_excludeKey` says.
#[test]
fn b2_closur_takes_the_enemies_that_her_friends_block() {
    use crate::engine::ObjectPtr;
    let key = "character/char_4228_closur";
    let v = validator(key, -3989557548788298222);
    let without = Shipped::sample(key, &[("_excludeKey", json!(1))], |_, _, h| {
        let c = &h.components[&h.ids[&-3989557548788298222]];
        Faults::read(|f| super::ability::read_validator(f, h, c, None, &mut Vec::new())).unwrap()
    });
    let (mut b, owner, friend) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let check = |b: &mut BattleController, target| {
        [&v, &without].map(|v| {
            let mut own = crate::entity::States::default();
            v.class.check(b, &mut own, Some(owner), target)
        })
    };
    b.enemy_mut(id).blocker = ObjectPtr::NULL;
    assert_eq!(check(&mut b, id), [false, true]);
    b.enemy_mut(id).blocker = ObjectPtr::new(&b, friend);
    assert_eq!(check(&mut b, id), [false, true]);
    // `_filterBuffSource`: from anybody but the owner it does not count.
    let mut other = b.clone();
    mark(&mut other, friend, "closur_friend", vec![]);
    assert_eq!(check(&mut other, id), [false, true]);
    let buff = Buff {
        key: "closur_friend".into(),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    };
    b.add_buff(friend, Some(owner), buff).unwrap();
    assert_eq!(check(&mut b, id), [true, false]);
    assert_eq!(check(&mut b, friend), [false, false]);
}

/// 2B33A2C: the nearest tile with somebody on it, else the farthest, and the own one in combat.
#[test]
fn b2_ulpia_throws_at_the_nearest_tile_with_a_target() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let key = "skill/skchr_ulpia_3";
    let s = selector(&mut b, owner, key, 3286683950489400794, &[]);
    let at = b.root_tile(owner).unwrap();
    let foe = enemy(&b);
    let tile = |n| crate::stage::GridPosition {
        row: at.row,
        col: at.col - n,
    };
    let ask = |b: &mut BattleController, s: &SelectorRef| {
        let mut tiles = vec![tile(1), tile(2), tile(3)];
        b.selector(s)
            .class
            .clone()
            .post_filter_tiles(b, s, &mut tiles);
        tiles
    };
    let place = |b: &mut BattleController, n| {
        b.set_position(foe, tile(n).center());
        b.update_current_tile(foe, true);
    };
    b.unit_mut(owner).block.list.clear();
    for id in b.enemies().map(|(id, _)| id).collect::<Vec<_>>() {
        b.set_position(id, (0., 0.));
        b.update_current_tile(id, true);
    }
    assert_eq!(ask(&mut b, &s), [tile(3)]);
    for n in [2, 1] {
        place(&mut b, n);
        assert_eq!(ask(&mut b, &s), [tile(n)]);
    }
    b.hold(owner, &[foe]);
    assert_eq!(ask(&mut b, &s), [at]);
    b.unit_mut(owner).block.list.clear();
    let other = selector(&mut b, foe, key, 3286683950489400794, &[]);
    assert!(ask(&mut b, &other).is_empty());
}

fn filtered(
    b: &mut BattleController,
    s: &SelectorRef,
    tiles: &[crate::stage::GridPosition],
) -> Vec<crate::stage::GridPosition> {
    let mut found = tiles.to_vec();
    let class = b.selector(s).class.clone();
    class.post_filter_tiles(b, s, &mut found);
    found
}

/// 2B318B4: the third skill of siege2 takes the first tile without a character, in the order that it finds them.
#[test]
fn a3_empty_tiles_stay_in_their_order_unless_the_nearest_is_wanted() {
    let (mut b, id, _) = edited_neighbours(|_| {});
    let own = b.grid(id);
    let mut free: Vec<_> = b.all_tiles().filter(|&g| b.bottom(g).is_none()).collect();
    let steps =
        |g: &crate::stage::GridPosition| (g.row - own.row).pow(2) + (g.col - own.col).pow(2);
    free.sort_by_key(steps);
    let (near, far) = (free[0], *free.last().unwrap());
    assert!(steps(&near) < steps(&far));
    let user = ("skill/skchr_siege2_3", -2101696823433779005);
    for (sort, taken) in [(0, far), (2, near)] {
        let s = selector(
            &mut b,
            id,
            user.0,
            user.1,
            &[
                ("_tileSortType", json!(sort)),
                ("_limitTargetNum", json!(1)),
            ],
        );
        assert_eq!(filtered(&mut b, &s, &[own, far, near]), [taken]);
    }
    // 2B32F94: an enemy leaves them as they are.
    let enemy = enemy(&b);
    let s = selector(&mut b, enemy, user.0, user.1, &[]);
    assert_eq!(filtered(&mut b, &s, &[own, far, near]), [own, far, near]);
}

/// 2B34B94: skchr_aglna2_3 goes where its operator could respawn, on any kind of buildable tile.
#[test]
fn a3_tiles_for_the_owner_to_respawn_on() {
    let (mut b, id, _) = edited_neighbours(|_| {});
    let user = ("skill/skchr_aglna2_3", -4035520441748146549);
    let mask = b.character(id).build_condition.buildable;
    let free: Vec<_> = b.all_tiles().filter(|&g| b.bottom(g).is_none()).collect();
    let [same, other, none] = [free[0], free[1], free[2]];
    // The other kind of ground, and none.
    for (at, kind) in [(same, mask), (other, !mask & 3), (none, 0)] {
        let tile = b.tile_mut(at);
        (tile.buildable, tile.conditions) = (kind, 0);
    }
    let own = b.grid(id);
    let all = [own, none, other, same];
    let s = selector(&mut b, id, user.0, user.1, &[]);
    assert_eq!(filtered(&mut b, &s, &all), [other, same]);
    // Another condition of the tile is not ignored.
    b.tile_mut(other).conditions = 1 << 20;
    assert_eq!(filtered(&mut b, &s, &all), [same]);
    b.tile_mut(other).conditions = 0;
    let strict = [("_ownerRespawnSelfBuildCheckParams", json!([0]))];
    let s = selector(&mut b, id, user.0, user.1, &strict);
    assert_eq!(filtered(&mut b, &s, &all), [same]);
    let enemy = enemy(&b);
    let s = selector(&mut b, enemy, user.0, user.1, &[]);
    assert_eq!(filtered(&mut b, &s, &all), []);
}

/// 2ABB014: skchr_aglna2_3 takes the flying enemies that its operator could block now, wherever they are.
#[test]
fn a3_enemies_that_the_owner_could_block() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let user = ("skill/skchr_aglna2_3", 6376155882545362571);
    let id = enemy(&b);
    b.release_from_blocker(id);
    b.enemy_mut(id).motion = MotionMode::Fly;
    b.enemy_mut(id).volume = 1;
    b.unit_mut(owner).block.mode = MotionMode::Fly;
    b.overwrite_raw(owner, Attribute::BlockCnt, Fp::from(1), true);
    let s = selector(&mut b, owner, user.0, user.1, &[]);
    assert_eq!(pick(&mut b, &s, &[id]), [id]);
    // 2BB248C: no room for it.
    b.enemy_mut(id).volume = 2;
    assert_eq!(pick(&mut b, &s, &[id]), []);
    b.enemy_mut(id).volume = 1;
    // 2B80320: its operator blocks on the ground.
    b.unit_mut(owner).block.mode = MotionMode::Walk;
    assert_eq!(pick(&mut b, &s, &[id]), []);
    let any = [("_checkOwnerCanBlockEnemy", json!(0))];
    let s = selector(&mut b, owner, user.0, user.1, &any);
    assert_eq!(pick(&mut b, &s, &[id]), [id]);
    b.unit_mut(owner).block.mode = MotionMode::Fly;
    // 2ABB12C: an enemy blocks nobody.
    let s = selector(&mut b, id, user.0, user.1, &[]);
    assert_eq!(pick(&mut b, &s, &[id]), []);
}
