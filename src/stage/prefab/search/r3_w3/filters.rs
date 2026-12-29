use super::*;
use crate::stage::{GridPosition as Grid, map::MotionMode};
use serde_json::json;

#[test]
fn ju_includes_half_hp_but_excludes_cripple() {
    let (mut b, owner, a, _) = crowd();
    let s = selector(&mut b, owner, "skill/skchr_ju_1", 2473391087346932474);
    b.unit_mut(a).hp = b.unit(a).max_hp() / Fp::from(2);
    assert!(b.validates(&s, a));
    assert_eq!(pick(&mut b, &s, &[a]), [a]);
    mark(&mut b, a, "cripple", vec![]);
    assert!(pick(&mut b, &s, &[a]).is_empty());
    b.unit_mut(a).hp = b.unit(a).max_hp();
    assert!(!b.validates(&s, a));
}

#[test]
fn nhtank_checks_tile_height_and_indigo_live_flags_before_limiting() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1272_nhtank",
        -9076874960419438067,
    );
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.character_mut(c).tile = b.grid(a);
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    let s = selector(
        &mut b,
        owner,
        "character/char_469_indigo",
        8320547654528544258,
    );
    mark(&mut b, c, "bind", vec![Flag::Unmovable]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    assert!(b.remove_buff_by_key(c, "bind"));
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
}

#[test]
fn aprot_adds_its_blockee_once_even_outside_the_circle() {
    let (mut b, owner, a, _) = crowd();
    let s = selector(
        &mut b,
        owner,
        "character/char_4025_aprot2",
        -6175053270633386864,
    );
    b.add_blockee(owner, a);
    let mut random = b.random_imp().clone();
    assert_eq!(pick(&mut b, &s, &[a]), [a]);
    assert_eq!(b.find_targets_at(&s, (100., 100.), None).unwrap(), [a]);
    assert_eq!(b.random_imp().next(), random.next());
    mark(&mut b, a, "invincible", vec![Flag::Invincible]);
    assert!(
        b.find_targets_at(&s, (100., 100.), None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn papyrs_starts_at_the_input_tile_and_restarts_each_search() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        a,
        "projectile/projectile_chr_papyrs",
        7310907790754090486,
    );
    let mut board = crate::engine::Blackboard::default();
    board.put(
        "chain.max_target",
        crate::engine::BlackboardValue::Number(1.),
    );
    b.read_selector_board(&s, &board);
    let at = b.ability_position(a);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [a]);
    board.put(
        "chain.extra_value",
        crate::engine::BlackboardValue::Number(1.),
    );
    b.read_selector_board(&s, &board);
    assert_eq!(b.find_targets_at(&s, at, None).unwrap(), [a, c]);
    assert!(
        b.find_targets_at(&s, (at.0 - 1., at.1), None)
            .unwrap()
            .is_empty()
    );
    let by = b.reference(a);
    for id in [a, c] {
        b.unit_mut(id).hp = b.unit(id).max_hp();
    }
    b.unit_mut(c).created = b.unit(a).created + Fp::from(1);
    let mut pair = vec![a, c];
    let sort = crate::parts::sorts(39).unwrap();
    b.rank(&mut pair, sort, &by, 2);
    assert_eq!(pair, [c, a]);
    b.unit_mut(a).hp = Fp::from(10);
    b.rank(&mut pair, sort, &by, 2);
    assert_eq!(pair, [a, c]);
}

#[test]
fn inside_checks_ammo_without_requiring_an_active_cast() {
    let v = validator("character/char_498_inside", -9044766189154137248);
    let (mut b, _, id) = edited_neighbours(|_| {});
    b.skill_mut(id).duration_type = 1;
    assert!(v.class.validates(&b, id));
    b.skill_mut(id).duration_type = 0;
    assert!(!v.class.validates(&b, id));
}

fn filtered(b: &mut BattleController, s: &SelectorRef, mut tiles: Vec<Grid>) -> Vec<Grid> {
    b.selector(s)
        .class
        .clone()
        .post_filter_tiles(b, s, &mut tiles);
    tiles
}

#[test]
fn kafka_shuffles_once_and_promotes_enemies_without_dropping_empty_tiles() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let s = selector(&mut b, owner, "skill/skchr_kafka_2", 707390726095864463);
    let a = Grid { row: 1, col: 1 };
    let c = Grid { row: 1, col: 2 };
    b.set_position(id, c.center());
    b.update_current_tile(id, false);
    let mut random = b.random_imp().clone();
    assert_eq!(filtered(&mut b, &s, vec![a, c]), [c, a]);
    random.next();
    b.set_position(id, (4., 1.));
    b.update_current_tile(id, false);
    let mut shuffled = vec![a, c];
    random.shuffle(&mut shuffled, 2);
    assert_eq!(filtered(&mut b, &s, vec![a, c]), shuffled);
    assert_eq!(b.random_imp().next(), random.next());
}

#[test]
fn doroth_keeps_a_flying_enemy_tile_but_not_a_character_tile() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let s = selector(
        &mut b,
        owner,
        "character/char_4048_doroth",
        -7000181603759254023,
    );
    let at = Grid { row: 1, col: 1 };
    b.set_position(id, at.center());
    b.update_current_tile(id, false);
    let tiles = vec![b.grid(owner), at];
    assert!(filtered(&mut b, &s, tiles.clone()).is_empty());
    b.set_motion(id, MotionMode::Fly);
    assert_eq!(filtered(&mut b, &s, tiles), [at]);
}

#[test]
fn ddlamb_rounds_the_input_instead_of_using_the_owner() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let s = selector(
        &mut b,
        owner,
        "projectile/projectile_enemy_ddlamb",
        8909284416191518372,
    );
    assert_eq!(b.find_tiles_at(&s, (2.49, 1.)), [Grid { row: 1, col: 2 }]);
    assert_eq!(b.find_tiles_at(&s, (2.5, 1.)), [Grid { row: 1, col: 3 }]);
    assert!(b.selector_contains(&s, (100., 100.), false));
}

#[test]
fn unsupported_filter_settings_name_the_shipped_field() {
    for (key, path, field, bad) in [
        (
            "character/char_423_blemsh",
            -8966484943908287186,
            "_abnormalComboWithHighPriority",
            json!(99),
        ),
        (
            "enemy/enemy_1272_nhtank",
            -9076874960419438067,
            "_heightType",
            json!(99),
        ),
        (
            "character/char_469_indigo",
            8320547654528544258,
            "_abnormalFlags",
            json!([999]),
        ),
        (
            "projectile/projectile_chr_papyrs",
            7310907790754090486,
            "_extraValidator",
            json!([0, 31]),
        ),
        (
            "projectile/projectile_chr_papyrs",
            7310907790754090486,
            "_filterType",
            json!(999),
        ),
        (
            "character/char_498_inside",
            -9044766189154137248,
            "_checkTypes",
            json!([2]),
        ),
        (
            "skill/skchr_kafka_2",
            707390726095864463,
            "_extraFilterTypeList",
            json!([1]),
        ),
    ] {
        Shipped::sample(key, &[(field, bad)], |_, _, h| {
            let component = &h.components[&h.ids[&path]];
            let errors = Faults::read(|f| {
                if component.name.ends_with("Validator") {
                    super::super::ability::read_validator(f, h, component, None, &mut Vec::new())?;
                } else {
                    super::super::selector(
                        f,
                        h,
                        Some(path),
                        component.name.ends_with("TileSelector"),
                    )?;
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
