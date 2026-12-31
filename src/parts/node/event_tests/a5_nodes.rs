use super::*;
use crate::engine::{
    BuffId,
    projectile::{Launch, Origin},
};
use crate::entity::{Aim, Character};
use crate::stage::{GridPosition, prefab::shipped::Shipped};

/// 32816E0: a marked projectile of the target must stand where its range reaches the tile of the target.
#[test]
fn orchd2_is_reached_by_the_range_of_her_marked_projectile() {
    let list = checked_node(
        row("orchd2_t_1_2[born]", "CheckInProjectileRange"),
        "_tagKey",
    );
    let data = Shipped::open().projectile("projectile_portlexi").unwrap();
    let (mut b, id, _, _) = owner();
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let at = b.grid(id);
    // `1-1` is the own tile and the next one ahead; 1 looks to the right.
    for (cols, tag, range, direction, reached) in [
        (0, true, None, None, true),
        (1, true, None, None, false),
        (1, true, Some("1-1"), Some(1.), true),
        (1, true, Some("1-1"), Some(3.), false),
        (0, false, None, None, false),
        (0, true, Some("no such range"), None, false),
    ] {
        let mut b = b.clone();
        let from = GridPosition {
            col: at.col - cols,
            ..at
        };
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Unit(id, attack.clone()),
                start: Aim::Tile(from),
                target: Aim::Tile(from),
            })
            .unwrap();
        let (x, y) = from.center();
        b.shot_mut(shot).position = [x, y, 0.];
        let board = b.shot(shot).payload.board.clone();
        let mut put = |key: &str, value| b.write(Some(&board), key, value);
        if tag {
            put("ignore_build_type_target", V::Number(1.));
        }
        if let Some(range) = range {
            put("ignore_build_type_target_range", V::String(range.into()));
        }
        if let Some(direction) = direction {
            put("ignore_build_type_target_dir", V::Number(direction));
        }
        assert!(!b.run_actions(&list, None, BUFF, &mut s), "not managed");
        let ptr = ObjectPtr::new(&b, shot);
        b.managed_shots(id).push(ptr);
        assert_eq!(
            b.run_actions(&list, None, BUFF, &mut s),
            reached,
            "{cols} {tag} {range:?} {direction:?}"
        );
    }
}

/// 334400C, 2B5E888: the birth lasts as long as the clip, or one second if its clip is stretched to that.
#[test]
fn orchd2_starts_her_birth_again_with_another_clip() {
    let raw = row("orchd2_t_1_2[born]", "ResetBornState");
    let mut plan = Some(Default::default());
    let list = load_with_plan(json!([raw]), &mut plan).unwrap();
    let error = load(json!([raw])).unwrap_err().to_string();
    assert!(error.contains("_animKey"), "{error}");
    let (mut b, id, _) = edited_neighbours(|_| {});
    b.unit_mut(id).clips = Shipped::clips("char_1048_orchd2");
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&list, None, BUFF, &mut s), "not born");
    b.request_state(id, Character::BORN);
    let clip = b.clip_time(id, "Born_2").unwrap().0;
    assert_eq!((clip * 30.).round(), 50.);
    // Fifty and thirty truncated thirtieths stay just below their time.
    for (real, frames) in [(true, 51), (false, 31)] {
        let mut b = b.clone();
        let own = b.character(id).data;
        let run = std::sync::Arc::make_mut(&mut b.running_game().run);
        run.squad[own].deployment.real_born = real;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(
            b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
            "Start_2"
        );
        let mut passed = 0;
        while b.character(id).state() == Character::BORN {
            b.on_tick(|_, _| {});
            passed += 1;
            assert!(passed < 300);
        }
        assert_eq!(passed, frames, "{real}");
    }
}

/// 3199918, 27591D8: the best of all buffs with the key, never past zero, and nothing without such a buff.
#[test]
fn oblvns_takes_the_highest_penetration_of_its_buffs() {
    let mut raw = row("oblvns_t_1[attr]", "AssignHighestBlackboardValueFromBuffs");
    let most = checked_node(raw.clone(), "_blackboardKey");
    raw["_getMax"] = json!(false);
    let least = load(json!([raw])).unwrap();
    let (mut b, id, _) = edited_neighbours(|_| {});
    let give = |b: &mut Battle, res: f32, def: f32| -> BuffId {
        let buff = crate::engine::Buff {
            key: "oblvns_t_1".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        };
        let mut board = Blackboard::default();
        board.put("magic_resist_penetrate", V::Number(res));
        board.put("def_penetrate", V::Number(def));
        let given = crate::entity::AbilityBuff {
            data: std::sync::Arc::new(crate::entity::BuffData {
                alone: true,
                ..buff.into()
            }),
            board: board.into(),
        };
        b.new_buff(id, Some(id), &given, None).unwrap()
    };
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let run = |mut b: Battle, list: &ActionList| {
        let mut s = s.clone();
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "def_penetrate", V::Number(7.));
        assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        let board = b.board(Some(&h));
        ["magic_resist_penetrate", "def_penetrate"].map(|key| board.number(key))
    };
    assert_eq!(run(b.clone(), &most), [None, Some(7.)]);
    give(&mut b, 10., -5.);
    give(&mut b, 25., -8.);
    assert_eq!(run(b.clone(), &most), [Some(25.), Some(0.)]);
    assert_eq!(run(b, &least), [Some(0.), Some(-8.)]);
}
