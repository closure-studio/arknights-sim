use super::super::tests::{DATA, frames, managers, neighbours, node, run};
use super::*;
use crate::engine::{BlackboardValue as V, By, Reason, action::BUFF, projectile};
use crate::entity::Aim;
use crate::stage::{
    Run,
    prefab::shipped::{LEVEL_INPUTS, Shipped},
};
use serde_json::json;

const DEBUFF: &str = "enemy_sggem_t[debuff]";
/// Where the first operator is, on the road.
const HERE: Grid = at(3, 5);
/// Where the second one is.
const WALL: Grid = at(4, 5);

const fn at(row: i32, col: i32) -> Grid {
    Grid { row, col }
}
/// The level that has the gem, of which the tests take it.
fn shipped() -> Run {
    Run::load(&DATA, "act35side_01", &LEVEL_INPUTS, &Default::default()).unwrap()
}
/// The board of level_act35side_02, with these `gems_type` on the tiles.
fn field(tiles: &[(Grid, f32)]) -> (B, Id, Id) {
    edited(tiles, |_| {})
}
fn edited(tiles: &[(Grid, f32)], edit: impl FnOnce(&mut Run)) -> (B, Id, Id) {
    let board = [("attack_speed", -60.), ("max_hp", 0.1), ("atk", 0.1)];
    let board = board.map(|(key, value)| (key, V::Number(value)));
    neighbours(managers(GEMS, &board).unwrap(), |run| {
        for &(at, kind) in tiles {
            let tile = run.stage.map.tile_mut(at);
            tile.board.put("gems_type", V::Number(kind));
        }
        let from = shipped();
        let gem = from.stage.enemies.position(GEM).unwrap();
        run.stage.enemies.0.push(from.stage.enemies.0[gem].clone());
        run.enemies.push(from.enemies[gem].clone());
        run.templates.extend(from.templates);
        edit(run);
    })
}
fn state(b: &B) -> &Gems {
    b.env(GEMS).unwrap().find().unwrap()
}
fn gem(b: &B, at: Grid) -> Id {
    state(b).gems.get(&at).unwrap().enemy.lock(b).unwrap()
}
type Near = (Vec<Grid>, Vec<Grid>);
/// The tiles of each area, and of its patches the clear gems and the polluted ones next to them.
fn areas(b: &B) -> Vec<(Vec<Grid>, Vec<Near>)> {
    let patch = |own: &Patch| (own.clear.clone(), own.near.clone());
    let each = state(b).areas.iter();
    let each = each.map(|(_, own)| (own.tiles.clone(), own.patches.iter().map(patch).collect()));
    each.collect()
}
fn has(b: &B, id: Id, key: &str) -> bool {
    b.enabled_buffs(id, key, By::Anyone).count() > 0
}
fn sides(b: &B, id: Id, kind: &str) -> Vec<&'static str> {
    let mut sides = vec!["down", "up", "left", "right"];
    sides.retain(|side| has(b, id, &format!("{kind}_effect[{side}]")));
    sides
}
fn tell(b: &mut B, name: &str, id: Id) {
    b.trigger_unit_env(GEMS, Some(name), id, None);
}

/// 2836DD4, 2835588 and 2837718.
#[test]
fn the_map_says_where_gems_are_from_the_start() {
    let (b, id, wall) = field(&[
        (at(3, 0), 2.),
        (at(3, 2), 1.),
        (at(3, 3), 2.),
        (HERE, 2.),
        (at(3, 6), 1.),
        (WALL, 2.),
        (at(5, 4), 3.),
        (at(1, 5), 1.),
    ]);
    let held: Vec<_> = b
        .all_tiles()
        .filter(|&at| b.has_gem(at, false) == Some(true))
        .collect();
    assert_eq!(held, [at(1, 5), at(3, 2), at(3, 3), HERE, at(3, 6)]);
    assert_eq!([true, false].map(|links| b.gem_count(links)), [Some(5); 2]);
    // What the map says stays where no gem can be, and (1, 5) stays as it is, though it is clear as a whole.
    assert_eq!(
        areas(&b),
        [
            (vec![at(1, 5)], vec![(vec![at(1, 5)], vec![])]),
            (vec![at(3, 0)], vec![]),
            (
                vec![at(3, 2), at(3, 3)],
                vec![(vec![at(3, 2)], vec![at(3, 3)])]
            ),
            (
                vec![HERE, WALL, at(3, 6)],
                vec![(vec![at(3, 6)], vec![HERE])]
            ),
        ]
    );
    for (at, clear) in [(at(3, 2), true), (at(3, 3), false)] {
        let gem = gem(&b, at);
        assert_eq!(b.grid(gem), at);
        assert_eq!(
            (b.unit(gem).mode == 1, b.enemy(gem).unharmful),
            (clear, clear)
        );
        assert!(!has(&b, gem, "enemy_sggem_t[link]"));
    }
    assert!(has(&b, id, DEBUFF) && has(&b, wall, DEBUFF));
    // Whatever else has been born since has the buff of the environment.
    let (gems, others): (Vec<_>, Vec<_>) = b
        .enemies()
        .map(|(id, own)| (id, &*own.level_key == GEM))
        .partition(|own| own.1);
    let given = |own: &(Id, bool)| has(&b, own.0, "env_act35side[enemy]");
    assert!(gems.len() == 5 && !others.is_empty());
    assert!(!gems.iter().any(given) && others.iter().all(given));
    let (b, id, _) = field(&[(HERE, 1.)]);
    assert!(!has(&b, id, DEBUFF));
}

/// 2833AE0, 2837F70 and 2834F14.
#[test]
fn an_area_goes_with_its_last_polluted_gem() {
    let tiles = [(at(3, 1), 1.), (at(3, 2), 2.), (at(3, 3), 1.), (HERE, 2.)];
    let (mut b, id, _) = field(&tiles);
    let row = [at(3, 1), at(3, 2), at(3, 3)];
    let near = |own| (vec![own], vec![row[1]]);
    let first = (row.to_vec(), vec![near(row[0]), near(row[2])]);
    assert_eq!(areas(&b)[0], first);
    let gems = row.map(|at| gem(&b, at));
    let copy = b.clone();
    tell(&mut b, "event_switch_to_clear", gems[1]);
    assert!(gems.iter().all(|&gem| !b.alive(gem)));
    assert_eq!((areas(&b).len(), b.gem_count(true)), (1, Some(1)));
    assert!(
        row.iter()
            .all(|at| state(&b).cells.get(at).unwrap().kind.is_none())
    );
    assert!(gems.iter().all(|&gem| copy.alive(gem)) && areas(&copy)[0] == first);
    // An event without its name, or of someone who is no enemy, does nothing.
    let here = gem(&b, HERE);
    b.trigger_unit_env(GEMS, None, here, None);
    tell(&mut b, "event_switch_to_clear", id);
    assert!(b.alive(here) && has(&b, id, DEBUFF));
    tell(&mut b, "event_switch_to_clear", here);
    assert!(!b.alive(here) && !has(&b, id, DEBUFF));

    // With another one it stays, and the clear ones are one patch.
    let (mut b, ..) = field(&[(row[0], 1.), (row[1], 2.), (row[2], 2.)]);
    let second = gem(&b, row[1]);
    tell(&mut b, "event_switch_to_clear", second);
    let patch = (row[..2].to_vec(), vec![row[2]]);
    assert_eq!(areas(&b), [(row.to_vec(), vec![patch])]);
    assert_eq!(b.gem_count(true), Some(3));
}

/// 2833E94 and 28373F4, as the buff of the clear gem tells it.
#[test]
fn a_clear_gem_hands_damage_on_to_the_polluted_ones_that_its_patch_touches() {
    let row = [at(3, 1), at(3, 2), at(3, 3), at(3, 4)];
    let tiles = [(row[0], 2.), (row[1], 1.), (row[2], 2.), (row[3], 2.)];
    let (mut b, ..) = field(&tiles);
    let gems = row.map(|at| gem(&b, at));
    let hp = |b: &B| gems.map(|id| b.unit(id).hp);
    let list = node("enemy_sggem_t[clear]", "TriggerEnvSystem", &[]).unwrap();
    let before = hp(&b);
    run(&mut b, gems[2], &list, &[]);
    assert_eq!(hp(&b), before);
    run(&mut b, gems[1], &list, &[]);
    let after = hp(&b);
    let hurt = [0, 1, 2, 3].map(|i| after[i] < before[i]);
    assert_eq!(hurt, [true, false, true, false]);
    let shown = gems.map(|id| sides(&b, id, "trans"));
    assert_eq!(shown, [vec!["right"], vec![], vec!["left"], vec![]]);
}

/// 3166EA0, 2835CE0 and 2838698.
#[test]
fn a_link_gem_joins_the_areas_beside_it() {
    let link = node("trap_sglink_t", "Act35SideSummonLinkGem", &[]).unwrap();
    let name = "Act35SideCheckIfOnGemsTile";
    let on = node("enemy_sgactr[gems]", name, &[]).unwrap();
    let off = node("enemy_sgbird[spawn]", name, &[]).unwrap();
    let (left, right) = (at(3, 4), at(3, 6));
    let (mut b, id, _) = field(&[(left, 2.), (right, 2.)]);
    let asks = |b: &mut B, id| [&on, &off].map(|list| run(b, id, list, &[]).0);
    assert_eq!(asks(&mut b, id), [false, true]);
    assert_eq!(areas(&b).len(), 2);
    assert!(run(&mut b, id, &link, &[]).0);
    // It counts only for whoever asks for links too.
    assert_eq!(
        [true, false].map(|links| b.gem_count(links)),
        [Some(3), Some(2)]
    );
    assert_eq!(asks(&mut b, id), [false, false]);
    let one = (vec![HERE], vec![left, right]);
    assert_eq!(areas(&b), [(vec![left, HERE, right], vec![one])]);
    let new = gem(&b, HERE);
    assert!(has(&b, new, "enemy_sggem_t[link]") && b.unit(new).mode == 1);
    assert_eq!(sides(&b, new, "link"), ["left", "right"]);
    let gems = [left, right].map(|at| gem(&b, at));
    assert_eq!(asks(&mut b, gems[0]), [true, false]);
    // There is a gem already.
    assert!(run(&mut b, id, &link, &[]).0);
    assert_eq!(gem(&b, HERE), new);
    tell(&mut b, "event_switch_to_clear", gems[0]);
    assert!(b.alive(new));
    tell(&mut b, "event_switch_to_clear", gems[1]);
    assert!(!b.alive(new) && b.gem_count(true) == Some(0));
    // Alone it is clear as a whole.
    assert!(run(&mut b, id, &link, &[]).0);
    assert_eq!((b.gem_count(true), areas(&b)), (Some(0), vec![]));
}

/// 3165818, 3165B08, 3165558, 316648C, 31661CC and 31667B0.
#[test]
fn the_nodes_plant_and_raze_gems() {
    let name = "Act35SideSummonGemsInFourDirections";
    let cross = node("enemy_sgactr[fourDir]", name, &[]).unwrap();
    let name = "Act35SideAssignGemsCountToBlackboard";
    let count = node("enemy_sgactr[count]", name, &[]).unwrap();
    let raze = node("trap_sgray[eliminate]", "Act35SideEliminateGems", &[]).unwrap();
    let plant = node("enemy_sgbtle[spawn]", "Act35SideSummonGems", &[]).unwrap();
    let name = "Act35SideCheckNotOnExcludedTile";
    let fits = node("enemy_sgbtle[mode]", name, &[]).unwrap();
    let name = "Act35SideSummonGemsInRange";
    let square = node("enemy_sgrich[spawn]", name, &[]).unwrap();
    let owner = [("_targetType", json!("BUFF_OWNER"))];
    let range = node("enemy_sgactr[spawn]", name, &owner).unwrap();
    let shot = [("_useInProjectile", json!(true))];
    let shot = node("enemy_sgactr[spawn]", name, &shot).unwrap();
    let (new, id, wall) = field(&[]);

    let mut b = new.clone();
    assert!(run(&mut b, id, &cross, &[]).0);
    // Four to the left up to the start, two to the right before the end, two down, and none on the wall.
    assert_eq!(b.gem_count(false), Some(9));
    assert!(has(&b, id, DEBUFF));
    let counts = |b: &mut B, most: f32| {
        let (done, board) = run(b, id, &count, &[("max_target", V::Number(most))]);
        assert!(done);
        board.number("cnt")
    };
    let least = [3., 0., 20.].map(|most| counts(&mut b, most));
    assert_eq!(least, [Some(3.), Some(9.), Some(9.)]);
    // It faces left.
    assert_eq!(b.unit(id).direction, 3);
    assert!(run(&mut b, id, &raze, &[]).0);
    let left = areas(&b).into_iter().map(|own| own.0);
    let down = vec![at(1, 5), at(2, 5)];
    assert_eq!(left.collect::<Vec<_>>(), [down, vec![at(3, 6), at(3, 7)]]);
    assert!(!has(&b, id, DEBUFF));

    let mut b = new.clone();
    assert!(run(&mut b, id, &plant, &[]).0 && !run(&mut b, id, &plant, &[]).0);
    assert!(!run(&mut b, wall, &plant, &[]).0);
    assert_eq!(b.gem_count(true), Some(1));
    assert!(run(&mut b, id, &fits, &[]).0);
    assert!(b.bars_gems(at(3, 0)) && b.bars_gems(at(3, 8)) && !b.bars_gems(WALL));

    fn held(b: &B) -> Vec<Grid> {
        let holds = |at: &Grid| b.has_gem(*at, true) == Some(true);
        b.all_tiles().filter(holds).collect()
    }
    let mut b = new.clone();
    assert!(run(&mut b, id, &square, &[]).0);
    assert_eq!(held(&b), [HERE]);
    let radius = [("range_radius", V::Number(1.))];
    assert!(run(&mut b, id, &square, &radius).0);
    // With the corner at (4, 4), which is farther away than 1.
    let around = [at(2, 5), at(3, 4), HERE, at(3, 6), at(4, 4)];
    assert_eq!(held(&b), around);

    let boxed = |b: &B, from: Grid| {
        let mut tiles = b.footprint("x-5", from, 0);
        let fits = |at: &Grid| b.on_map(*at) && !b.tile(*at).highland && !b.bars_gems(*at);
        tiles.retain(fits);
        tiles.sort_by_key(|at| (at.row, at.col));
        assert!(tiles.len() > 1);
        tiles
    };
    let mut b = new.clone();
    assert!(run(&mut b, id, &range, &[]).0);
    assert_eq!(held(&b), boxed(&b, HERE));
    assert!(
        !run(
            &mut b,
            id,
            &range,
            &[("range_id", V::String("none".into()))]
        )
        .0
    );

    let mut b = new.clone();
    let mut s = b.snapshot();
    let board = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&shot, Some(&board), BUFF, &mut s));
    let data = Shipped::open().projectile("projectile_arrow").unwrap();
    let attack = b.unit(wall).modes[0].attack.clone().unwrap();
    let from = at(3, 2);
    s.projectile = b.launch(projectile::Launch {
        data: &data,
        from: projectile::Origin::Unit(wall, attack),
        start: Aim::Tile(from),
        target: Aim::Unit(ObjectPtr::new(&b, id)),
    });
    assert!(b.run_actions(&shot, Some(&board), BUFF, &mut s));
    assert_eq!(held(&b), boxed(&b, from));

    b.remove_env(GEMS);
    for list in [&cross, &count, &raze, &plant, &fits, &square, &range] {
        assert!(!run(&mut b, id, list, &[]).0);
    }
}

/// 28399BC
#[test]
fn only_the_link_trap_needs_a_tile_without_a_gem() {
    let held = at(3, 2);
    let tiles = [(held, 2.)];
    let (b, id, wall) = edited(&tiles, |run| run.squad[1].member.character = LINK.into());
    let asks = |id| {
        let card = b.card_of(id);
        [held, at(3, 0), at(3, 3)].map(|at| b.extra_buildable(at, card))
    };
    assert_eq!(asks(id), [true; 3]);
    assert_eq!(asks(wall), [false, false, true]);
}

/// 283656C goes through the dictionary of areas while gems die, and throws if one of them changes it.
#[test]
fn a_dying_gem_that_makes_the_areas_anew_is_refused() {
    let (mut b, ..) = field(&[(at(1, 5), 1.), (at(3, 2), 2.)]);
    let mut quiet = b.clone();
    quiet.settle_gems();
    assert_eq!(quiet.gem_count(true), Some(1));
    assert!(quiet.game().unwrap().checked_result().is_ok());
    let uid = b.env(GEMS).unwrap().uid;
    let again = Arc::new(|b: &mut B, _: (Option<Id>, Arg)| b.settle_gems());
    b.env_listen(uid, BattleEvent::UnitFinish, again);
    b.settle_gems();
    assert!(b.game().unwrap().checked_result().is_err());
}

#[test]
fn a_gem_node_names_its_environment_and_a_kind() {
    let of = |field, value| {
        let own = [(field, value)];
        let own = node("enemy_sgbtle[spawn]", "Act35SideSummonGems", &own);
        own.err().map(|why| why.to_string())
    };
    assert_eq!(of("_gemsType", json!("Clear")), None);
    for (field, value) in [
        ("_gemsType", "Null"),
        ("_envSystemKey", "env_007_act27side"),
    ] {
        assert!(of(field, json!(value)).unwrap().contains(field));
    }
}

/// enemy_sggem_t[clear] and [polluted]: each hit on a clear gem takes 1 HP of the polluted one beside it, and the one
/// that would take the last makes it clear instead.
#[test]
fn a_polluted_gem_clears_when_its_neighbour_has_been_hit_often_enough() {
    let (left, right) = (at(3, 1), at(3, 2));
    let (mut b, id, _) = field(&[(left, 1.), (right, 2.)]);
    let gems = [left, right].map(|at| gem(&b, at));
    let hit = |b: &mut B| {
        let one = Fp::from(1);
        let info = AttackInfo::new(Fp::from(500), DamageType::Physical, one);
        let mut damage = b.damage_by_atk(Some(id), gems[0], info, false);
        b.apply_modifier(gems[0], &mut damage, false);
    };
    let hp = |b: &B, at: usize| b.unit(gems[at]).hp.as_int();
    let most = hp(&b, 1);
    assert_eq!((hp(&b, 0), most), (20, 20));
    for left in (1..most).rev() {
        hit(&mut b);
        assert_eq!((hp(&b, 0), hp(&b, 1)), (most, left));
    }
    assert_eq!(b.unit(gems[1]).mode, 0);
    hit(&mut b);
    assert!(gems.iter().all(|&gem| !b.alive(gem)));
    assert_eq!(b.gem_count(true), Some(0));
}

/// 26F08F0–26F0924: ON_GAME_START follows the first scheduler advance and PLAYING.
#[test]
fn gems_appear_after_the_first_wave_and_the_playing_state() {
    use crate::trace::Event;
    let run = Run::load(&DATA, "act35side_07", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = B::new(0);
    b.record_trace();
    b.start_game(run.into());
    let mut trace = b.take_trace().unwrap();
    crate::trace::relative(&mut trace);
    let mut rows = trace.iter().map(|r| &r.event);
    assert!(rows.any(|e| matches!(
        e,
        Event::Wave {
            completed: 0,
            state: 0
        }
    )));
    assert!(matches!(
        rows.next(),
        Some(Event::State {
            from: 1,
            to: 2,
            objects: 0,
            buffs: 0
        })
    ));
    assert!(matches!(rows.next(), Some(Event::Allocate { uid: 1, class }) if class == "Enemy"));
    assert!(
        matches!(rows.next(), Some(Event::BuffNew { uid: 1, key, .. }) if key == "enemy_sggem_t[polluted]")
    );
}

/// 3165B08: enemy_10020_sgcat grows by one for each five gems, which it counts all the time. Those that link others do not
/// count.
#[test]
fn an_enemy_grows_with_the_gems_on_the_field() {
    let level = Run::load(&DATA, "act35side_07", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = B::new(0);
    b.start_game(level.into());
    let cat = 'wait: loop {
        assert!(b.fixed_frame_cnt() < 5000);
        frames(&mut b, 1);
        // Those before it would lose the level.
        for id in b.enemies().map(|(id, _)| id).collect::<Vec<_>>() {
            match b.unit_key(id) {
                "enemy_10020_sgcat" => break 'wait id,
                "enemy_10009_sggem" => {}
                _ => b.finish_me(id, Reason::Withdraw),
            }
        }
    };
    let grown = |b: &mut B| {
        frames(b, 10);
        let grown = b.enabled_buffs(cat, "enemy_sgcat[count]", By::Anyone);
        let grown = grown.count() as i32;
        let unit = b.unit(cat);
        assert_eq!(unit.atk(), Fp::from(800 + 100 * grown));
        assert_eq!(unit.max_hp(), Fp::from(30000 + 2000 * grown));
        (
            b.gem_count(false).unwrap(),
            b.gem_count(true).unwrap(),
            grown,
        )
    };
    assert_eq!(grown(&mut b), (9, 9, 1));
    // Four to the right of (2, 7), and one below.
    b.raze_gems(at(2, 7), 1);
    assert_eq!(grown(&mut b), (5, 5, 1));
    b.raze_gems(at(1, 7), 1);
    assert_eq!(grown(&mut b), (4, 4, 0));
    // Beside a polluted one, without which a link goes at once.
    b.enemy_mut(cat).place((9., 7.));
    frames(&mut b, 1);
    let link = node("trap_sglink_t", "Act35SideSummonLinkGem", &[]).unwrap();
    assert!(run(&mut b, cat, &link, &[]).0);
    assert_eq!(grown(&mut b), (4, 5, 0));
    b.plant_gem(at(6, 9), Kind::Polluted);
    assert_eq!(grown(&mut b), (5, 6, 1));
}

/// The manager with its own level, prefab and enemies.
#[test]
fn a_shipped_level_starts_with_its_gems() {
    let run = shipped();
    let mut b = B::new(0);
    b.start_game(run.into());
    let kind = |at| Some((at, b.tile(at).board.int("gems_type")?));
    let kinds: Vec<_> = b.all_tiles().filter_map(kind).collect();
    frames(&mut b, 300);
    assert!(b.game().unwrap().checked_result().is_ok());
    assert!(!kinds.is_empty());
    for &(at, kind) in &kinds {
        assert_eq!(b.unit(gem(&b, at)).mode == 1, kind == 1);
    }
    assert_eq!(b.gem_count(true), Some(kinds.len()));
}
