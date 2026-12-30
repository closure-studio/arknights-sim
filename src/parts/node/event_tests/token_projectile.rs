use super::*;

#[test]
fn a4_hdbell_knockback_uses_current_direction_and_optional_turn() {
    let mut raw = row(
        "char_hdbell_s1_knock_back",
        "KnockBackWithCharacterDirection",
    );
    let (mut base, source, _, mut s) = owner();
    let enemy = moving_enemy(&mut base);
    s.buff = Some(attach(&mut base, enemy, source));
    base.unit_mut(source).direction = 1;
    base.face_to(enemy, (1., 0.), true, false);
    let board = base.boards.insert(Blackboard::default());
    base.write(Some(&board), "force", V::Number(3.));
    for keep in [false, true] {
        raw["_dontChangeFaceByDirection"] = json!(keep);
        let list = checked_node(raw.clone(), "_dontChangeFaceByDirection");
        let mut b = base.clone();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        let (x, y) = b.enemy(enemy).forced.velocity;
        assert!(x > 0. && y == 0.);
        assert_eq!(b.unit(enemy).left, !keep);
        let mut b = base.clone();
        b.write(Some(&board), "force", V::Number(-10.));
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.enemy(enemy).forced.velocity, (0., 0.));
    }
}
