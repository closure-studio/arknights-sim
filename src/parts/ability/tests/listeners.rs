//! What an ability gives to whoever is on one of its tiles, and how long it holds a tile.
use super::extras::plain;
use super::funnels::dummy;
use super::*;
use crate::entity::BattleSide;
use crate::parts::ability::listener::lease;
use crate::read::Field;
use crate::stage::GridPosition as Grid;
use serde_json::Value;

const BLAZE: From = (Character, "char_1040_blaze2", "AttachListenerToTileAbility");
type From = (AssetKind, &'static str, &'static str);
/// A tile beside the operator, the one on which it stands, and one that is out of its reach.
const FRONT: Grid = Grid { row: 3, col: 4 };
const OWN: Grid = Grid { row: 3, col: 5 };
const FAR: Grid = Grid { row: 3, col: 7 };

const SHU: From = (Character, "char_2025_shu", "AttachListenerToTileAbility");

/// The ability `from` with these changes on an operator, which has all of its effects. The buffs in `names` do nothing.
/// The enemy stands on FAR.
fn listening(
    from: From,
    changes: &[((&str, &str), Value)],
    names: &[&str],
    board: &[(&str, f32)],
) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    let mut own = Shipped::open();
    let index = own.effects(&[
        "blaze2_skill_02_hit_plot",
        "common_firedamage_hit",
        "shu_talent_buff_01",
        "oxi_buff_01",
    ]);
    if from == BLAZE {
        // Its cleaner has a node that is not there yet, and comes after the ability only.
        own.drop(from.0, from.1, "BuffAfterAffecting");
    } else if from == SHU {
        // The one before it gives buffs with such nodes.
        own.drop(from.0, from.1, from.2);
    }
    for (field, value) in changes {
        own.set(from.0, from.1, *field, value.clone());
    }
    let (mut b, id, other) = edited_neighbours(|run| {
        run.templates.extend(KNOWN.clone());
        let named = |name: &&str| (name.to_string(), KNOWN["empty"].clone());
        run.templates.extend(names.iter().map(named));
        run.effects = Some(index);
    });
    let enemy = b.enemies().next().unwrap().0;
    dummy(&mut b, enemy);
    b.overwrite_raw(id, Attribute::BlockCnt, Fp::from(0), true);
    step(&mut b, enemy, FAR);
    let a = attach_of(&own, &mut b, other, from, board);
    (b, a, [id, other, enemy])
}
/// The enemy goes to that tile.
fn step(b: &mut BattleController, enemy: InstanceId, to: Grid) {
    b.enemy_mut(enemy).place(to.center());
    frames(b, 1);
    assert_eq!(b.root_tile(enemy), Some(to));
}

/// How many buffs with this key `act` gives the unit, also those that end at once.
pub(super) fn gives(
    b: &mut BattleController,
    (id, key): (InstanceId, &str),
    act: impl FnOnce(&mut BattleController),
) -> usize {
    let from = b.trace().unwrap().len();
    act(b);
    let own = b.instance_uid(id);
    let new = b.trace().unwrap()[from..].iter().filter(
        |r| matches!(&r.event, Event::BuffNew { uid, key: name, .. } if *uid == own && name == key),
    );
    new.count()
}
/// A buff that lasts, from `source`.
fn give(b: &mut BattleController, id: InstanceId, source: InstanceId, key: &str) {
    let mut data = crate::entity::BuffData::from(crate::entity::Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(key.into());
    let (to, board) = ((id, Some(source)), Blackboard::default());
    b.create_buff(to, &Arc::new(data), board, None, None)
        .unwrap();
}

/// 31557EC, 31559BC and 3155AC4: char_1040_blaze2 burns the enemies on its tiles, and those that leave one. With
/// `_clearEnterBuffWhenEnemyLeave` one that goes from one of its tiles to the next keeps what it has.
#[test]
fn a_tile_gives_buffs_as_its_ability_casts_and_as_an_enemy_comes_or_goes() {
    const ON: &str = "blaze2_s_2[on_tile]";
    const LEFT: &str = "blaze2_s_2[leave_tile]";
    for goes in [false, true] {
        let ends = ("BuffToEnemyTileListener", "_clearEnterBuffWhenEnemyLeave");
        let changes = [(ends, json!(i32::from(goes)))];
        let (mut b, a, [id, _, enemy]) = listening(BLAZE, &changes, &[ON, LEFT], &[]);
        cast(&mut b, &a, id);
        let stays = usize::from(!goes);
        let walk = |b: &mut BattleController, to, comes, leaves, has| {
            let mut after = b.clone();
            assert_eq!(
                gives(&mut after, (enemy, ON), |b| step(b, enemy, to)),
                comes
            );
            assert_eq!(gives(b, (enemy, LEFT), |b| step(b, enemy, to)), leaves);
            assert_eq!(buffs(b, enemy, ON), has, "{goes} {to:?}");
        };
        walk(&mut b, FRONT, 0, 0, 0);
        walk(&mut b, OWN, 1, 0, 1);
        walk(&mut b, FRONT, 0, 1, stays);
        // One as it is a new tile and one for the cast.
        assert_eq!(gives(&mut b, (enemy, ON), |b| cast(b, &a, enemy)), 2);
        assert_eq!(gives(&mut b, (enemy, ON), |b| cast(b, &a, enemy)), 1);
        walk(&mut b, OWN, stays, 1, 1);
        walk(&mut b, FAR, 0, 1, 1);
        b.detach_ability(&a);
        assert_eq!(buffs(&b, enemy, ON), 0);
    }
}

/// 31539A4, 3153D4C and 3153920: char_2025_shu helps the operators on its field, or whoever has its mark.
#[test]
fn a_tile_gives_buffs_to_the_character_on_it_and_to_the_next_one() {
    const ON: &str = "shu_t_1[char]";
    const MARK: &str = "shu_tile_buff[mark]";
    let (mut b, a, [id, other, _]) = listening(SHU, &[], &[ON, MARK], &[]);
    // One as it is a new tile and one for the cast.
    for n in [2, 1] {
        let mut copy = b.clone();
        assert_eq!(gives(&mut copy, (other, ON), |b| cast(b, &a, id)), n);
        assert_eq!(gives(&mut b, (id, ON), |b| cast(b, &a, id)), n);
    }
    b.switch_side(id, BattleSide::Enemy);
    assert_eq!(gives(&mut b, (id, ON), |b| cast(b, &a, id)), 0);
    give(&mut b, id, other, MARK);
    assert_eq!(gives(&mut b, (id, ON), |b| cast(b, &a, id)), 1);
    b.switch_side(id, BattleSide::Ally);

    let from = b.trace().unwrap().len();
    moves(&mut b, id, OWN);
    let came = b.trace().unwrap()[from..].iter();
    let came = came.filter(|r| matches!(&r.event, Event::BuffNew { key, .. } if key == ON));
    assert_eq!(came.count(), 1);
}

/// The operator leaves, and comes back on that tile.
fn moves(b: &mut BattleController, id: InstanceId, to: Grid) -> InstanceId {
    let card = b.card_of(id).unwrap();
    assert!(b.withdraw(id, false, true, false));
    frames(b, 1);
    let how = crate::engine::Spawn {
        force: true,
        free: true,
        ..Default::default()
    };
    let came = b.spawn_card(card, to, 1, how);
    let crate::engine::SpawnResult::Succeeded(Some(id)) = came else {
        panic!("{came:?}");
    };
    id
}

/// 315312C and 3154804: the validators take the side of the source once, with the data of the ability (2B2524C).
#[test]
fn a_listener_keeps_the_side_that_its_owner_had_at_first() {
    let names = [
        "blaze2_s_2[on_tile]",
        "blaze2_s_2[leave_tile]",
        "shu_t_1[char]",
    ];
    for (from, key) in [(BLAZE, names[0]), (SHU, names[2])] {
        for side in [BattleSide::Ally, BattleSide::Enemy] {
            let (mut b, a, [id, other, enemy]) = listening(from, &[], &names, &[]);
            step(&mut b, enemy, OWN);
            b.switch_side(other, side);
            let to = if from == BLAZE { enemy } else { id };
            assert_eq!(
                gives(&mut b, (to, key), |b| cast(b, &a, id)),
                2,
                "{key} {side:?}"
            );
        }
    }
}

const TO_CHARACTERS: &str = "BuffToCharacterTileListener";
/// 3153EF8: `_useBlackList` leaves out devices that say so themselves.
#[test]
fn a_tile_can_leave_out_devices_that_take_no_buffs() {
    const ON: &str = "shu_t_1[char]";
    for (black, marked, n) in [(1, true, 0), (0, true, 2), (1, false, 2)] {
        let changes = [((TO_CHARACTERS, "_useBlackList"), json!(black))];
        let (mut b, a, [id, ..]) = listening(SHU, &changes, &[ON], &[]);
        let data = b.character(id).data;
        let run = Arc::make_mut(&mut b.running_game().run);
        run.squad[data].token = Some(crate::entity::card::TokenData {
            no_tile_buff: marked,
            policy: crate::entity::card::Policy::Default,
            side: BattleSide::Ally,
            infinite: false,
            recharge_once: false,
            hidden: false,
            ignore_excluded: false,
            initial: 0,
            rally: false,
            category: 1,
            rewrite: false,
            rewrite_all: false,
            height_only: false,
            height_by_self: false,
            allow_block: false,
            sync_sp: false,
            resource: false,
            trap: false,
            filter_tags: vec![],
            offset: Grid { row: 0, col: 0 },
        });
        assert_eq!(
            gives(&mut b, (id, ON), |b| cast(b, &a, id)),
            n,
            "{black} {marked}"
        );
    }
}

/// 315358C: with `_includeAllBuildSlots` everybody on the tile, or else only the lowest.
#[test]
fn a_tile_gives_to_the_lowest_character_or_to_all() {
    const ON: &str = "shu_t_1[char]";
    for (all, n) in [(0, 0), (1, 2)] {
        let changes = [((TO_CHARACTERS, "_includeAllBuildSlots"), json!(all))];
        let (mut b, a, [id, other, _]) = listening(SHU, &changes, &[ON], &[]);
        let g = b.root_tile(other).unwrap();
        let card = b.character_data(id).member.card;
        let below = &mut b.character_mut(other).build_condition;
        below.overlap.source("", card, false);
        (b.tile_mut(g).overlap, b.tile_mut(g).buildable) = (true, 3);
        let id = moves(&mut b, id, g);
        assert_eq!(b.occupants(g).collect::<Vec<_>>(), [other, id]);
        let mut copy = b.clone();
        assert_eq!(gives(&mut copy, (other, ON), |b| cast(b, &a, other)), 2);
        assert_eq!(gives(&mut b, (id, ON), |b| cast(b, &a, other)), n);
    }
}

/// 3154938 and 3153258: `_clearBuffWhenAbilityDetached` ends what the tiles have given.
#[test]
fn buffs_from_a_tile_can_outlast_its_ability() {
    for (from, class) in [(BLAZE, "BuffToEnemyTileListener"), (SHU, TO_CHARACTERS)] {
        for (clears, left) in [(0, 1), (1, 0)] {
            let changes = [
                // One that lasts. Those of char_2025_shu end at once.
                ((class, "_buffsWhenCasted"), json!([plain("lasts")])),
                ((class, "_clearBuffWhenAbilityDetached"), json!(clears)),
            ];
            let names = [
                "blaze2_s_2[on_tile]",
                "blaze2_s_2[leave_tile]",
                "shu_t_1[char]",
            ];
            let (mut b, a, [id, _, enemy]) = listening(from, &changes, &names, &[]);
            step(&mut b, enemy, OWN);
            cast(&mut b, &a, id);
            let to = if from == BLAZE { enemy } else { id };
            assert_eq!(buffs(&b, to, "lasts"), 1, "{class}");
            b.detach_ability(&a);
            assert_eq!(buffs(&b, to, "lasts"), left, "{class}");
        }
    }
}

const OXI: From = (Character, "char_4247_oxi", "TimedTileLeaseAbility");
const FIRE: &str = "oxi_fire_field_presence";
/// The field of char_4247_oxi, which takes `count` tiles for 3 s each.
fn field(
    changes: &[((&str, &str), Value)],
    count: f32,
) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    let board = [
        ("oxi_fire_field_lease.talent_duration", 3.),
        ("oxi_fire_field_lease.talent_capacity", count),
    ];
    listening(OXI, changes, &["oxi_shared_fire_field_damage"], &board)
}
fn held(b: &BattleController) -> Vec<Grid> {
    let all = b.all_tiles();
    all.filter(|&g| !b.tile_listeners(g).is_empty()).collect()
}
/// How many effects are made in the next frame because of `act`.
fn made(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> usize {
    let mut idle = b.clone();
    act(b);
    [&mut *b, &mut idle].map(|b| frames(b, 1));
    let mut last = b.random_trivial().clone();
    let last = last.next();
    let same = |_: &usize| idle.random_trivial().next() == last;
    (0..5).find(same).unwrap()
}

#[test]
fn a_draw_free_lease_keeps_the_tile_without_a_global_index() {
    let mut own = Shipped::open();
    let (mut b, _, id) = edited_neighbours(|run| {
        run.templates.extend(KNOWN.clone());
        run.templates.insert(
            "oxi_shared_fire_field_damage".into(),
            KNOWN["empty"].clone(),
        );
        assert!(run.effects.is_none());
    });
    let board = [
        ("oxi_fire_field_lease.talent_duration", 3.),
        ("oxi_fire_field_lease.talent_capacity", 1.),
    ];
    let a = attach_of(&own, &mut b, id, OXI, &board);
    assert_eq!(
        made(&mut b, |b| assert!(lease::refresh(b, &a, FRONT, None))),
        0
    );
    assert_eq!(held(&b), [FRONT]);
    let key = "marcil_skill_03_range_01";
    own.set(OXI.0, OXI.1, (OXI.2, "_effectKey"), json!(key));
    let why = own.ability(OXI.0, OXI.1, OXI.2).err().unwrap().to_string();
    assert!(why.contains(key) && why.contains("_effectKey"), "{why}");
}

/// 8437954 and 8438088: a tile is held until its time after the last visit is over.
#[test]
fn a_leased_tile_lasts_its_time_from_the_last_visit_on() {
    let (mut b, a, [_, _, enemy]) = field(&[], 2.);
    step(&mut b, enemy, FRONT);
    assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![], 0));
    let visit = |b: &mut BattleController, time: Option<i32>| {
        assert!(lease::refresh(b, &a, FRONT, time.map(Fp::from)));
        assert_eq!((held(b), buffs(b, enemy, FIRE)), (vec![FRONT], 1));
    };
    assert_eq!(made(&mut b, |b| visit(b, None)), 1);
    pass(&mut b, &a, 60);
    assert_eq!(made(&mut b, |b| visit(b, None)), 0);
    let mut short = b.clone();
    visit(&mut short, Some(1));
    for (mut b, last) in [(b, 89), (short, 30)] {
        pass(&mut b, &a, last);
        assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![FRONT], 1));
        pass(&mut b, &a, 1);
        assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![], 0));
        assert!(!lease::refresh(&mut b, &a, FRONT, Some(Fp::from(0))));
        assert_eq!(made(&mut b, |b| visit(b, None)), 1);
        b.detach_ability(&a);
        assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![], 0));
    }
}

/// 299C8E4: a skin can have another effect in place of the one of the field, here one that draws nothing.
#[test]
fn a_leased_tile_shows_the_effect_that_its_owner_has_instead() {
    let (mut b, a, [_, other, _]) = field(&[], 2.);
    let mut skinned = b.clone();
    let turn = json!([{
        "$type": "EffectRandomRotate", "_ignoreOwnerValid": true,
        "_rotateAlongXAxis": true, "_rotateAlongYAxis": false, "_rotateAlongZAxis": false,
        "_minRotateAngleAlongXAxis": 0, "_maxRotateAngleAlongXAxis": 1,
    }]);
    let raw = json!({
        "replace": {(b.unit_key(other)): {"oxi_buff_01": "plain"}},
        "effects": {"oxi_buff_01": turn, "plain": null},
    });
    let read = |log: &Log| {
        crate::parts::effect::Index::read(Field::root(log, Path::new("effect_index.json"), &raw))
    };
    let run = &mut skinned.running_game().run;
    Arc::make_mut(run).effects = Some(Arc::new(Log::load(read).unwrap()));
    for (b, n) in [(&mut b, 1), (&mut skinned, 0)] {
        let new = made(b, |b| assert!(lease::refresh(b, &a, FRONT, None)));
        assert_eq!(new, n);
        // It is released under the same key, and comes back with the next visit.
        pass(b, &a, 91);
        assert_eq!(held(b), []);
        let new = made(b, |b| assert!(lease::refresh(b, &a, FRONT, None)));
        assert_eq!(new, n);
    }
}

/// 8437954 and 305D728: what a new tile meets when all are taken, or if the ability is cast on it already.
#[test]
fn a_lease_beyond_its_capacity_is_refused_or_ends_the_oldest() {
    const FULL: (&str, &str) = (OXI.2, "_rejectNewWhenFull");
    for (rejects, second, holds) in [(1, false, FRONT), (0, true, OWN)] {
        let (mut b, a, [id, ..]) = field(&[(FULL, json!(rejects))], 1.);
        assert!(lease::refresh(&mut b, &a, FRONT, None));
        assert_eq!(lease::refresh(&mut b, &a, OWN, None), second);
        assert_eq!(held(&b), [holds]);
        pass(&mut b, &a, 91);
        assert!(lease::refresh(&mut b, &a, FAR, None));
        assert_eq!(held(&b), [FAR]);
        pass(&mut b, &a, 91);
        cast(&mut b, &a, id);
        assert!(!lease::refresh(&mut b, &a, OWN, None));
    }
    // The oldest is the one whose last visit is.
    let (mut b, a, _) = field(&[(FULL, json!(0))], 2.);
    for g in [FRONT, OWN, FRONT, FAR] {
        assert!(lease::refresh(&mut b, &a, g, None));
    }
    assert_eq!(held(&b), [FRONT, FAR]);
    // 305D5C4: without the entry of a key it has no tiles.
    let (mut b, a, _) = listening(OXI, &[], &["oxi_shared_fire_field_damage"], &[]);
    assert!(!lease::refresh(&mut b, &a, FRONT, None));
    assert_eq!(held(&b), []);
}

/// 32C6C60: whoever has oxi_t_2_trail leaves a field of its source behind. Another ability with the name of the field
/// does not hide it (67A3AE4).
#[test]
fn a_trail_leases_each_tile_to_which_its_owner_comes() {
    let (mut b, a, [id, other, enemy]) = field(&[], 2.);
    let trail = "oxi_t_2_trail";
    // This one has no such ability.
    let mut copy = b.clone();
    give(&mut copy, enemy, id, trail);
    step(&mut copy, enemy, FRONT);
    assert_eq!(held(&copy), []);
    step(&mut b, enemy, FRONT);
    let first = b.unit(other).attached[0].clone();
    assert!(first != a);
    let name = b.ability(&a).meta.name.clone();
    Arc::make_mut(&mut b.ability_mut(&first).meta).name = name;
    give(&mut b, enemy, other, trail);
    assert_eq!(held(&b), [FRONT]);
    step(&mut b, enemy, OWN);
    assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![FRONT, OWN], 1));
    step(&mut b, enemy, FAR);
    assert_eq!((held(&b), buffs(&b, enemy, FIRE)), (vec![FRONT, OWN], 0));
    b.detach_ability(&a);
    step(&mut b, enemy, FRONT);
    assert_eq!(held(&b), []);
}
