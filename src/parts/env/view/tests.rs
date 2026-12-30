use super::super::tests::{DATA, frames, neighbours};
use super::*;
use crate::engine::{Arg, Buff};
use crate::entity::card::TokenData;
use crate::parts::unit::PLAIN;
use crate::read::Log;
use crate::stage::{AssetKind, prefab::shipped::LEVEL_INPUTS};

const KEY: &str = "env_026_act41side";

fn battle() -> (B, Id, Id) {
    let mut effects = Effects::default();
    let mut board = Blackboard::default();
    board.put("times", BlackboardValue::Number(5.));
    let env =
        Log::load(|log| Env::read((&DATA, &LEVEL_INPUTS, &mut effects), log, KEY, board)).unwrap();
    // The line overlay is visual; the preview manager has no source of drag events.
    assert_eq!((env.managers.len(), env.executors.len()), (3, 2));
    neighbours((env, effects), |_| {})
}

fn seen(b: &B) -> &Seen {
    b.env(KEY).unwrap().find().unwrap()
}

#[test]
fn dummy_statuses_are_validated_even_without_a_drag_source() {
    for key in ["_bornEvent", "_finishEvent"] {
        let error = Log::load(|log| {
            let (file, scripts) = LEVEL_INPUTS.scripts(log, AssetKind::EnvSystem, KEY)?;
            let mut fields = scripts
                .iter()
                .find(|s| s.name == "DummyBornFinishManager")
                .unwrap()
                .fields
                .clone();
            fields[key] = false.into();
            let mut o = Field::root(log, file, &fields).object()?;
            dummy_births(
                &mut o,
                &mut Load {
                    key: KEY,
                    ability: None,
                    data: &DATA,
                    p: &LEVEL_INPUTS,
                    effects: &mut Effects::default(),
                    bb: &Blackboard::default(),
                },
            )?;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains(key), "{error}");
    }
}

#[test]
fn sight_only_changes_on_the_due_frame_and_tracks_rally_lifetimes() {
    let (mut b, a, other) = battle();
    let initial = seen(&b).tiles.clone();
    assert!(!initial.is_empty());
    assert_eq!(seen(&b).units.len(), 2);
    assert_eq!(seen(&b).interval, 5);
    b.emit(BattleEvent::RallypointReborn, a, Arg::Nothing);
    assert_eq!(seen(&b).units.len(), 2);
    let mut copy = b.clone();
    b.emit(BattleEvent::RallypointDead, a, Arg::Nothing);
    b.emit(BattleEvent::RallypointDead, other, Arg::Nothing);
    assert!(seen(&b).units.is_empty());
    assert_eq!(seen(&b).tiles, initial);
    frames(&mut b, 5);
    assert!(seen(&b).tiles.is_empty());
    b.emit(BattleEvent::RallypointReborn, a, Arg::Nothing);
    frames(&mut b, 4);
    assert!(seen(&b).tiles.is_empty());
    frames(&mut b, 1);
    let expected = b.attack_range_tiles(a, false);
    assert_eq!(seen(&b).tiles, &*expected);
    copy.remove_env(KEY);
    copy.emit(BattleEvent::RallypointDead, a, Arg::Nothing);
    assert_eq!(seen(&b).units.len(), 1);
}

#[test]
fn a_blocker_is_not_in_its_own_shadow_and_cannot_supply_sight() {
    let (mut b, blocker, source) = battle();
    let beyond = Grid { row: 2, col: 5 };
    // The diagonal's centre ray misses (3,5); one offset ray still touches it.
    let diagonal = Grid { row: 1, col: 2 };
    assert!(b.chooses_tile(source, beyond));
    assert!(b.chooses_tile(source, diagonal));
    let data = b.character(blocker).data;
    Arc::make_mut(&mut b.running_game().run).squad[data].token = Some(TokenData {
        filter_tags: vec!["HIT_RANGE_BLOCK_CHARACTER_VIEW".into()],
        ..PLAIN
    });
    assert!(!b.chooses_tile(source, beyond));
    assert!(!b.chooses_tile(source, diagonal));
    assert!(b.chooses_tile(source, b.grid(blocker)));
    assert!(b.chooses_tile(source, b.grid(source)));
    assert!(!b.chooses_tile(blocker, b.grid(source)));
    b.emit(BattleEvent::RallypointDead, blocker, Arg::Nothing);
    b.emit(BattleEvent::RallypointReborn, blocker, Arg::Nothing);
    assert_eq!(seen(&b).units, [ObjectPtr::new(&b, source)]);
    b.trigger_env(KEY, "finish", Some(source));
    assert!(b.chooses_tile(source, beyond));
    b.trigger_env(KEY, "born", Some(source));
    assert!(!b.chooses_tile(source, beyond));
}

#[test]
fn the_view_buff_exclusion_checks_the_source_not_the_target() {
    let (mut b, a, other) = battle();
    let from = b.grid(a);
    assert!(b.in_hit_range(other, Some(a), from));
    let hidden = b
        .add_buff(
            a,
            Some(a),
            Buff {
                key: "enemy_fthlgj_hide".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
    assert!(!b.in_hit_range(other, Some(a), from));
    assert!(b.in_hit_range(other, None, from));
    assert!(b.in_hit_range(a, Some(other), b.grid(other)));
    b.remove_buff(hidden);
    assert!(b.in_hit_range(other, Some(a), from));
}
