//! Exercise the event nodes through the registry, independently of unrelated missing siblings.
use super::{
    BuffTable, Field, Log, Path, Templates, User,
    w2_tests::{talent, templates},
};
use crate::engine::{
    BattleController as Battle, Blackboard, BlackboardValue as V, By, Fp, InstanceId, Modifier,
    ObjectPtr,
    action::{ActionList, BUFF},
    context::Snapshot,
    edited_neighbours,
};
use crate::parts::NODES;
use crate::read::{LoadError, Table};
use crate::stage::{
    map::MotionMode,
    prefab::shipped::{LEVEL_INPUTS, pick},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::LazyLock};

mod a1;
mod a1_success;
mod a2;
mod a2_nodes;
mod a3;
mod a3_nodes;
mod a4;
mod a5;
mod a5_nodes;
mod a6;
mod aim;
mod angel2;
mod aphris;
mod b1;
mod b1_nodes;
mod b2;
mod b3;
mod b4;
mod b5;
mod b5_nodes;
mod b6;
mod b6_nodes;
mod by_card;
mod character_info;
mod dream;
mod durcar;
mod enemy_facing;
mod enemy_words;
mod grants;
mod halo2;
mod impact;
mod kalts2;
mod mcgraf;
mod next;
mod spatial;
mod stands;
mod svash2;
mod thorn2;
mod tile_lookup;
mod tiles_r4;
pub(in crate::parts) mod token_projectile;
mod trace;
mod values;
mod w3_r3;

const FILE: &str = "data/gamedata/battle/buff_template_data.json";
fn template(name: &str) -> Value {
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| TABLE.get(log, name)).unwrap().unwrap()
}
fn row(key: &str, name: &str) -> Value {
    pick(&template(key), name)
        .unwrap_or_else(|| panic!("{key}: {name}"))
        .clone()
}
fn load(nodes: Value) -> Result<ActionList, LoadError> {
    load_with_plan(nodes, &mut None)
}
fn load_with_plan(
    nodes: Value,
    plan: &mut Option<crate::stage::prefab::AnimationPlan>,
) -> Result<ActionList, LoadError> {
    load_among(&BTreeMap::new(), nodes, plan).0
}
/// Reads the nodes with the templates `raw` at hand, and gives those that they brought.
fn load_among(
    raw: &BTreeMap<String, Value>,
    nodes: Value,
    plan: &mut Option<crate::stage::prefab::AnimationPlan>,
) -> (
    Result<ActionList, LoadError>,
    BTreeMap<String, super::BuffTemplate>,
) {
    let root = Path::new("data/gamedata");
    let file = Path::new(FILE);
    let buffs = BuffTable::new(root);
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    t.animation = plan.take();
    let list = Log::load(|log| {
        t.ability_actions(
            Field::root(log, file, &nodes),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
        )
    });
    *plan = t.animation;
    (list, t.read)
}
#[test]
fn animator_exclude_key_nodes_are_registered() {
    let _ = node(
        "makoto_forbid_idle",
        "ModifyAnimatorHookerExcludeKey",
        "_excludeAnimKeys",
    );
    let _ = node(
        "makoto_forbid_idle",
        "RemoveAnimatorHookerExcludeKey",
        "_excludeAnimKeys",
    );
}
pub(super) fn node(key: &str, name: &str, bad_field: &str) -> ActionList {
    checked_node(row(key, name), bad_field)
}
pub(super) fn checked_node(mut real: Value, bad_field: &str) -> ActionList {
    let list = load(json!([real])).unwrap();
    assert!(real.get(bad_field).is_some());
    real[bad_field] = json!({"invalid":true});
    let error = load(json!([real])).unwrap_err().to_string();
    assert!(error.contains(FILE) && error.contains(bad_field), "{error}");
    list
}
pub(super) fn owner() -> (Battle, InstanceId, InstanceId, Snapshot) {
    let (b, id, other) = edited_neighbours(|_| {});
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(other);
    s.buff = Some(
        b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone)
            .next()
            .unwrap(),
    );
    (b, id, other, s)
}

fn attach(b: &mut Battle, id: InstanceId, source: InstanceId) -> crate::engine::BuffId {
    b.add_buff(
        id,
        Some(source),
        crate::engine::Buff {
            key: "event".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap()
}

fn moving_enemy(b: &mut Battle) -> InstanceId {
    loop {
        if let Some((id, _)) = b.enemies().find(|(id, _)| b.moves_by_itself(*id)) {
            return id;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
}

#[test]
fn a1_taraxa_requeries_after_exclusion_and_keeps_the_original_ability() {
    use crate::engine::{Buff, ability::Channel};
    use crate::stage::prefab::shipped::{Shipped, shipped_selector};
    let key = "projectile_chr_taraxa_s2_1";
    let list = node(
        "taraxa_s2[second_heal]",
        "EmitProjectileUseAbilitySelector",
        "_emitCount",
    );
    let (mut b, id, other) = edited_neighbours(|run| {
        run.shots
            .insert(key.into(), Shipped::open().projectile(key).unwrap());
    });
    let original = b.channel(other, Channel::Attack).unwrap();
    let lender = b.channel(id, Channel::Attack).unwrap();
    let mut searches = crate::entity::Searches::default();
    let slot = shipped_selector(
        "character/char_4222_taraxa",
        -8824842318984447812,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let selector = b.unit(id).selectors[slot.0].clone();
    let mut targeting = b.targeting(&lender);
    targeting.range.id = Some("x-4".into());
    b.reset_selector(&selector, &targeting, None);
    b.ability_mut(&lender).selector = Some(selector.clone());
    let parent = Buff {
        key: "heal".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let mut s = b.snapshot();
    s.buff = b.give_ability_buff(&original, id, &std::sync::Arc::new(parent.into()));
    let board = b.boards.insert(Blackboard::default());
    let name = b.ability(&lender).meta.name.to_string();
    b.write(Some(&board), "ability_name", V::String(name));
    b.write(Some(&board), "emit_count", V::Number(2.));
    b.unit_mut(id).hp = b.unit(id).max_hp();
    b.unit_mut(other).hp = Fp::from(1);
    s.target = Some(other);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.find_targets(&selector).unwrap(), [other]);
    s.target = Some(id);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    let shots: Vec<_> = b
        .shots()
        .into_iter()
        .filter_map(|p| p.lock(&b))
        .filter(|&p| &*b.shot(p).data.key == key)
        .collect();
    assert_eq!(shots.len(), 2);
    for shot in shots {
        assert_eq!(b.shot_source(shot), Some(id));
        assert_eq!(b.shot_target(shot), Some(other));
        assert_eq!(
            b.shot(shot).ability.as_ref().unwrap().lock(&b),
            Some(&original)
        );
    }
}

#[test]
fn a1_taraxa_flight_overrides_block_mode_until_reset() {
    let events = &template("taraxa_fly_mode")["eventToActions"];
    let start = load(events["ON_BUFF_START"].clone()).unwrap();
    let finish = load(events["ON_BUFF_FINISH"].clone()).unwrap();
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let default = b.unit(id).block.mode;
    assert_eq!(default, MotionMode::Walk);
    assert!(b.run_actions(&start, Some(&board), BUFF, &mut s));
    assert_eq!(b.unit(id).block.mode, MotionMode::Fly);
    b.write(Some(&board), "block_mode", V::Number(0.));
    assert!(b.run_actions(&start, Some(&board), BUFF, &mut s));
    assert_eq!(b.unit(id).block.mode, default);
    b.write(Some(&board), "block_mode", V::Number(1.));
    assert!(b.run_actions(&start, Some(&board), BUFF, &mut s));
    assert_eq!(b.unit(id).block.mode, MotionMode::Fly);
    assert!(b.run_actions(&finish, Some(&board), BUFF, &mut s));
    assert_eq!(b.unit(id).block.mode, default);
    s.buff = None;
    assert!(!b.run_actions(&start, Some(&board), BUFF, &mut s));
}

#[test]
fn r4_a1_pithst_switches_to_the_second_selector_only_with_enough_sp() {
    // CastSkill.DoCast 2A62938, ActiveBuffAbility 303C310, SwitchMode 31D7330.
    let (mut b, id, _) = w3_r3::deployed("char_616_pithst", 0, 4);
    let cost = Fp::from(b.unit(id).sp.max);
    for (sp, ready) in [(cost - Fp::from(1), false), (cost, true)] {
        b.unit_mut(id).sp.set(sp);
        assert_eq!(b.op_trig_skill(id, false, false), ready);
        for _ in 0..3 {
            b.on_tick(|_, _| {});
        }
        assert_eq!(b.unit(id).mode, usize::from(ready));
        let sel = b.mode_selector(id).unwrap();
        assert_eq!(b.selector(&sel).given.most, if ready { 2 } else { 1 });
    }
}

#[test]
fn wisdel_requires_two_links_but_only_one_match() {
    let list = node(
        "token_wisdel_host[Camouflage]",
        "CheckTargetTokenOrHost",
        "_hostType",
    );
    for (linked, expected) in [(0, false), (9, true)] {
        let (mut b, host, token) = edited_neighbours(|run| {
            run.squad[1].linked = run.squad[0].member.card;
            run.squad[0].linked = linked;
        });
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, host, token));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
    }
}

#[test]
fn mantic_consumes_repeated_damage_once_per_board() {
    let start = node("finish_after_atk", "StartTimeline", "_timelineKey");
    let consume = node("finish_after_atk", "ConsumeTimeline", "_timelineKey");
    let (mut b, _, _, mut s) = owner();
    let key = "dynamic_var@time_attack";
    let h = b.boards.insert(Blackboard::default());
    let other = b.boards.insert(Blackboard::default());
    for _ in 0..2 {
        assert!(b.run_actions(&start, Some(&h), BUFF, &mut s));
    }
    assert!(!b.run_actions(&consume, Some(&other), BUFF, &mut s));
    assert_eq!(b.board(Some(&other)).number(key), Some(0.));
    assert_eq!(b.board(Some(&h)).number(key), Some(1.));
    assert!(b.run_actions(&consume, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&consume, Some(&h), BUFF, &mut s));
    b.write(Some(&h), key, V::Number(1e-6));
    assert!(!b.run_actions(&consume, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number(key), Some(1e-6));
}

#[test]
fn weak_holder_and_vvana_distinguish_level_from_mask() {
    let boss = node(
        "act3break_weak_holder",
        "CheckEnemyLevelType",
        "_targetLevelType",
    );
    let elite = node("vvana_t_2", "CheckEnemyLevelMask", "_targetLevelMask");
    let born = node(
        "enemy_mjcppp_born_check",
        "CheckEnemyInBornState",
        "_ownerType",
    );
    let (mut b, _, _, mut s) = owner();
    let id = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, id));
    s.modifier = Modifier::hp(Fp::from(1), ObjectPtr::new(&b, id));
    for level in 0..=2 {
        b.enemy_mut(id).level_type = level;
        assert_eq!(b.run_actions(&boss, None, BUFF, &mut s), level == 2);
        assert_eq!(b.run_actions(&elite, None, BUFF, &mut s), level != 0);
    }
    assert!(!b.run_actions(&born, None, BUFF, &mut s));
    b.request_state(id, crate::engine::EnemyState::Born as i32);
    assert!(b.run_actions(&born, None, BUFF, &mut s));
}

#[test]
fn hlslp_sees_only_a_living_occupant_and_filters_sp() {
    let key = "enemy_hlslp[end_sleep]";
    let range = node(key, "CheckHasCharacterInRange", "_rangeId");
    let sp = node(key, "FilterModifierTargetType", "_modifierTargetType");
    let height = node(
        "pallas_s_3[peak]",
        "CheckHeightTypeOfRootTile",
        "_heightType",
    );
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let at = b.grid(id);
    for high in [false, true] {
        b.tile_mut(at).highland = high;
        assert_eq!(b.run_actions(&height, None, BUFF, &mut s), !high);
    }
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, enemy));
    b.set_position(enemy, at.center());
    assert!(b.run_actions(&range, Some(&h), BUFF, &mut s));
    b.unit_mut(id).hp = Fp::from(0);
    assert!(!b.run_actions(&range, Some(&h), BUFF, &mut s));
    let p = ObjectPtr::new(&b, enemy);
    s.modifier = Modifier::sp(Fp::from(1), None, p);
    assert!(b.run_actions(&sp, None, BUFF, &mut s));
    s.modifier = Modifier::hp(Fp::from(1), p);
    assert!(!b.run_actions(&sp, None, BUFF, &mut s));
}

#[test]
fn hlslp_filters_the_center_tokens_and_group_even_in_global_range() {
    use crate::stage::{GameData, Input, Run};
    use std::sync::Arc;
    let (mut b, id, _, s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let mut raw = row("enemy_hlslp[end_sleep]", "CheckHasCharacterInRange");
    raw["_checkRadius"] = json!(true);
    let check = |b: &mut Battle, raw: &Value| {
        b.run_actions(&load(json!([raw])).unwrap(), Some(&h), BUFF, &mut s.clone())
    };
    assert!(check(&mut b, &raw));
    raw["_excludeTarget"] = json!(true);
    assert!(!check(&mut b, &raw));
    b.write(Some(&h), "range_radius", V::Number(1.));
    assert!(check(&mut b, &raw));
    b.remove_board_key(&h, "range_radius");
    raw["_globalRange"] = json!(true);
    assert!(check(&mut b, &raw));
    raw["_filterByGroupId"] = json!(true);
    raw["_filterGroupId"] = json!("other");
    assert!(!check(&mut b, &raw));
    Arc::make_mut(&mut b.running_game().run).squad[1]
        .tags
        .push("other".into());
    assert!(check(&mut b, &raw));
    raw["_excludeTrapAndToken"] = json!(true);
    assert!(check(&mut b, &raw));
    let mut member = b.character_data(id).member.clone();
    member.character = "char_4140_lasher".into();
    member.card = 0x8000_0003;
    member.skill = -1;
    member.skill_level = 0;
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let input = Input {
        squad: vec![member],
        ..Input::default()
    };
    let run = Run::load(&data, "main_00-01", &LEVEL_INPUTS, &input).unwrap();
    let token = run.squad.into_iter().find_map(|c| c.token).unwrap();
    Arc::make_mut(&mut b.running_game().run).squad[1].token = Some(token);
    assert!(!check(&mut b, &raw));
    raw["_excludeTrapAndToken"] = json!(false);
    assert!(check(&mut b, &raw));
}

#[test]
fn heyak_multiplies_only_against_flight() {
    use crate::engine::BuffEvent;
    let bb = talent("char_4027_heyak", 0, 2);
    let key = "heyak_t_1[atk_scale_up]";
    let lists = templates(&[key], &bb).unwrap();
    let actions = &lists[key].lists[&BuffEvent::CalculateDamage];
    let (mut b, _, id, mut s) = owner();
    let board = b.boards.insert(bb);
    for (mode, passed) in [(MotionMode::Walk, false), (MotionMode::Fly, true)] {
        b.change_motion(id, Some(mode));
        s.atk_info.atk_scale = Fp::from(1);
        assert_eq!(b.run_actions(actions, Some(&board), BUFF, &mut s), passed);
        assert_eq!(
            s.atk_info.atk_scale,
            if passed {
                b.fp(Some(&board), "atk_scale", 0.)
            } else {
                Fp::from(1)
            }
        );
    }
    node(key, "CheckMotionMode", "_mode");
}

#[test]
fn acdrop_uses_the_modifier_source_direction() {
    let bb = talent("char_366_acdrop", 0, 1);
    let key = "acdrop_t_1";
    let actions = load(template(key)["eventToActions"]["ON_OUTPUT_MODIFIER"].clone()).unwrap();
    let (mut b, id, other, mut s) = owner();
    let board = b.boards.insert(bb);
    let source = ObjectPtr::new(&b, id);
    let target = ObjectPtr::new(&b, other);
    let direction =
        crate::entity::parse_direction((0., (b.grid(other).row - b.grid(id).row) as f32), 0.);
    for (dir, key) in [
        (direction, "atk_scale_2"),
        ((direction + 2) % 4, "atk_scale"),
    ] {
        b.set_direction(id, dir);
        s.modifier = Modifier::heal(Fp::from(1), Some(source), target);
        assert!(b.run_actions(&actions, Some(&board), BUFF, &mut s));
        assert_eq!(
            s.modifier.value(),
            b.unit(id).atk() * b.fp(Some(&board), key, 0.)
        );
    }
    node(key, "CheckTargetInRange", "_soureceType");
    let mut raw = row(key, "CheckTargetInRange");
    raw["_customDirection"] = json!(true);
    let custom = load(json!([raw])).unwrap();
    b.set_direction(id, direction);
    for dir in [direction, (direction + 2) % 4] {
        b.write(Some(&board), "direction", V::Number(dir as f32));
        assert_eq!(
            b.run_actions(&custom, Some(&board), BUFF, &mut s),
            dir == direction
        );
    }
    s.buff = Some(attach(&mut b, other, id));
    let circle = node(
        "block_mcreep[to_mcreep]",
        "CheckTargetInRange",
        "_rangeRadius",
    );
    for radius in [0.99, 1.] {
        b.write(Some(&board), "range_radius", V::Number(radius));
        assert_eq!(
            b.run_actions(&circle, Some(&board), BUFF, &mut s),
            radius == 1.
        );
    }
    let auto = node("reckpr_t_1[listener]", "CheckTargetInRange", "_autoRange");
    for (key, want) in [("0-1", false), ("2-2", true)] {
        std::sync::Arc::make_mut(&mut b.running_game().run).squad[0].base_range = Some(key.into());
        assert_eq!(b.run_actions(&auto, Some(&board), BUFF, &mut s), want);
    }
}

#[test]
fn aglna2_finish_runs_later_groups_even_after_failure() {
    let mut group = template("aglna2_s_3[mode]")["eventToActions"]["ON_BUFF_FINISH"][0].clone();
    let (mut b, _, _, mut s) = owner();
    s.buff = None;
    let list = load(json!([group])).unwrap();
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    group["_nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!([row("enemy_dqwlpl_on_eat", "AssignValueToBB")]));
    for require_all in [false, true] {
        group["_failWhenOneFail"] = json!(require_all);
        let list = load(json!([group])).unwrap();
        b.remove_board_key(&board, "one");
        assert_eq!(
            b.run_actions(&list, Some(&board), BUFF, &mut s),
            !require_all
        );
        assert_eq!(b.board(Some(&board)).int("one"), Some(1));
    }
    group["_nodes"][0][0] = Value::Null;
    assert!(
        load(json!([group]))
            .unwrap_err()
            .to_string()
            .contains("_nodes")
    );
}
