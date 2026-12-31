//! The token of char_4230_mcnist, which its third skill throws to another tile.
use super::aphris::{TOKEN, game};
use super::w3_r3::deployed;
use super::*;
use crate::engine::{PlayerSide, Reason};
use crate::entity::card::{Card, CardState};
use crate::stage::GridPosition;

const HIDDEN: &str = "deck_default_hidden";
const REAL: &str = "mcnist_s_3_projectile_real";

const fn tile(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}

/// 335B1B4, 335B490. main_01-01 has its road on row 3, walls at (4, 2), (4, 3), (4, 5) and (4, 6), and the first of
/// the two stands at (3, 5).
#[test]
fn mcnist_the_token_lands_on_the_first_free_tile_before_its_aim() {
    let list = node(REAL, "AssignMcgrafTile", "_options");
    let (mut b, id, _, mut s) = owner();
    assert_eq!(b.grid(id), tile(3, 5));
    let board = b.boards.insert(Blackboard::default());
    let mut lands = |b: &mut Battle, from, to: GridPosition| {
        b.write(Some(&board), "row", V::Number(to.row as f32));
        b.write(Some(&board), "col", V::Number(to.col as f32));
        s.tile = from;
        let done = b.run_actions(&list, Some(&board), BUFF, &mut s);
        let own = b.board(Some(&board));
        let at = tile(own.int("row").unwrap(), own.int("col").unwrap());
        (done, at)
    };
    assert_eq!(
        lands(&mut b, Some(tile(3, 7)), tile(3, 2)),
        (true, tile(3, 7))
    );
    // Somebody stands on the first one.
    assert_eq!(
        lands(&mut b, Some(tile(3, 5)), tile(3, 2)),
        (true, tile(3, 4))
    );
    assert_eq!(
        lands(&mut b, Some(tile(3, 5)), tile(3, 5)),
        (false, tile(3, 5))
    );
    // 335B53C: a wall is not for melee units.
    assert_eq!(
        lands(&mut b, Some(tile(4, 3)), tile(4, 4)),
        (true, tile(4, 4))
    );
    assert_eq!(
        lands(&mut b, Some(tile(4, 3)), tile(4, 2)),
        (false, tile(4, 2))
    );
    // 335B314: neither the row nor the column is the same.
    assert_eq!(
        lands(&mut b, Some(tile(3, 5)), tile(2, 4)),
        (false, tile(2, 4))
    );
    assert_eq!(lands(&mut b, None, tile(3, 2)), (false, tile(3, 2)));
    b.finish_me(id, Reason::Withdraw);
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
    assert_eq!(
        lands(&mut b, Some(tile(3, 5)), tile(3, 2)),
        (true, tile(3, 5))
    );
    let mut s = b.snapshot();
    s.tile = Some(tile(3, 5));
    let empty = b.boards.insert(Blackboard::default());
    let list = node(REAL, "AssignMcgrafTile", "_options");
    assert!(!b.run_actions(&list, Some(&empty), BUFF, &mut s));
}

/// 31D33A4, 278926C and 2788F50.
#[test]
fn mcnist_hides_and_shows_the_card_of_its_token() {
    let hide = |change: &[(&str, bool)]| {
        let mut raw = row("mcnist_s_3_projectile", "HideCardByTokenOrHostUid");
        for &(key, value) in change {
            raw[key] = json!(value);
        }
        checked_node(raw, "_hiddenReason")
    };
    // Any operator with a token has such a card.
    let (mut b, id) = game();
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(attach(&mut b, id, id));
    let c = b.find_card(PlayerSide::Default, TOKEN).unwrap();
    // It is shown while its host is there.
    assert!(b.card(c).reasons.is_empty());
    let soft = hide(&[("_isShow", false), ("_force", false)]);
    let hard = hide(&[("_isShow", false), ("_force", true)]);
    let show = hide(&[("_isShow", true), ("_force", true)]);
    let has = |b: &Battle| b.card(c).reasons.iter().cloned().collect::<Vec<_>>();
    // 2788FFC: one that is not hidden.
    assert!(!b.run_actions(&show, None, BUFF, &mut s));
    assert!(b.run_actions(&soft, None, BUFF, &mut s));
    assert_eq!(has(&b), [HIDDEN]);
    // 27892F8: hidden already.
    assert!(!b.run_actions(&soft, None, BUFF, &mut s));
    assert!(b.run_actions(&hard, None, BUFF, &mut s));
    // 27890F8: another reason keeps it.
    b.card_mut(c).reasons.insert("other".into());
    assert!(b.run_actions(&show, None, BUFF, &mut s));
    assert_eq!(has(&b), ["other"]);
    b.card_mut(c).reasons.clear();

    // 278D1E4: a card without a copy, or one that is out, is hidden without a reason.
    for hides in [
        |card: &mut Card| card.stock = 0,
        |card: &mut Card| card.state = CardState::None,
        |card: &mut Card| card.state = CardState::Using,
    ] {
        let mut b = b.clone();
        hides(b.card_mut(c));
        assert!(b.run_actions(&show, None, BUFF, &mut s));
        assert!(!b.run_actions(&soft, None, BUFF, &mut s));
        assert!(has(&b).is_empty());
        assert!(b.run_actions(&hard, None, BUFF, &mut s));
        assert_eq!(has(&b), [HIDDEN]);
    }
    // The absence of its host is no such state.
    let mut alone = b.clone();
    alone.card_mut(c).host_present = false;
    assert!(!alone.run_actions(&show, None, BUFF, &mut s));

    // One without a token has no such card.
    let (mut other, id, mut t) = deployed("char_102_texas", 0, 3);
    assert_eq!(other.character_data(id).linked, 0);
    assert!(!other.run_actions(&hard, None, BUFF, &mut t));
    // Nor is there anybody.
    s.buff = None;
    assert!(!b.run_actions(&hard, None, BUFF, &mut s));
}

/// 3281B5C with the ability of the shipped skill of the token, whose selector looks ahead.
#[test]
fn mcnist_throws_a_projectile_to_each_tile_of_the_selector() {
    use crate::engine::{Buff, RangeOptions};
    use crate::entity::{Assignment, Family};
    use crate::stage::{AssetKind::Skill, prefab::shipped::Shipped};
    use std::sync::Arc;
    const SHOT: &str = "projectile_chr_mcnist_s3_token_up";
    let list = {
        let mut raw = row(REAL, "EmitProjectileToTileUseSelector");
        assert_eq!(raw["_abilityName"], "EmitProjectile");
        raw["_projectileKey"] = json!(SHOT);
        // Where it lands is no matter of this node.
        raw["_actions"] = json!([]);
        checked_node(raw, "_projectileKey")
    };
    let shipped = Shipped::open();
    let (mut b, id, other) = edited_neighbours(|run| {
        run.shots
            .insert(SHOT.into(), shipped.projectile(SHOT).unwrap());
    });
    let found = shipped
        .ability(Skill, "sktok_mcgraf", "EmptyAbility")
        .unwrap();
    b.unit_mut(other).searches = Arc::new(found.searches);
    b.set_up_searches(other);
    let thrown = b.make_abilities(other, &found.specs).pop().unwrap();
    let data = Assignment {
        family: Family::General,
        signal: None,
        range: RangeOptions {
            id: Some("x-6".into()),
            radius: -1.,
        },
        board: Arc::default(),
    };
    b.give_ability(&thrown, other, &data);
    b.attach_ability(&thrown, other, false);
    let parent = Buff {
        key: "thrown".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let mut s = b.snapshot();
    s.source = Some(other);
    s.buff = b.give_ability_buff(&thrown, id, &Arc::new(parent.into()));
    let board = b.boards.insert(Blackboard::default());
    let mut nameless = b.clone();
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    let shots: Vec<_> = b.shots().iter().filter_map(|p| p.lock(&b)).collect();
    let shots: Vec<_> = shots
        .into_iter()
        .filter(|&p| &*b.shot(p).data.key == SHOT)
        .collect();
    let aims: Vec<_> = shots.iter().map(|&p| b.shot(p).trace_at).collect();
    // From (4, 5) downwards neither a wall nor an enemy follows a tile: the farthest one, on row 2 (2B3418C).
    assert_eq!(b.grid(other), tile(4, 5));
    assert_eq!(aims, [Some((5., 2.))]);
    for &shot in &shots {
        assert_eq!(b.shot(shot).start_at, b.grid(other).center());
        assert_eq!(b.shot_source(shot), Some(id));
    }
    // 3281DA8: nobody has an ability of that name.
    let gone = V::String("Gone".into());
    nameless.write(Some(&board), "ability_name", gone);
    assert!(!nameless.run_actions(&list, Some(&board), BUFF, &mut s));
    // 3281C74: a buff that comes from no ability.
    s.buff = Some(attach(&mut b, id, other));
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}

/// 337146C and 33715F8: the tile of the board, and the direction that the host keeps for its token.
#[test]
fn mcnist_the_token_comes_to_the_tile_of_the_board_as_its_host_says() {
    let list = |turned: bool| {
        let mut raw = row(REAL, "SpawnTokenOnTargetTile");
        // The mode that the shipped buff switches to is one of that token.
        raw["_buffs"] = json!([]);
        raw["_useDirectionFromSharedData"] = json!(turned);
        checked_node(raw, "_tileFromBlackboardFixed")
    };
    let (mut b, id) = game();
    b.set_direction(id, 1);
    let mut s = b.snapshot();
    s.source = Some(id);
    let board = b.boards.insert(Blackboard::default());
    let come = |b: &Battle, at: [Option<i32>; 2], kept: Option<f32>, turned| {
        let mut b = b.clone();
        for (key, value) in ["row", "col"].into_iter().zip(at) {
            if let Some(value) = value {
                b.write(Some(&board), key, V::Number(value as f32));
            }
        }
        if let Some(kept) = kept {
            b.shared_data(id).put("direction", V::Number(kept));
        }
        let done = b.run_actions(&list(turned), Some(&board), BUFF, &mut s.clone());
        let token = b.tokens(id).next();
        (done, token.map(|t| (b.grid(t), b.unit(t).direction)))
    };
    let there = [Some(3), Some(4)];
    let at = |direction| (true, Some((tile(3, 4), direction)));
    assert_eq!(come(&b, there, Some(0.), true), at(0));
    // 3371AD8: nothing kept.
    assert_eq!(come(&b, there, None, true), at(3));
    // 3371BFC: as the host looks.
    assert_eq!(come(&b, there, Some(0.), false), at(1));
    // 3371484, 337149C, 33714BC.
    assert_eq!(come(&b, [Some(3), None], Some(0.), true), (false, None));
    assert_eq!(come(&b, [None, Some(4)], Some(0.), true), (false, None));
    assert_eq!(come(&b, [Some(3), Some(9)], Some(0.), true), (false, None));
}
