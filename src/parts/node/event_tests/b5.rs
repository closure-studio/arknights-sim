use super::*;

#[test]
fn roland_only_writes_a_cardinal_grid_difference() {
    let action = node(
        "roland_rabbtr_dir_set",
        "AssignRelativeDirectionToBB",
        "_sourceType",
    );
    let (mut b, id, _, mut s) = owner();
    let source = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, source));
    let h = b.boards.insert(Blackboard::default());
    let (x, y) = b.grid(id).center();
    for (dx, dy, want) in [
        (0., 2., Some(0)),
        (2., 0., Some(1)),
        (0., -2., Some(2)),
        (-2., 0., Some(3)),
        (-2., 1., None),
        (0., 0., None),
    ] {
        b.set_position(source, (x + dx, y + dy));
        b.write(Some(&h), "direction", V::Number(-1.));
        assert_eq!(
            b.run_actions(&action, Some(&h), BUFF, &mut s),
            want.is_some()
        );
        assert_eq!(b.board(Some(&h)).int("direction"), Some(want.unwrap_or(-1)));
    }
}

#[test]
fn roland_idle_reset_requires_a_character_not_a_turn() {
    let reset = node(
        "roland_rabbtr_dir_ctrl[reset]",
        "TryResetCharacterFaceIdleDirection",
        "_target",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    b.set_direction(id, 1);
    b.unit_mut(id).face_to = (-1., 0.);
    s.buff = Some(attach(&mut b, id, id));
    assert!(b.run_actions(&reset, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (1., 0.));
    assert!(b.run_actions(&reset, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&reset, None, BUFF, &mut s));
}

#[test]
fn play_bgm_requires_the_snapshot_source_and_a_string() {
    let action = node(
        "play_bgm_when_buff_finish",
        "PlayBGM",
        "_needSourceStateRunning",
    );
    let (mut b, _, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "bgm", V::Number(1.));
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "bgm", V::String("1".into()));
    assert!(b.run_actions(&action, Some(&h), BUFF, &mut s));
    s.source = None;
    assert!(!b.run_actions(&action, Some(&h), BUFF, &mut s));
}
