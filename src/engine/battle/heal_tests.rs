use super::ability_tests::{SPOT, input, load};
use super::buff_tests::{buff, flagged, stunning};
use super::side_tests::{DATA, advance_until, start, targets};
use super::*;
use crate::engine::{Attribute, Buff, Flag, InstanceId, Operation, Shape};
use crate::entity::DamageType;
use crate::trace::Trace;

const BUBBLE: &str = "char_381_bubble";
const TUYE: &str = "char_402_tuye";

/// Spot at F1 and Bubble on `tile` at F4, in a stage whose first enemy comes long after. Spot is in
/// mode 1, whose range is the nine tiles around it with its `skill` 0.
fn beside(skill: i32, tile: (i32, i32)) -> (BattleController, InstanceId, InstanceId) {
    let mut input = input(&[(SPOT, 1, (2, 2), 1), (BUBBLE, 4, tile, 1)]);
    (input.squad[0].skill, input.squad[0].skill_level) = (skill, skill + 1);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut battle = start(run);
    advance_until(&mut battle, |b| b.operators().count() == 2);
    let ids: Vec<_> = battle.operators().map(|(id, _)| id).collect();
    assert!(battle.switch_mode(ids[0], 1).unwrap());
    (battle, ids[0], ids[1])
}

fn pair() -> (BattleController, InstanceId, InstanceId) {
    beside(0, (2, 3))
}

/// 60-p53 battle 0: UID 14 on (2,2) finds allies on (2,3), (1,2) and (1,3) in mode 1 (#6532,
/// #47010, #72818).
#[test]
fn a_heal_reaches_the_range_of_the_skill_in_its_mode_only() {
    for (skill, tile, reached) in [(0, (3, 3), true), (0, (3, 4), false), (-1, (3, 3), false)] {
        let (mut b, spot, bubble) = beside(skill, tile);
        let max = b.unit(bubble).max_hp();
        b.unit_mut(bubble).hp = Fp::from_raw(max.raw_value() / 2);
        assert_eq!(heal(&b, spot), reached.then_some(bubble), "{tile:?}");
        let shapes = &b.ranges.get(&b.unit(spot).ranges[0]).shapes;
        let (center, size) = ((0., 0.), (1., 1.));
        assert_eq!(**shapes, [Shape::Box { center, size }]);
    }
}

/// 150-r5.10 F1570. In the flight of its second skill the object of the trigger is a child of the one of the
/// selector. That one loads its range later and switches the boxes below it off (2A9448C), and their
/// Collider2D.bounds are then only the point of their object. A group loads its own range first.
#[test]
fn a_trigger_below_a_range_that_loads_later_finds_only_who_is_on_its_point() {
    let deck = [
        ("char_102_texas", 1, (2, 3)),
        ("char_4222_taraxa", 60, (2, 4)),
    ];
    let mut setup = input(&deck.map(|(key, frame, tile)| (key, frame, tile, 1)));
    let m = &mut setup.squad[1];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 80, 1, 7);
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let [older, own] = [0, 1].map(|i| b.operators().nth(i).unwrap().0);
    let found = |b: &BattleController, mode: usize| {
        let mut b = b.clone();
        let mode = b.unit(own).modes[mode].clone();
        let trigger = mode.trigger.unwrap();
        let selector = b.trigger(&trigger).selector.clone().unwrap();
        let effect = b.ability_selector(&mode.attack.unwrap());
        let mut all = |s| b.find_targets(&s).unwrap();
        (all(selector), effect.map(all))
    };
    b.unit_mut(older).hp = Fp::from(1);
    b.unit_mut(own).hp = Fp::from(500);
    // One object with one range on the ground.
    assert_eq!(found(&b, 0), (vec![older], None));
    assert!(b.switch_ability_mode(own, 5, false, false, false));
    assert_eq!(found(&b, 5), (vec![own], Some(vec![older])));
}

/// Sets the HP of a unit whose maximum is `max`.
fn set_hp(battle: &mut BattleController, id: InstanceId, hp: Fp, max: i32) {
    let unit = battle.unit_mut(id);
    unit.overwrite(Attribute::MaxHp, Fp::from(max));
    unit.hp = hp;
}

fn heal(battle: &BattleController, id: InstanceId) -> Option<InstanceId> {
    let mut battle = battle.clone();
    let trigger = battle.unit(id).triggers[1].clone();
    let found = battle.search_trigger(&trigger, true);
    found.then(|| battle.trigger_target(&trigger)).flatten()
}

fn run_for(battle: &mut BattleController, frames: u32) {
    for _ in 0..frames {
        battle.on_tick(|_, _| {});
    }
}

/// The states and cast ends of `id` after `from`, and every change of HP.
fn log(battle: &BattleController, id: InstanceId, from: u32) -> Vec<(u32, String)> {
    let unit = battle.instance_uid(id);
    let word = |event: &Event| {
        Some(match *event {
            Event::UnitState { uid, from, to } if uid == unit => format!("{from}>{to}"),
            Event::Cast { uid, .. } if uid == unit => "cast".into(),
            Event::Effect { uid, .. } if uid == unit => "effect".into(),
            Event::Modify { target_type: 0, .. } => "hp".into(),
            Event::CastEnd { uid, reason, .. } if uid == unit => format!("end {reason}"),
            _ => return None,
        })
    };
    let records = battle.trace().unwrap().iter().filter(|r| r.frame > from);
    let words = records.filter_map(|r| Some((r.frame - from, word(&r.event)?)));
    words.collect()
}

#[test]
fn heals_follow_the_captured_ones() {
    // 55-a battle 3, UID 123 on the same tile: the ten casts F914, 990, ..., 1598, with the attack
    // time, ATK and HP that its skill gives it there.
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let (atk, max) = (1_992_864_808_960, 7_872_675_053_568);
    let panel = &mut run.squad[0].panel;
    panel.set(Attribute::MaxHp, Fp::from_raw(max));
    panel.set(Attribute::Atk, Fp::from_raw(atk));
    panel.set(Attribute::BaseAttackTime, Fp::from_float(2.5));
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 1);
    let (id, _) = b.operators().next().unwrap();
    assert!(b.switch_mode(id, 1).unwrap());
    // At full HP it has no one to heal, itself included.
    run_for(&mut b, 60);
    assert_eq!(log(&b, id, 160), [(31, "7>1".into())]);

    // How much HP each heal gives: #699441, 705169, 711907, 719138, 726316, 733764, 740716, 750228,
    // 759695 and 768857.
    let heals = [
        55_834_575_680,
        55_834_575_680,
        83_751_863_520,
        55_834_575_680,
        55_834_575_680,
        83_751_863_520,
        111_669_151_360,
        27_917_287_840,
        111_669_151_360,
        111_669_151_360,
    ];
    let hurt = |b: &mut BattleController, by| b.unit_mut(id).hp = Fp::from_raw(max - by);
    let count = b.trace().unwrap().len();
    hurt(&mut b, heals[0]);
    advance_until(&mut b, |b| b.part(id, 1).cast.active);
    let first = b.fixed_frame_cnt();
    for next in &heals[1..] {
        run_for(&mut b, 75);
        hurt(&mut b, *next);
        run_for(&mut b, 1);
    }
    run_for(&mut b, 80);

    // The rows of each, at its frame: #697583, 699083, 699166-71, 699256, 699349, 699440-46, 700208.
    let uid = b.instance_uid(id);
    let mut expected = String::from("trace 4 test\nstage main_00-01\nrun seed=0\n");
    let mut ball = b.global_counter() - heals.len() as u32;
    let mut cast = first;
    for delta in heals {
        ball += 1;
        let before = max - delta;
        let mut row = |after, rows: String| {
            expected += &format!("F {}\n{rows}", cast + after);
        };
        let entered = if cast == first {
            format!("3 unit_state {uid} 1 2\n")
        } else {
            String::new()
        };
        row(
            0,
            format!("3 cast {uid} RangedHeal {uid} 10737418240\n{entered}"),
        );
        row(17, format!("9 anim_event {uid} RangedHeal\n"));
        row(
            18,
            format!(
                "7 effect {uid} RangedHeal {uid}\n7 allocate {ball} SimpleProjectile\n7 launch {ball} {uid} 0 projectile_spot\n"
            ),
        );
        let [x, y] = [1_074_992_146_u32, 1_075_289_942];
        row(19, format!("3 fly {ball} {x:08x} {y:08x} 0 143165440\n"));
        let [x, y] = [1_074_356_709_u32, 1_074_998_437];
        row(20, format!("3 fly {ball} {x:08x} {y:08x} 0 286330880\n"));
        row(
            21,
            format!(
                "3 proj_reached {ball}\n3 hp {uid} {before} {max}\n\
                 3 modify {uid} {uid} 0 4 {atk} {delta} 1 0\n3 node 0 0 4 ApplyHeal 1 -\n\
                 3 proj_stop {ball} 1 429496320\n3 proj_recycle {ball}\n3 impact {ball} {uid} 1 1\n"
            ),
        );
        row(
            30,
            format!("7 cast_end {uid} RangedHeal 0 6442455040 6442455040\n"),
        );
        cast += 76;
    }
    // Then no one is hurt, and the escape time ran out before the cooldown.
    expected += &format!("F {cast}\n3 unit_state {uid} 2 1\n");
    let rows = b.trace().unwrap()[count..].iter();
    let rows = rows.filter(|r| r.phase.is_some() && !matches!(r.event, Event::Search { .. }));
    let expected = Trace::parse(&expected).unwrap().records;
    assert_eq!(rows.cloned().collect::<Vec<_>>(), expected);
}

#[test]
fn the_lowest_share_of_hp_is_healed_first() {
    let (mut b, spot, bubble) = pair();
    let hp = Fp::from;
    // Bubble is still in BORN, which hides it from the other side only (2B25648-50).
    assert!(!b.unit(bubble).located);
    set_hp(&mut b, spot, hp(2000), 2000);
    set_hp(&mut b, bubble, hp(999), 1000);
    assert_eq!(heal(&b, spot), Some(bubble));
    run_for(&mut b, 40);

    let nearly = |residue| Fp::from(1) - Fp::from_raw(residue);
    for (own, own_max, other, other_max, expected) in [
        // Half of its HP, although the other one lacks more.
        (hp(1200), 2000, hp(500), 1000, Some(bubble)),
        (hp(500), 1000, hp(1200), 2000, Some(spot)),
        // The one at full HP is left out, and it needs no one else.
        (hp(1000), 1000, hp(1999), 2000, Some(bubble)),
        (hp(1999), 2000, hp(1000), 1000, Some(spot)),
        (hp(1000), 1000, hp(2000), 2000, None),
        // Shares in one step of a thousandth leave the lower UID; the next step counts.
        (hp(5009), 10000, hp(5001), 10000, Some(spot)),
        (hp(5011), 10000, hp(5009), 10000, Some(bubble)),
        // Full begins one tolerance below 1.
        (nearly(42_950), 1, hp(1), 1, None),
        (nearly(42_951), 1, hp(1), 1, Some(spot)),
        (hp(0), 1000, hp(999), 1000, Some(bubble)),
    ] {
        for taunt in [[0, 0], [1, 0], [0, 1]] {
            for (id, taunt) in [spot, bubble].into_iter().zip(taunt) {
                b.unit_mut(id)
                    .overwrite(Attribute::TauntLevel, Fp::from(taunt));
            }
            set_hp(&mut b, spot, own, own_max);
            set_hp(&mut b, bubble, other, other_max);
            assert_eq!(heal(&b, spot), expected, "{own:?} {other:?} {taunt:?}");
        }
    }
    // A stunned ally is healed like any other (67EC970, 2B03E78).
    set_hp(&mut b, bubble, hp(500), 1000);
    b.add_buff(bubble, None, stunning()).unwrap();
    assert_eq!(heal(&b, spot), Some(bubble));
}

/// The first cast of Spot, at an ally who lacks 13 HP, with its frame.
pub(super) fn cast_at_bubble() -> (BattleController, InstanceId, InstanceId, u32) {
    let (mut b, spot, bubble) = pair();
    run_for(&mut b, 40);
    let max = b.unit(bubble).max_hp();
    b.unit_mut(bubble).hp = max - Fp::from(13);
    advance_until(&mut b, |b| b.part(spot, 1).cast.active);
    let frame = b.fixed_frame_cnt();
    let uids = [spot, bubble].map(|id| b.instance_uid(id));
    assert_eq!(targets(&b, uids[0]), [uids[1]]);
    (b, spot, bubble, frame)
}

fn words(expected: &[(u32, &str)]) -> Vec<(u32, String)> {
    let words = expected.iter().map(|&(frame, word)| (frame, word.into()));
    words.collect()
}

#[test]
fn a_target_that_leaves_gets_nothing() {
    // Before the effect the cast ends with it, before the impact only the ball is lost. The state
    // stays for the 1.1 s of _escapeTime, which end between the 33rd and the 34th tick.
    for (after, reason, expected) in [
        (17, Reason::Withdraw, &[(18, "end 3"), (52, "2>1")][..]),
        (17, Reason::HpZero, &[(18, "end 3"), (52, "2>1")]),
        (
            18,
            Reason::Withdraw,
            &[(18, "effect"), (30, "end 0"), (64, "2>1")],
        ),
        (
            18,
            Reason::HpZero,
            &[(18, "effect"), (30, "end 0"), (64, "2>1")],
        ),
    ] {
        let (mut b, spot, bubble, frame) = cast_at_bubble();
        run_for(&mut b, after);
        b.unit_mut(bubble).hp = match reason {
            Reason::HpZero => Fp::from(0),
            _ => b.unit(bubble).hp,
        };
        b.finish_me(bubble, reason);
        run_for(&mut b, 100);
        assert_eq!(log(&b, spot, frame), words(expected), "{after}");
    }
    // One that stays gets what it lacks, and is then left alone.
    let (mut b, spot, bubble, frame) = cast_at_bubble();
    run_for(&mut b, 100);
    let expected = [(18, "effect"), (21, "hp"), (30, "end 0"), (64, "2>1")];
    assert_eq!(log(&b, spot, frame), words(&expected));
    assert_eq!(b.unit(bubble).hp, b.unit(bubble).max_hp());
}

#[test]
fn an_operator_waits_out_the_escape_time_of_its_last_cast() {
    let lost = || {
        let (mut b, spot, bubble, frame) = cast_at_bubble();
        b.finish_me(bubble, Reason::Withdraw);
        (b, spot, frame)
    };
    let hurt = |b: &mut BattleController, id| {
        let max = b.unit(id).max_hp();
        b.unit_mut(id).hp = max - Fp::from(13);
    };
    // Someone to heal: it casts without a change of state, at the next search.
    let (mut b, spot, frame) = lost();
    run_for(&mut b, 30);
    hurt(&mut b, spot);
    run_for(&mut b, 5);
    assert_eq!(log(&b, spot, frame), words(&[(18, "end 3"), (33, "cast")]));

    // A stun does not wait.
    let (mut b, spot, frame) = lost();
    run_for(&mut b, 30);
    b.add_buff(spot, None, stunning()).unwrap();
    run_for(&mut b, 1);
    assert!(b.remove_buff_by_key(spot, "stun"));
    run_for(&mut b, 60);
    let expected = [(18, "end 3"), (31, "2>5"), (32, "5>1")];
    assert_eq!(log(&b, spot, frame), words(&expected));

    // The time is that of the cast which ended last, whatever the mode is now: also when the switch
    // drops the next cast, which then never ends.
    for casts in [false, true] {
        let (mut b, spot, frame) = lost();
        if casts {
            hurt(&mut b, spot);
        }
        run_for(&mut b, 20);
        assert!(b.switch_mode(spot, 0).unwrap());
        run_for(&mut b, 60);
        let expected = [(18, "cast"), (18, "end 3"), (52, "2>1")];
        let skipped = usize::from(!casts);
        assert_eq!(log(&b, spot, frame), words(&expected[skipped..]));
    }
    // Before any cast has ended there is nothing to wait for. A switch that ends the cast, for
    // reason 1, starts the time as well.
    for (ends, expected) in [
        (false, &[(6, "2>1")][..]),
        (true, &[(5, "end 1"), (39, "2>1")]),
    ] {
        let (mut b, spot, _, frame) = cast_at_bubble();
        std::sync::Arc::make_mut(&mut b.part_mut(spot, 1).meta).interrupt_on_detach = ends;
        run_for(&mut b, 5);
        assert!(b.switch_mode(spot, 0).unwrap());
        run_for(&mut b, 60);
        assert_eq!(log(&b, spot, frame), words(expected));
    }
}

#[test]
fn an_operator_turns_from_attack_to_heal_and_back_and_blocks_all_along() {
    let mut battle = start(load("main_00-01", &[(SPOT, 160, (2, 2), 1)]));
    advance_until(&mut battle, |b| b.operators().count() == 1);
    let (spot, _) = battle.operators().next().unwrap();
    let uid = battle.instance_uid(spot);
    let mut healer = battle.clone();
    let held = |b: &BattleController| b.blocked_by(spot).first().copied();
    let next = |b: &mut BattleController, mode| {
        let count = targets(b, uid).len();
        assert!(b.switch_mode(spot, mode).unwrap());
        advance_until(b, |b| targets(b, uid).len() > count);
        targets(b, uid)[count]
    };
    advance_until(&mut battle, |b| {
        held(b).is_some() && b.unit(spot).hp < b.unit(spot).max_hp()
    });
    let enemy = held(&battle).unwrap();
    // It must outlive the strikes of this test.
    battle
        .unit_mut(enemy)
        .overwrite(Attribute::MaxHp, Fp::from(100_000));
    battle.unit_mut(enemy).hp = Fp::from(100_000);
    let enemy_uid = battle.instance_uid(enemy);
    assert_eq!(targets(&battle, uid)[0], enemy_uid);
    assert_eq!(next(&mut battle, 1), uid);
    assert_eq!(held(&battle), Some(enemy));
    assert_eq!(next(&mut battle, 0), enemy_uid);

    assert!(healer.switch_mode(spot, 1).unwrap());
    advance_until(&mut healer, |b| held(b).is_some());
    assert!(targets(&healer, uid).is_empty());
}

/// The writes and the modifiers of HP after `from`.
fn settled(b: &BattleController, from: u32) -> Vec<Event> {
    let records = b.trace().unwrap().iter().filter(|r| r.frame > from);
    let rows = records.map(|r| r.event.clone());
    rows.filter(|e| matches!(e, Event::Hp { .. } | Event::Modify { target_type: 0, .. }))
        .collect()
}

/// The first cast of Tuye, whose heals keep the attack of their launch, at an ally who lacks 13 HP.
fn tuye_casts() -> (BattleController, InstanceId, InstanceId, u32) {
    let input = input(&[(TUYE, 1, (1, 2), 1), (BUBBLE, 4, (2, 3), 1)]);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    run_for(&mut b, 40);
    b.unit_mut(ids[1]).hp = b.unit(ids[1]).max_hp() - Fp::from(13);
    let casts = |b: &BattleController| {
        b.unit(ids[0])
            .parts
            .iter()
            .map(|a| b.ability(a))
            .any(|a| a.cast.active)
    };
    advance_until(&mut b, casts);
    let frame = b.fixed_frame_cnt();
    (b, ids[0], ids[1], frame)
}

/// The shooter is older than its projectile, so its buffs count down first in the tick of the impact.
#[test]
fn a_projectile_counts_the_atk_of_its_shooter_at_the_impact_or_at_the_launch() {
    enum Then {
        Nothing,
        Add,
        AddAfter,
        Remove,
        Leave(Reason),
    }
    use Then::*;
    // A bonus of 5 that ends so many ticks after the impact, 0 being its own, or never.
    type Bonus = Option<Option<i64>>;
    let cases: [(Bonus, Then, i32, bool); 11] = [
        (None, Nothing, 0, true),
        (None, Add, 5, true),
        (None, AddAfter, 0, true),
        (Some(None), Nothing, 5, true),
        (Some(None), Remove, 0, true),
        (Some(Some(0)), Nothing, 0, true),
        (Some(Some(1)), Nothing, 5, true),
        // Dead, it lies there for a second more, without its buffs (27C03AC-C0). Withdrawn, it is
        // recycled at once (27BE5C0), and another unit in its slot is not the shooter.
        (Some(None), Leave(Reason::HpZero), 0, true),
        (None, Leave(Reason::HpZero), 0, true),
        (Some(None), Leave(Reason::Withdraw), 5, false),
        (None, Leave(Reason::Withdraw), 0, false),
    ];
    for (at_launch, then, current, known) in &cases {
        for cached in [false, true] {
            // Launched so many ticks after the cast, it arrives after so many.
            let ((mut b, healer, bubble, frame), launch, impact) = match cached {
                false => (cast_at_bubble(), 18, 21),
                true => (tuye_casts(), 14, 17),
            };
            let strong = |after: Option<i64>| Buff {
                lifetime: after
                    .map(|n| Fp::from_raw((impact + n) * FIXED_DELTA_TIME_FP.raw_value())),
                ..buff("atk", &[(Attribute::Atk, Operation::Addition, 5.)])
            };
            let atk = b.unit(healer).atk().raw_value();
            let [shooter, uid] = [healer, bubble].map(|id| b.instance_uid(id));
            if let Some(after) = at_launch {
                b.add_buff(healer, None, strong(*after)).unwrap();
            }
            run_for(&mut b, launch + 1);
            let left = |b: &BattleController| {
                let rows = b.trace().unwrap().iter();
                let mut rows = rows.filter(|r| matches!(r.event, Event::Launch { .. }));
                rows.next().map(|r| r.frame)
            };
            assert_eq!(left(&b), Some(frame + launch));
            match then {
                Nothing => {}
                Add => drop(b.add_buff(healer, None, strong(None)).unwrap()),
                AddAfter => {
                    run_for(&mut b, impact as u32 - launch - 1);
                    b.add_buff(healer, None, strong(None)).unwrap();
                }
                Remove => assert!(b.remove_buff_by_key(healer, "atk")),
                Leave(reason) => {
                    let other = b.character(bubble).clone();
                    if let Reason::HpZero = reason {
                        b.unit_mut(healer).hp = Fp::from(0);
                    }
                    b.finish_me(healer, *reason);
                    if !known {
                        assert_eq!(
                            b.allocate(PlayerSide::Default, Some(healer), "Character"),
                            healer
                        );
                        b.born(healer, |b, id| b.place_character(id, other));
                    }
                }
            }
            run_for(&mut b, 10);
            let more = match cached {
                false => *current,
                true => 5 * i32::from(at_launch.is_some()),
            };
            let max = b.unit(bubble).max_hp().raw_value();
            let missing = Fp::from(13).raw_value();
            let write = Event::Hp {
                uid,
                before: max - missing,
                after: max,
            };
            let end = Event::Modify {
                uid,
                source: if *known { shooter } else { 0 },
                target_type: 0,
                damage_type: DamageType::Heal as i32,
                amount: atk + Fp::from(more).raw_value(),
                real: missing,
                applied: 1,
                reason: 0,
            };
            assert_eq!(settled(&b, frame), [write, end]);
            let mut rows = b.trace().unwrap().iter();
            let hit = rows.find(|r| matches!(r.event, Event::Modify { target_type: 0, .. }));
            assert_eq!(hit.unwrap().frame, frame + impact as u32);
        }
    }
}

#[test]
fn a_heal_that_reaches_a_heal_free_unit_is_cancelled() {
    // Before the effect at +18 and in the flight up to +21: nothing asks for the flag before the
    // settlement (26946F8, 27C1910), and the cast goes on as ever.
    for after in [5, 17, 20] {
        for (flag, cancelled) in [(Flag::HealFree, true), (Flag::Invincible, false)] {
            let (mut b, spot, bubble, frame) = cast_at_bubble();
            run_for(&mut b, after);
            b.add_buff(bubble, None, flagged("flag", flag)).unwrap();
            let [atk, max] = [b.unit(spot).atk(), b.unit(bubble).max_hp()].map(Fp::raw_value);
            run_for(&mut b, 100 - after);
            let [uid, source] = [bubble, spot].map(|id| b.instance_uid(id));
            let missing = Fp::from(13).raw_value();
            let write = Event::Hp {
                uid,
                before: max - missing,
                after: max,
            };
            let mut expected = Vec::from_iter((!cancelled).then_some(write));
            expected.push(Event::Modify {
                uid,
                source,
                target_type: 0,
                damage_type: DamageType::Heal as i32,
                amount: atk,
                real: if cancelled { 0 } else { missing },
                applied: (!cancelled).into(),
                reason: 0,
            });
            assert_eq!(settled(&b, frame), expected);
            // Still hurt, it is not healed again.
            let expected = [(18, "effect"), (21, "hp"), (30, "end 0"), (64, "2>1")];
            assert_eq!(log(&b, spot, frame), words(&expected));
        }
    }
    // Its own recovery is no heal (27BF4D8).
    let (mut b, _, bubble, _) = cast_at_bubble();
    let recovery = buff(
        "rate",
        &[(Attribute::HpRecovery, Operation::Addition, 150.)],
    );
    b.add_buff(bubble, None, recovery).unwrap();
    let free = flagged("free", Flag::HealFree);
    b.add_buff(bubble, None, free).unwrap();
    let hp = b.unit(bubble).hp;
    run_for(&mut b, 1);
    assert_eq!(b.unit(bubble).hp, hp + Fp::from(5));
}
