//! What the trap of main_01-05 does as its own operator comes to the field: who else has its name goes, and so does
//! the card.
use super::*;
use crate::engine::{CardRef, PlayerSide, Reason, Spawn, SpawnResult};
use crate::stage::{GameData, GridPosition, Input, Member, Run};

const OWN: u32 = 0x8000_0003;
const TEXAS: u32 = 0x8000_0004;
const GOAT: &str = "char_180_amgoat";
const PRESET: &str = "char_180_amgoat#1";
const MARK: &str = "msos_a[dead_finish_deck_buff]";

fn stage() -> Battle {
    let member = |(card, key): (u32, &str)| Member {
        card,
        character: key.into(),
        phase: 2,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 7,
        skin: None,
        module: None,
    };
    let input = Input {
        squad: [(OWN, GOAT), (TEXAS, "char_102_texas")].map(member).into(),
        ..Input::default()
    };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "main_01-05", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    wait(&mut b);
    b
}
fn wait(b: &mut Battle) {
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
}
fn card(b: &Battle, uid: u32) -> CardRef {
    b.find_card(PlayerSide::Default, uid).unwrap()
}
fn put(b: &mut Battle, uid: u32, col: i32) -> InstanceId {
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let at = GridPosition { row: 3, col };
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card(b, uid), at, 1, how) else {
        panic!("{uid} did not come");
    };
    wait(b);
    id
}
fn preset(b: &mut Battle, alias: &str) -> InstanceId {
    assert!(b.activate_predefined(alias, "deck_default_hidden"));
    wait(b);
    b.predefined_character(alias).unwrap()
}
fn has(b: &Battle, id: InstanceId) -> usize {
    b.enabled_buffs(id, MARK, By::Anyone).count()
}
/// What the buffs of a card say of building it.
fn barred(b: &Battle, uid: u32) -> Vec<Option<f32>> {
    let buffs = b.card(card(b, uid)).buffs.iter();
    buffs
        .map(|own| own.board.number("not_valid_to_build"))
        .collect()
}
fn trap(b: &Battle) -> InstanceId {
    let mut all = b.tables().of_type(false).iter().copied();
    all.find(|&id| b.unit_key(id) == "trap_346_msos").unwrap()
}
/// The marks of its aura.
fn marks(b: &Battle) -> crate::engine::BoardRef {
    let aura = b.named_ability(trap(b), "GlobalAura").unwrap();
    b.ability(&aura).board.clone()
}

/// 32D9298, 31D8854, 33020E4 and 31CCD94 as the shipped template runs them.
#[test]
fn msos_the_preset_operator_sends_its_double_away_and_bars_the_card() {
    let mut b = stage();
    let own = put(&mut b, OWN, 4);
    let texas = put(&mut b, TEXAS, 6);
    // No preset: 32D936C fails, and the buff ends itself.
    assert_eq!((has(&b, own), has(&b, texas)), (0, 0));
    let double = ObjectPtr::new(&b, own);
    let mut other = b.clone();

    let goat = preset(&mut b, PRESET);
    assert_eq!(has(&b, goat), 1);
    assert_eq!(double.lock(&b), None);
    assert!(b.alive(texas));
    assert_eq!(b.board(Some(&marks(&b))).number(GOAT), Some(1.));
    assert_eq!(barred(&b, OWN), [Some(1.)]);
    assert!(barred(&b, TEXAS).is_empty());
    // Its card buff is held by the buff of the preset.
    b.finish_me(goat, Reason::Withdraw);
    wait(&mut b);
    assert!(barred(&b, OWN).is_empty());

    // Another preset: nobody has its name.
    let rosmon = preset(&mut other, "char_391_rosmon#1");
    assert_eq!(has(&other, rosmon), 1);
    assert!(double.lock(&other).is_some());
    let own = marks(&other);
    let own = other.board(Some(&own));
    assert_eq!(
        (own.number("char_391_rosmon"), own.has(GOAT)),
        (Some(1.), false)
    );
    assert!(barred(&other, OWN).is_empty());
}

/// 32D9298 with an alias, which only the shipped branches ask for.
#[test]
fn msos_a_preset_is_known_by_its_alias() {
    let named = node(
        "[g]cooperate_get_branch",
        "CheckCharacterData",
        "_filterAlias",
    );
    let empty = node(
        "trap_murjet_tile",
        "CheckCharacterData",
        "_filterAliasFixed",
    );
    let mut raw = row("[g]cooperate_get_branch", "CheckCharacterData");
    raw["_filterPredefine"] = json!(false);
    let anyone = checked_node(raw, "_target");
    let mut b = stage();
    let texas = put(&mut b, TEXAS, 6);
    let goat = preset(&mut b, PRESET);
    let board = b.boards.insert(Blackboard::default());
    let mut asks = |id, list: &ActionList, alias: Option<&str>| {
        if let Some(alias) = alias {
            b.write(Some(&board), "alias", V::String(alias.into()));
        }
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, id, id));
        b.run_actions(list, Some(&board), BUFF, &mut s)
    };
    // 32D93FC: a board without the key.
    assert!(!asks(goat, &named, None));
    assert!(asks(goat, &named, Some(PRESET)));
    assert!(!asks(goat, &named, Some("char_180_amgoat#2")));
    assert!(!asks(texas, &named, Some("")));
    assert!(!asks(texas, &anyone, Some("")));
    // 32D9418: without the key the alias is the empty text, which nobody has.
    assert!(!asks(goat, &empty, Some(PRESET)));
}

/// 33020E4 and 31CCD94 by the unique id of the card: other marks stay, and a card without one gets nothing.
#[test]
fn msos_a_card_is_also_marked_by_its_unique_id() {
    let named = |key, name| {
        let mut raw = row(key, name);
        raw["_abilityName"] = json!("GlobalAura");
        if key == "enemy_skzjkl_start_card" {
            // The shipped buff works at once and is not kept, so there would be nothing to count.
            raw["_lifeType"] = json!("HOLD_BY_BUFF");
        }
        checked_node(raw, "_infoType")
    };
    let set = named(
        "skzjbc_t[swallow_core]",
        "SetCharacterInfoToAbilityBlackboardAsKey",
    );
    let mark = named(
        "enemy_skzjkl_start_card",
        "CreateCardBuffMarkInAbilityBlackboard",
    );
    let nobody = node(
        "skzjbc_t[swallow_core]",
        "SetCharacterInfoToAbilityBlackboardAsKey",
        "_value",
    );
    let mut b = stage();
    let texas = put(&mut b, TEXAS, 6);
    let trap = trap(&b);
    let own = marks(&b);
    b.write(Some(&own), "before", V::Number(3.));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, texas, trap));
    // The trap has no ability of the shipped name.
    assert!(!b.run_actions(&nobody, None, BUFF, &mut s));
    assert!(b.run_actions(&set, None, BUFF, &mut s));
    let board = b.board(Some(&own));
    // 0x80000004 as UInt2Str writes it.
    assert_eq!(board.number("2147483652"), Some(1.));
    assert_eq!(board.number("before"), Some(3.));

    s.buff = Some(attach(&mut b, trap, trap));
    let board = b.boards.insert(Blackboard::default());
    let count = |b: &Battle, uid| b.card(card(b, uid)).buffs.len();
    // She is on the field: only `_filterIsInHand` passes over such a card (31CA61C, 31CA630).
    let held = {
        let mut raw = row(
            "enemy_skzjkl_start_card",
            "CreateCardBuffMarkInAbilityBlackboard",
        );
        raw["_abilityName"] = json!("GlobalAura");
        raw["_lifeType"] = json!("HOLD_BY_BUFF");
        raw["_filterIsInHand"] = json!(true);
        checked_node(raw, "_sourceType")
    };
    assert!(b.run_actions(&held, Some(&board), BUFF, &mut s));
    assert_eq!((count(&b, OWN), count(&b, TEXAS)), (0, 0));
    assert!(b.run_actions(&mark, Some(&board), BUFF, &mut s));
    assert_eq!((count(&b, OWN), count(&b, TEXAS)), (0, 1));
    b.write(Some(&own), "2147483651", V::Number(0.));
    assert!(b.run_actions(&held, Some(&board), BUFF, &mut s));
    assert_eq!((count(&b, OWN), count(&b, TEXAS)), (1, 1));
}

/// 31D8854 leaves whoever stands there under another name alone, and 31D8944 needs a source.
#[test]
fn msos_only_those_of_the_same_name_are_withdrawn() {
    let away = node(MARK, "WithdrawAlltheSameExcludeSource", "_skipReborn");
    let mut b = stage();
    let own = put(&mut b, OWN, 4);
    let texas = put(&mut b, TEXAS, 6);
    let mut s = b.snapshot();
    assert!(!b.run_actions(&away, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, own, own));
    assert!(b.run_actions(&away, None, BUFF, &mut s));
    wait(&mut b);
    assert!(b.alive(own) && b.alive(texas));
}
