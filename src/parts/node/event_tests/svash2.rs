//! char_1045_svash2 with her own prefab, and the cards beside that of her eagle.
use super::*;
use crate::engine::{CardRef, PlayerSide, Spawn, SpawnResult};
use crate::stage::prefab::shipped::Shipped;
use crate::stage::{GameData, GridPosition, Input, Member, Run};

const OWN: u32 = 0x8000_0003;

/// She is deployed; Kroos, Melantha and Croissant are still cards.
pub(super) fn deployed(skill: i32) -> (Battle, InstanceId, Snapshot) {
    deployed_with(skill, |_| {})
}
fn deployed_with(skill: i32, edit: impl FnOnce(&mut Run)) -> (Battle, InstanceId, Snapshot) {
    let member = |card, character: &str, phase, skill| Member {
        card,
        character: character.into(),
        phase,
        level: 1,
        favor: 0,
        potential: 0,
        skill,
        skill_level: 7,
        skin: None,
        module: None,
    };
    let input = Input {
        squad: vec![
            member(OWN, "char_1045_svash2", 2, skill),
            member(4, "char_124_kroos", 1, 0),
            member(5, "char_208_melan", 1, 0),
            member(6, "char_201_moeshd", 1, 0),
        ],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let mut run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    edit(&mut run);
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let card = b.find_card(PlayerSide::Default, OWN).unwrap();
    let SpawnResult::Succeeded(Some(id)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("she did not deploy");
    };
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    (b, id, s)
}
fn names(b: &Battle) -> Vec<String> {
    let cards = b.hand(PlayerSide::Default);
    cards
        .map(|c| b.card_data(c).member.character.clone())
        .collect()
}
fn card(b: &Battle, key: &str) -> CardRef {
    let mut cards = b.hand(PlayerSide::Default);
    cards
        .find(|&c| b.card_data(c).member.character == key)
        .unwrap()
}
const KROOS: &str = "char_124_kroos";
const MELAN: &str = "char_208_melan";
const MOESHD: &str = "char_201_moeshd";
const EAGLE: &str = "token_10057_svash2_eagle1";

fn raw_templates() -> &'static BTreeMap<String, Value> {
    static ALL: LazyLock<BTreeMap<String, Value>> =
        LazyLock::new(|| serde_json::from_slice(&std::fs::read(FILE).unwrap()).unwrap());
    &ALL
}
/// A node whose buff has a template of its own, and what a battle needs of it.
fn templated(
    mut raw: Value,
    bad_field: &str,
) -> (ActionList, BTreeMap<String, crate::entity::BuffTemplate>) {
    let known = raw_templates();
    let read = |raw: &Value| load_among(known, json!([raw]), &mut None);
    let (list, templates) = read(&raw);
    raw[bad_field] = json!({"invalid": true});
    let error = read(&raw).0.unwrap_err().to_string();
    assert!(error.contains(bad_field), "{error}");
    (list.unwrap(), templates)
}
/// Kroos costs more than anybody else and stands on the far right.
fn sorted() -> (Battle, InstanceId, Snapshot) {
    let sort = node("svash2_s_3[sort_once]", "SortDeck", "_source");
    let (mut b, id, mut s) = deployed(0);
    let c = card(&b, KROOS);
    b.card_mut(c).delta = 40;
    let before = names(&b);
    let mut none = s.clone();
    none.buff = None;
    assert!(!b.run_actions(&sort, None, BUFF, &mut none));
    assert_eq!(names(&b), before);
    assert!(b.run_actions(&sort, None, BUFF, &mut s));
    let hand: Vec<_> = names(&b)
        .into_iter()
        .filter(|name| name != "char_1045_svash2")
        .collect();
    assert_eq!(hand, [MELAN, EAGLE, MOESHD, KROOS]);
    (b, id, s)
}

#[test]
fn each_selector_gives_one_card_beside_the_eagle_until_the_count_is_reached() {
    let rows = &template("svash2_s_1[deck]")["eventToActions"];
    let name = "CreateDeckCardBuffsWithSelectOrderList";
    let deck = pick(rows, name).unwrap().clone();
    assert_eq!(deck["_createDeckBuff"], true);
    let both = templated(deck.clone(), "_selectors").0;
    let cost = node("svash2_s_2[cost]", name, "_createCardBuff");
    let (base, _, mut s) = sorted();
    let far = [KROOS, MOESHD, MELAN];
    for cnt in 0..4 {
        let mut b = base.clone();
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "cnt", V::Number(cnt as f32));
        let grants = |b: &Battle| {
            far.map(|key| {
                let list = &b.card(card(b, key)).grants;
                list.iter().filter(|g| g.key == "svash2_s_1[build]").count()
            })
        };
        let given = |b: &Battle| {
            far.map(|key| {
                let list = &b.card(card(b, key)).buffs;
                list.iter().filter(|x| x.key == "event").count()
            })
        };
        let expected = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [1, 1, 1]][cnt];
        assert_eq!(b.run_actions(&both, Some(&board), BUFF, &mut s), cnt > 0);
        assert_eq!((grants(&b), given(&b)), (expected, [0; 3]));
        assert_eq!(b.run_actions(&cost, Some(&board), BUFF, &mut s), cnt > 0);
        assert_eq!((grants(&b), given(&b)), (expected, expected));
    }
    // Her own card is not in the list any more, so it has no neighbours.
    let mut own = deck;
    own["_useTokenAsSouurceCard"] = json!(false);
    let own = templated(own, "_useTokenAsSouurceCard").0;
    let mut b = base.clone();
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "cnt", V::Number(3.));
    assert!(!b.run_actions(&own, Some(&board), BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&both, Some(&board), BUFF, &mut s));
}

#[test]
fn a_uid_kept_as_text_is_not_a_number_for_the_filter() {
    let list = node(
        "svash2_token_trigger",
        "FilterByCardUidInBlackboard",
        "_blackboardKey",
    );
    let (mut b, id, mut s) = deployed(0);
    b.character_mut(id).card_uid = 9;
    let board = b.boards.insert(Blackboard::default());
    for (uid, found) in [
        (V::Number(9.), true),
        (V::Number(8.), false),
        (V::String("9".into()), false),
    ] {
        b.write(Some(&board), "card_uid", uid);
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), found);
    }
}

#[test]
fn the_only_character_of_the_card_is_the_source() {
    let mut raw = row("svash2_token_trigger", "CreateBuffUseCardUidAsSource");
    // It would be gone before the next line.
    raw["_buff"]["lifeTimeType"] = json!("INFINITY");
    let key = "svash2_s_3[assign_uid]";
    let (list, templates) = templated(raw.clone(), "_useStringUid");
    raw["_useStringUid"] = json!(false);
    let number = templated(raw, "_buffOwner").0;
    let (mut b, id, other) = edited_neighbours(|r| r.templates.extend(templates));
    let mut s = b.snapshot();
    s.target = Some(other);
    s.buff = Some(attach(&mut b, other, other));
    b.character_mut(id).card_uid = 9;
    b.character_mut(other).card_uid = 8;
    let board = b.boards.insert(Blackboard::default());
    let given = |b: &Battle| {
        let mut all = b.enabled_buffs(other, key, By::Only(Some(id)));
        all.next().is_some()
    };
    b.write(Some(&board), "card_uid", V::String("9".into()));
    assert!(!b.run_actions(&number, Some(&board), BUFF, &mut s));
    b.write(Some(&board), "card_uid", V::String("7".into()));
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    b.write(Some(&board), "card_uid", V::String("9".into()));
    let mut twice = b.clone();
    twice.character_mut(other).card_uid = 9;
    assert!(!twice.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(!given(&b) && !given(&twice));
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(given(&b));
}

/// The first enemy that walks where `there` says so.
pub(super) fn walker(b: &mut Battle, there: impl Fn(&Battle, InstanceId) -> bool) -> InstanceId {
    for _ in 0..3000 {
        if let Some((id, _)) = b.enemies().find(|&(id, _)| b.alive(id) && there(b, id)) {
            return id;
        }
        b.on_tick(|_, _| {});
    }
    panic!("no enemy came");
}

#[test]
fn a_deck_buff_goes_to_the_cards_at_the_left_of_the_eagle() {
    let rows = &template("svash2_s_2[build_set]")["eventToActions"];
    let raw = pick(rows, "CreateDeckBuffWithSelectOrder").unwrap().clone();
    let key = "svash2_s_2[build]";
    assert_eq!(raw["_deckBuff"]["buff"]["buffKey"], key);
    let list = templated(raw.clone(), "_selectOrder").0;
    // Melantha, the eagle, Croissant, Kroos.
    let (base, _, mut s) = sorted();
    let mut own = raw;
    own["_useTokenAsSouurceCard"] = json!(false);
    let own = templated(own, "_deckSelector").0;
    for (list, cnt, expected) in [
        (&list, 0., [0, 0, 0]),
        (&list, 1., [1, 0, 0]),
        (&list, 9., [1, 0, 0]),
        (&own, 1., [0, 0, 0]),
    ] {
        let mut b = base.clone();
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "cnt", V::Number(cnt));
        let ran = b.run_actions(list, Some(&board), BUFF, &mut s);
        let given = [MELAN, MOESHD, KROOS].map(|name| {
            let grants = &b.card(card(&b, name)).grants;
            grants.iter().filter(|g| g.key == key).count()
        });
        assert_eq!((ran, given), (expected != [0; 3], expected), "{cnt}");
    }
}

#[test]
fn only_a_built_in_skin_has_known_effects() {
    let list = node(
        "svash2_s_2[build]",
        "AssignEffectKeyBySkinId",
        "_toWriteKey",
    );
    let (base, _, _, mut s) = owner();
    for (skin, known) in [
        ("char_1045_svash2#1", true),
        ("char_1045_svash2@sale#20", false),
    ] {
        let mut b = base.clone();
        let board = b.boards.insert(Blackboard::default());
        let effect = || V::String("svash2_skill_02_range_01".into());
        b.write(Some(&board), "effect", effect());
        b.write(Some(&board), "skin_id", V::String(skin.into()));
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).get("effect"), Some(&effect()));
        assert_eq!(b.game().unwrap().checked_result().is_ok(), known);
    }
}

#[test]
fn a_bird_waits_for_the_attack_time_and_for_a_target() {
    use crate::entity::{BuffData, Trigger};
    let name = "CheckCanTriggerLikeAttack";
    let list = node("svash2_s_3[summon_bird]", name, "_intervalCacheKey");
    let (mut b, id, mut s) = deployed(0);
    let enemy = walker(&mut b, |_, _| true);
    b.hold(id, &[enemy]);
    // Half a second between two triggers.
    let mut data: BuffData = crate::engine::Buff {
        key: "half".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    }
    .into();
    data.trigger = Some(Trigger {
        count: -1,
        interval: Fp::from_float(0.5),
        first: Fp::from_float(0.5),
        waits: true,
    });
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    s.buff = b.give_ability_buff(&attack, id, &std::sync::Arc::new(data));
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "range_id", V::String("0-1".into()));
    let number = |b: &Battle, key: &str| b.board(Some(&board)).number(key);
    // The first run has no attack time to wait for.
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    let time = number(&b, "attack_time").unwrap();
    // Her baseAttackTime at an attack speed of 100.
    assert_eq!(time, 1.2);
    for past in 1..=((time / 0.5).ceil() as i32) {
        let ready = past as f32 * 0.5 >= time;
        if ready {
            // Nobody to attack: it keeps what has passed so far.
            let mut b = b.clone();
            b.hold(id, &[]);
            assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
            let kept = b.board(Some(&board)).number("dynamic");
            assert_eq!(kept, Some((past - 1) as f32 * 0.5));
        }
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), ready);
        let left = if ready { 0. } else { past as f32 * 0.5 };
        assert_eq!(number(&b, "dynamic"), Some(left));
    }
}

#[test]
fn a_target_in_the_range_or_blocked_must_be_one_that_she_can_select() {
    let name = "CheckContainsTargetsInRangeId";
    let raw = row("svash2_s_3[summon_bird]", name);
    let list = checked_node(raw.clone(), "_includeBlocked");
    let with = |field: &str| {
        let mut raw = raw.clone();
        raw[field] = json!(false);
        load(json!([raw])).unwrap()
    };
    let (any, free) = (with("_useSelectorValidation"), with("_includeBlocked"));
    let (mut b, id, mut s) = deployed(0);
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "range_id", V::String("3-1".into()));
    let mut runs =
        |b: &mut Battle, list: &ActionList| b.run_actions(list, Some(&board), BUFF, &mut s);
    assert!(!runs(&mut b, &list));
    // She stands on (3, 4) and looks to the right: three tiles ahead, two beside them.
    let near = |b: &Battle, id: InstanceId| {
        let at = b.grid(id);
        let ahead = at.col - 4;
        (at.row == 3 && (0..=3).contains(&ahead))
            || ((at.row - 3).abs() == 1 && (0..=2).contains(&ahead))
    };
    let enemy = walker(&mut b, near);
    assert!(runs(&mut b, &list) && runs(&mut b, &free));
    let mut hidden = b.clone();
    hidden.add_buff(
        enemy,
        None,
        crate::engine::Buff {
            key: "hidden".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![crate::entity::Flag::Camouflage],
        },
    );
    assert!(!runs(&mut hidden, &list) && runs(&mut hidden, &any));
    // Out of a range of one tile only a blocked one counts.
    b.write(Some(&board), "range_id", V::String("0-1".into()));
    b.hold(id, &[]);
    let there = b.grid(enemy) == b.grid(id);
    assert_eq!(runs(&mut b, &list), there);
    b.hold(id, &[enemy]);
    assert!(runs(&mut b, &list));
    assert_eq!(runs(&mut b, &free), there);
}

#[test]
fn a_buff_finds_the_characters_of_a_card_but_no_tokens() {
    let mut raw = row("svash2_s_3", "CreateBuffToCardUidCharacter");
    let key = raw["_buff"]["templateKey"].as_str().unwrap().to_owned();
    // It would be gone before the next line.
    raw["_buff"]["lifeTimeType"] = json!("INFINITY");
    let (list, templates) = templated(raw, "_cardUidKey");
    let (mut b, id, other) = edited_neighbours(|r| r.templates.extend(templates));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    b.character_mut(id).card_uid = 9;
    b.character_mut(other).card_uid = 8;
    let board = b.boards.insert(Blackboard::default());
    let given = |b: &Battle| {
        [id, other].map(|to| {
            let mut all = b.enabled_buffs(to, "svash2_s_3[finish_summon_bird]", By::Anyone);
            all.next().is_some()
        })
    };
    for (uid, ran, expected) in [
        ("x", false, [false; 2]),
        ("7", true, [false; 2]),
        ("8", true, [false, true]),
    ] {
        b.write(Some(&board), "cur_uid", V::String(uid.into()));
        assert_eq!(b.run_actions(&list, Some(&board), BUFF, &mut s), ran);
        assert_eq!(given(&b), expected, "{uid}");
    }
}

#[test]
fn texts_are_compared_without_case_and_a_missing_one_is_empty() {
    let raw = row("svash2_s_3", "FilterByBlackboardStrIsValue");
    assert_eq!(raw["_valueKey"], "zero_str");
    assert_eq!(raw["_checkIsEqual"], false);
    let differ = checked_node(raw.clone(), "_checkIsEqual");
    let mut exact = raw;
    exact["_useOrdinalIgnoreCase"] = json!(false);
    let exact = load(json!([exact])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let mut runs =
        |b: &mut Battle, list: &ActionList| b.run_actions(list, Some(&board), BUFF, &mut s);
    assert!(!runs(&mut b, &differ));
    b.write(Some(&board), "zero_str", V::String("Ab".into()));
    assert!(runs(&mut b, &differ));
    b.write(Some(&board), "new_uid", V::String("aB".into()));
    assert!(!runs(&mut b, &differ) && runs(&mut b, &exact));
}

#[test]
fn a_special_build_is_one_bit_of_the_state() {
    let name = "FilterCharacterAdvancedBuildStateMask";
    let list = node("svash2_s_3[global]", name, "_mask");
    let (mut b, id, _, mut s) = owner();
    for (state, passes) in [(0, false), (1, true), (2, false), (3, true)] {
        b.character_mut(id).advanced_build = state;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), passes, "{state}");
    }
}

#[test]
fn a_bird_flies_to_whom_the_start_blocks_or_ahead() {
    use crate::parts::projectile::movement::heading;
    let template = "svash2_s_3[bird_on_self]";
    let key = "projectile_chr_svash2_s3_bird_self";
    // The default that the first node of the template writes is the only place with the key.
    let mut raw = raw_templates().clone();
    let mut give = row("svash2_token_trigger", "CreateBuffUseCardUidAsSource");
    give["_buff"]["templateKey"] = json!(template);
    let mut read = |shot: &str| {
        let start = &mut raw.get_mut(template).unwrap()["eventToActions"]["ON_BUFF_START"];
        start[0]["_defaultSettings"][0]["valStr"] = json!(shot);
        load_among(&raw, json!([give]), &mut None)
    };
    let error = read("no_projectile").0.unwrap_err().to_string();
    assert!(error.contains("no_projectile"), "{error}");
    let (list, templates) = read(key);
    list.unwrap();
    let list = templates[template].lists[&crate::engine::BuffEvent::BuffStart].clone();
    let shot = Shipped::open().projectile(key).unwrap();
    let (mut b, id, mut s) = deployed_with(0, |run| {
        run.shots.insert(key.into(), shot);
    });
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let melan = card(&b, MELAN);
    let SpawnResult::Succeeded(Some(start)) =
        b.spawn_card(melan, GridPosition { row: 3, col: 6 }, 2, how)
    else {
        panic!("she did not deploy");
    };
    let enemy = walker(&mut b, |_, _| true);
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let half = crate::engine::Buff {
        key: "bird".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.give_ability_buff(&attack, start, &std::sync::Arc::new(half.into()));
    let flies = |b: &mut Battle, s: &mut Snapshot| {
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "range_id", V::String("0-1".into()));
        let before = b.shots();
        let ran = b.run_actions(&list, Some(&board), BUFF, s);
        let new = b.shots().into_iter().find(|p| !before.contains(p));
        assert_eq!(ran, new.is_some());
        let shot = new?.lock(b).unwrap();
        assert_eq!(
            &*b.shot(shot).data.key,
            "projectile_chr_svash2_s3_bird_self"
        );
        assert_eq!(b.shot_source(shot), Some(id));
        assert_eq!(b.shot(shot).start_at, (6., 3.));
        assert_eq!(b.shot(shot).payload.buffs.len(), 1);
        Some(heading(b, shot))
    };
    // She holds an enemy too, but the bird starts at the other one, who looks down.
    b.hold(id, &[enemy]);
    b.hold(start, &[]);
    assert_eq!(flies(&mut b, &mut s), Some((0., -1.)));
    b.hold(start, &[enemy]);
    let (x, y) = b.enemy(enemy).map_position();
    // 334A6F4 asks for its foot, a fifth of a tile lower.
    let (dx, dy) = (x - 6., y - 0.2 - 3.);
    let far = (dx * dx + dy * dy).sqrt();
    let (to_x, to_y) = flies(&mut b, &mut s).unwrap();
    assert!((to_x - dx / far).abs() < 1e-5 && (to_y - dy / far).abs() < 1e-5);
    s.buff = Some(attach(&mut b, start, id));
    assert_eq!(flies(&mut b, &mut s), None);
}

#[test]
fn the_farthest_from_the_exit_comes_first() {
    let (mut b, id, _) = deployed(0);
    walker(&mut b, |b, _| {
        b.enemies().filter(|&(id, _)| b.alive(id)).count() > 1
    });
    let all: Vec<_> = b
        .enemies()
        .map(|(id, _)| id)
        .filter(|&id| b.alive(id))
        .collect();
    let by = b.reference(id);
    let ranked = |b: &mut Battle, number: i64, ids: &[InstanceId]| {
        let mut ids = ids.to_vec();
        b.rank(&mut ids, crate::parts::sorts(number).unwrap(), &by, 9);
        ids
    };
    let mut nearest = ranked(&mut b, 4, &all);
    nearest.reverse();
    assert_ne!(
        b.enemy(all[0]).map_position(),
        b.enemy(all[1]).map_position()
    );
    let with_her = [&all[..], &[id]].concat();
    assert_eq!(ranked(&mut b, 70, &with_her), nearest);
}

/// Their effects are in the index, the bird to a card of the third too.
#[test]
fn every_skill_of_the_eagle_loads() {
    for skill in 0..3 {
        let (b, id, _) = deployed(skill);
        assert!(b.alive(id));
    }
}
