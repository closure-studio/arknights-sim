use super::*;
use crate::engine::{Attribute, CancelReason, context::AttackInfo};
use crate::entity::{AbilityRef, DamageType};
use crate::parts::ability::listener;
use crate::stage::{AssetKind::Character, GridPosition};

/// The token of an operator on (3, 5) and herself above it, as its host or not.
pub(super) fn hosted(
    (key, skill): (&str, i32),
    linked: bool,
) -> (Battle, InstanceId, InstanceId, Snapshot) {
    let (mut b, host, how) = token_projectile::deploy(key, skill);
    let card = b.token_card(host).unwrap();
    let crate::engine::SpawnResult::Succeeded(Some(token)) = b.spawn_card(card, at(3, 5), 1, how)
    else {
        panic!("the token did not deploy");
    };
    advance(&mut b, 45);
    if !linked {
        let own = b.character(token).data;
        let run = std::sync::Arc::make_mut(&mut b.running_game().run);
        run.squad[own].linked += 100;
    }
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, host, host));
    (b, token, host, s)
}
pub(super) fn advance(b: &mut Battle, frames: u32) {
    for _ in 0..frames {
        b.on_tick(|_, _| {});
    }
}
fn fill(b: &mut Battle, id: InstanceId) {
    let cost = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(cost);
}
/// Until the mode of its skill has brought the ability `name`.
fn casts(b: &mut Battle, id: InstanceId, name: &str) -> AbilityRef {
    fill(b, id);
    assert!(b.op_trig_skill(id, false, false));
    for _ in 0..90 {
        if let Some(a) = b.named_ability(id, name) {
            return a;
        }
        advance(b, 1);
    }
    panic!("{name}");
}

#[test]
fn typhon_writes_a_number_and_misery_the_text_of_a_uid() {
    let number = node(
        "typhon_e_003_t_2[mark]",
        "AssignUidToBlackBoard",
        "_assignAsInt",
    );
    let text = node(
        "enemy_misery_s_assassinate[set_main]",
        "AssignUidToBlackBoard",
        "_blackBoardKey",
    );
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, id, other));
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&number, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&text, Some(&h), BUFF, &mut s));
    let (own, by) = (b.instance_uid(id), b.instance_uid(other));
    assert_ne!(own, by);
    assert_eq!(b.board(Some(&h)).int("mark_id"), Some(own as i32));
    assert_eq!(b.board(Some(&h)).text("mark_id"), None);
    assert_eq!(b.board(Some(&h)).text("uid"), Some(by.to_string().as_str()));
    let mut unnamed = row("typhon_e_003_t_2[mark]", "AssignUidToBlackBoard");
    unnamed["_blackBoardKey"] = json!("");
    let unnamed = load(json!([unnamed])).unwrap();
    assert!(!b.run_actions(&unnamed, Some(&h), BUFF, &mut s));
}

#[test]
fn ling_moves_the_volume_to_another_character_only() {
    let list = node(
        "ling_soul3_evolution[self]",
        "TransferRemainingCharacterCntVolume",
        "_targetType",
    );
    let (mut b, id, other, mut s) = owner();
    b.character_mut(id).volume = 2;
    b.character_mut(other).volume = 3;
    let volumes = |b: &Battle| (b.character(id).volume, b.character(other).volume);
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(volumes(&b), (2, 3));
    s.buff = Some(attach(&mut b, id, other));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(volumes(&b), (0, 5));
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, other, enemy));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(volumes(&b), (0, 5));
}

#[test]
fn weedy_triggers_only_a_linked_token_within_the_distance() {
    let list = node(
        "trigger_token_skill_within_range",
        "TriggerTokenSkillWithinManhattanDistance",
        "_hostType",
    );
    // The two stand on neighbouring tiles.
    for (linked, dist, starts) in [(true, 0., false), (true, 1., true), (false, 1., false)] {
        let (mut b, token, _, mut s) = hosted(("char_400_weedy", 2), linked);
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "dist", V::Number(dist));
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        advance(&mut b, 3);
        assert_eq!(b.skill_affecting(token), starts, "{linked} {dist}");
    }
}

#[test]
fn skadi2_ends_the_skill_of_her_token_that_stops_on_an_interrupt() {
    let list = node(
        "skadi2_s[trigger_token]",
        "InterruptTokenSkill",
        "_hostType",
    );
    let start = node("skadi2_s[trigger_token]", "TriggerAbility", "_abilityName");
    for linked in [true, false] {
        let (mut b, token, _, mut s) = hosted(("char_1012_skadi2", 0), linked);
        let (mut own, h) = (s.clone(), b.boards.insert(Blackboard::default()));
        own.buff = Some(attach(&mut b, token, token));
        assert!(b.run_actions(&start, Some(&h), BUFF, &mut own));
        advance(&mut b, 3);
        assert!(b.skill_affecting(token));
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.skill_affecting(token), !linked);
    }
    let (mut b, _, _, mut s) = hosted(("char_1012_skadi2", 0), true);
    s.buff = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn a_root_offset_counts_both_axes_and_needs_both_keys() {
    let key = "check_target_near_archook";
    let list = node(key, "FilterRootTileOffset", "_condType");
    let mark = node("shu_s_3[enemy][mark]", "FilterRootTileOffset", "_rowKey");
    // The target stands on row 4, column 5.
    let (mut b, _, other, mut s) = owner();
    s.buff = Some(attach(&mut b, other, other));
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "col", V::Number(6.));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    for (row, limit, near) in [(4, None, true), (3, None, false), (3, Some(2.), true)] {
        b.write(Some(&h), "row", V::Number(row as f32));
        if let Some(limit) = limit {
            b.write(Some(&h), "value", V::Number(limit));
        }
        assert_eq!(b.run_actions(&list, Some(&h), BUFF, &mut s), near, "{row}");
    }
    b.write(Some(&h), "start_col", V::Number(2.));
    b.write(Some(&h), "start_row", V::Number(3.));
    for (most, far) in [(4., true), (5., false)] {
        b.write(Some(&h), "max_distance", V::Number(most));
        assert_eq!(b.run_actions(&mark, Some(&h), BUFF, &mut s), far);
    }
}

#[test]
fn skadi2_takes_a_share_of_uncancelled_damage_as_pure_damage() {
    let list = node("skadi2_s_1[protect]", "DamageSplit", "_attackType");
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, other, id));
    b.unit_mut(id).overwrite(Attribute::Def, Fp::from(500));
    let (hp, h) = (b.unit(id).hp, b.boards.insert(Blackboard::default()));
    b.write(Some(&h), "damage_resistance", V::Number(0.25));
    let info = AttackInfo::new(Fp::from(100), DamageType::Physical, Fp::from(1));
    let hit = Modifier::damage(Fp::from(100), &info, None, ObjectPtr::new(&b, other));
    s.modifier = Modifier::heal(Fp::from(100), None, ObjectPtr::new(&b, other));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    s.modifier = hit.clone();
    s.modifier.cancel(CancelReason::Miss);
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(id).hp, hp);
    s.modifier = hit;
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(id).hp, hp - Fp::from(25));
    b.write(Some(&h), "damage_resistance", V::Number(-1.));
    b.run_actions(&list, Some(&h), BUFF, &mut s);
    assert_eq!(b.unit(id).hp, hp - Fp::from(25));
}

#[test]
fn a_listed_heal_takes_the_attack_of_a_live_source_and_its_own_scale() {
    let plain = node("heal_on_start", "ApplyHeal", "_isCont");
    let scaled = node(
        "makoto_s3_2_be_healed",
        "ApplyHeal",
        "_useBlackboardHealScale",
    );
    let mut ratio = row("makoto_s3_2_be_healed", "ApplyHeal");
    ratio["_isHpRatio"] = json!(true);
    let ratio = load(json!([ratio])).unwrap();
    let (mut b, id, other, mut s) = owner();
    b.unit_mut(id).overwrite(Attribute::Atk, Fp::from(100));
    b.unit_mut(other)
        .overwrite(Attribute::MaxHp, Fp::from(1000));
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "heal_scale", V::Number(0.5));
    for (list, healed) in [(&plain, 100), (&scaled, 50), (&ratio, 500)] {
        b.unit_mut(other).hp = Fp::from(10);
        let mut lost = s.clone();
        lost.source = None;
        assert!(!b.run_actions(list, Some(&h), BUFF, &mut lost));
        assert_eq!(b.unit(other).hp, Fp::from(10));
        assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        assert_eq!(b.unit(other).hp, Fp::from(10 + healed));
    }
}

/// The ability of a deployed operator that faces down from row `row`, column 5.
fn listening(key: &str, skill: i32, row: i32, name: &str) -> (Battle, InstanceId, AbilityRef) {
    let (mut b, id) = if key == "char_1046_sbell2" {
        let (b, id, _) = token_projectile::deploy(key, skill);
        (b, id)
    } else {
        let (b, id, _) = w3_r3::deployed(key, skill, row);
        (b, id)
    };
    if !b.unit(id).located {
        advance(&mut b, 45);
    }
    let a = listener::named(&b, id, name).unwrap();
    (b, id, a)
}
pub(super) fn at(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}
fn lay(b: &mut Battle, a: &AbilityRef, tiles: &[(GridPosition, i32)]) {
    for &(g, n) in tiles {
        for _ in 0..n {
            listener::attach_to(b, a, g);
        }
    }
}
/// What the ability has on every tile that it is on, row by row.
fn snow(b: &Battle, a: &AbilityRef) -> Vec<(i32, i32, i32)> {
    let mut all: Vec<_> = b
        .all_tiles()
        .map(|g| (g.row, g.col, listener::times(b, a, Some(g))))
        .filter(|&(.., n)| n >= 0)
        .collect();
    all.sort_unstable();
    all
}
/// The first command of this event of a template.
fn command(key: &str, event: &str) -> ActionList {
    let all = template(key);
    let row = pick(
        &all["eventToActions"][event],
        "ManageSbell2AttachListenerAbility",
    );
    checked_node(row.unwrap().clone(), "_isS1RelatedOperate")
}

#[test]
fn sbell2_moves_her_snow_forward_until_she_forgets_the_front() {
    let forward = command("sbell2_s1[snow_forward]", "ON_BUFF_TRIGGER");
    let forget = command("sbell2_s1[snow_forward]", "ON_BUFF_START");
    let (mut b, id, a) = listening("char_1046_sbell2", 0, 4, "SnowAccumulation");
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    // The walls below (3, 4) and (3, 6) take no snow. The more of two counts stays.
    lay(&mut b, &a, &[(at(2, 5), 1), (at(3, 4), 2), (at(3, 5), 3)]);
    assert!(b.run_actions(&forward, None, BUFF, &mut s));
    let first = [(1, 5, 1), (2, 5, 3), (3, 4, 2), (3, 5, 3)];
    assert_eq!(snow(&b, &a), first);
    for forgets in [false, true] {
        let mut b = b.clone();
        if forgets {
            assert!(b.run_actions(&forget, None, BUFF, &mut s));
        }
        assert!(b.run_actions(&forward, None, BUFF, &mut s));
        // (1, 5) is out of her range, so only the list knows it.
        let mut then = vec![(1, 5, 3), (2, 5, 3), (3, 4, 2), (3, 5, 3)];
        if !forgets {
            then.insert(0, (0, 5, 1));
        }
        assert_eq!(snow(&b, &a), then, "{forgets}");
    }
    // One of another class with this name is none of hers.
    let (mut b, id, _) = listening("char_2025_shu", 2, 3, "DoFarm");
    let mut other = row(
        "sbell2_s1[snow_forward]",
        "ManageSbell2AttachListenerAbility",
    );
    other["_abilityName"] = json!("DoFarm");
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&load(json!([other])).unwrap(), None, BUFF, &mut s));
}

#[test]
fn sbell2_grows_only_full_snow_outward() {
    let outward = command("sbell2_t1[snow_trigger]", "ON_BUFF_TRIGGER");
    let (mut b, id, a) = listening("char_1046_sbell2", 1, 4, "SnowAccumulation");
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    lay(&mut b, &a, &[(at(2, 5), 4), (at(3, 5), 4)]);
    assert!(b.run_actions(&outward, None, BUFF, &mut s));
    assert_eq!(snow(&b, &a), [(2, 5, 4), (3, 5, 4)]);
    lay(&mut b, &a, &[(at(2, 5), 1), (at(3, 5), 1), (at(3, 4), 1)]);
    assert!(b.run_actions(&outward, None, BUFF, &mut s));
    let grown = [(1, 5, 1), (2, 5, 5), (3, 4, 2), (3, 5, 5), (3, 6, 1)];
    assert_eq!(snow(&b, &a), grown);
}

#[test]
fn sbell2_leaves_a_token_on_a_full_end_tile_only() {
    let mut end = row(
        "sbell2_t1[snow_trigger]",
        "ManageSbell2AttachListenerAbility",
    );
    end["_triggerS2SnowOutward"] = json!(false);
    end["_tryCreateTokenEndTile"] = json!(true);
    let end = load(json!([end])).unwrap();
    for (n, comes) in [(4, false), (5, true)] {
        let (mut b, id, a) = listening("char_1046_sbell2", 1, 4, "SnowAccumulation");
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, id, id));
        lay(&mut b, &a, &[(at(3, 8), n), (at(3, 7), 5)]);
        assert!(b.run_actions(&end, None, BUFF, &mut s));
        let token = b.bottom(at(3, 8));
        assert_eq!(token.is_some(), comes);
        let mut left = vec![(3, 7, 5)];
        if let Some(token) = token {
            assert_eq!(b.fetch_host(token), Some(id));
            assert_eq!(b.unit(token).direction, 3);
        } else {
            left.push((3, 8, 4));
        }
        assert_eq!(snow(&b, &a), left);
        // Under her own token none comes, whatever is asked for.
        assert!(b.cast_on(&a, Some(id), None, false));
        assert_eq!(listener::times(&b, &a, Some(at(3, 5))), 1);
    }
}

#[test]
fn sbell2_snow_token_resets_its_respawn_period_without_card_buffs() {
    use crate::entity::card::{CardBuff, Lifetime};
    let mut end = row(
        "sbell2_t1[snow_trigger]",
        "ManageSbell2AttachListenerAbility",
    );
    end["_triggerS2SnowOutward"] = json!(false);
    end["_tryCreateTokenEndTile"] = json!(true);
    let end = load(json!([end])).unwrap();
    let (mut b, id, a) = listening("char_1046_sbell2", 1, 4, "SnowAccumulation");
    let card = b.token_card(id).unwrap();
    let plain = b.card(card).period;
    let board = [("respawn_time".to_owned(), V::Number(2.))];
    b.add_card_buff(
        card,
        CardBuff {
            checker: None,
            key: "fog".into(),
            board: board.into_iter().collect(),
            ratio: true,
            owner: ObjectPtr::NULL,
            stack_key: String::new(),
            advance: 0,
            uid: None,
            source: None,
            life: Lifetime::Permanent,
        },
    );
    assert!(b.card(card).period > plain);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    lay(&mut b, &a, &[(at(3, 8), 5)]);
    assert!(b.run_actions(&end, None, BUFF, &mut s));
    assert!(b.bottom(at(3, 8)).is_some());
    let card = b.card(card);
    assert_eq!(
        (card.timer_period, card.remaining),
        (plain, Some(Fp::default()))
    );
}

#[test]
fn an_enemy_takes_the_snow_off_its_tile_and_reads_its_count() {
    let list = node(
        "sbell2_t1[enemy_leave]",
        "ManageAttachListenerAbility",
        "_ownerType",
    );
    let mut count = row("sbell2_t1[enemy_enter]", "ManageAttachListenerAbility");
    count["_ownerType"] = json!("BUFF_OWNER");
    let count = checked_node(count, "_assignCastedTimesToBb");
    let (mut b, id, a) = listening("char_1046_sbell2", 0, 4, "SnowAccumulation");
    let enemy = moving_enemy(&mut b);
    b.enemy_mut(enemy).place(at(3, 7).center());
    advance(&mut b, 1);
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, enemy, id));
    let h = b.boards.insert(Blackboard::default());
    lay(&mut b, &a, &[(at(3, 7), 2), (at(3, 8), 1)]);
    let had = snow(&b, &a);
    assert!(
        had.contains(&(3, 7, 2)) && had.contains(&(3, 8, 1)),
        "{had:?}"
    );
    let read = |b: &mut Battle, s: &mut Snapshot| {
        assert!(b.run_actions(&count, Some(&h), BUFF, s));
        b.board(Some(&h)).number("real_cast_times")
    };
    assert_eq!(read(&mut b, &mut s), Some(2.));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    let left: Vec<_> = had.into_iter().filter(|t| (t.0, t.1) != (3, 7)).collect();
    assert_eq!(snow(&b, &a), left);
    assert_eq!(read(&mut b, &mut s), Some(-1.));
    s.source = Some(enemy);
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn shu_takes_the_tiles_of_a_range_of_a_board_or_of_the_target() {
    let (mut b, id, a) = listening("char_2025_shu", 2, 3, "DoFarm");
    let real = template("shu_t_1")["eventToActions"]["ON_OUTPUT_MODIFIER"].clone();
    let real = pick(&real, "TriggerAttachListenerToTileAbility")
        .unwrap()
        .clone();
    checked_node(real.clone(), "_rangeId");
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "row", V::Number(3.));
    b.write(Some(&h), "col", V::Number(7.));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let empty: Vec<(i32, i32)> = vec![];
    let cross = vec![(2, 5), (3, 4), (3, 5), (3, 6), (4, 5)];
    let off = json!(false);
    for (changes, given, first, again) in [
        (vec![], cross.clone(), true, true),
        (vec![("_rangeId", json!(""))], empty.clone(), false, false),
        (
            vec![("_exceptTargetRootTile", json!(true))],
            vec![(2, 5), (3, 4), (3, 6), (4, 5)],
            true,
            true,
        ),
        (
            vec![("_returnWhetherCreateNewTileListener", json!(true))],
            cross,
            true,
            false,
        ),
        (
            vec![("_useTargetRootTile", json!(true))],
            vec![(3, 5)],
            true,
            true,
        ),
        (
            vec![("_useTileFromBb", json!(true))],
            vec![(3, 7)],
            true,
            true,
        ),
        (
            vec![
                ("_useTileFromBb", json!(true)),
                ("_tileRowKey", json!("none")),
            ],
            empty.clone(),
            false,
            false,
        ),
        // She has no host.
        (vec![("_useHostAsOwner", json!(true))], empty, false, false),
    ] {
        let mut raw = real.clone();
        raw["_targetType"] = json!("BUFF_OWNER");
        for own in ["_useTargetRootTile", "_useTileFromBb"] {
            raw[own] = off.clone();
        }
        for (field, value) in &changes {
            raw[*field] = value.clone();
        }
        let list = load(json!([raw])).unwrap();
        let mut b = b.clone();
        assert_eq!(
            b.run_actions(&list, Some(&h), BUFF, &mut s),
            first,
            "{changes:?}"
        );
        let on: Vec<_> = snow(&b, &a).iter().map(|t| (t.0, t.1)).collect();
        assert_eq!(on, given, "{changes:?}");
        assert_eq!(
            b.run_actions(&list, Some(&h), BUFF, &mut s),
            again,
            "{changes:?}"
        );
    }
}

#[test]
fn shu_listens_for_enemies_on_the_tiles_of_her_field() {
    let list = node(
        "shu_s_3",
        "RefreshAttachListenerToTileAbility",
        "_syncAbilityName",
    );
    let mut alone = row("shu_s_3", "RefreshAttachListenerToTileAbility");
    alone["_syncAbilityName"] = json!("");
    let mut asks = alone.clone();
    asks["_checkCanUseAblityFlag"] = json!(true);
    let [alone, asks] = [alone, asks].map(|raw| load(json!([raw])).unwrap());
    let (mut b, id, farm) = listening("char_2025_shu", 2, 3, "DoFarm");
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    // Only the mode of her third skill has the one that listens.
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let a = casts(&mut b, id, "EnemyListener");
    lay(&mut b, &farm, &[(at(3, 5), 2), (at(3, 6), 1)]);
    lay(&mut b, &a, &[(at(3, 7), 1)]);
    assert!(b.run_actions(&alone, None, BUFF, &mut s));
    assert_eq!(snow(&b, &a), [(3, 7, 1)]);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(snow(&b, &a), snow(&b, &farm));
    assert_eq!(snow(&b, &a), [(3, 5, 2), (3, 6, 1)]);
    assert!(b.run_actions(&asks, None, BUFF, &mut s));
    let stun = crate::engine::Buff {
        key: "stun".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![crate::engine::Flag::Stunned],
    };
    b.add_buff(id, None, stun).unwrap().unwrap();
    assert!(!b.run_actions(&asks, None, BUFF, &mut s));
    assert!(b.run_actions(&alone, None, BUFF, &mut s));
    b.unit_mut(id).hp = Fp::from(0);
    assert!(!b.run_actions(&alone, None, BUFF, &mut s));
}

#[test]
fn sbell2_attracts_an_enemy_to_the_nearest_tile_that_it_can_reach() {
    let list = node(
        "sbell2_s3[attract_core]",
        "AddAttractToTargetNearestTileUseAbilitySelector",
        "_abilityName",
    );
    let (mut b, id, _) = listening("char_1046_sbell2", 2, 4, "SnowAccumulation");
    let enemy = moving_enemy(&mut b);
    // Only the selector of its mode has a filter that is not there yet.
    let found = crate::stage::prefab::shipped::Shipped::open();
    let found = found.ability(Character, "char_1046_sbell2", "EmptyAbility");
    let found = found.unwrap();
    b.unit_mut(id).searches = std::sync::Arc::new(found.searches);
    b.set_up_searches(id);
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    b.attach_ability(&a, id, false);
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(enemy);
    s.buff = Some(attach(&mut b, enemy, id));
    let mut lost = s.clone();
    lost.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&list, None, BUFF, &mut lost));
    let selector = b.ability_selector(&a).unwrap();
    assert_eq!(b.find_tiles(&selector), [at(3, 5), at(4, 4)]);
    for (from, to) in [(at(3, 7), at(3, 5)), (at(3, 3), at(4, 4))] {
        let mut b = b.clone();
        b.enemy_mut(enemy).place(from.center());
        advance(&mut b, 1);
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.enemy(enemy).attractions.last().unwrap().1, to);
    }
}
