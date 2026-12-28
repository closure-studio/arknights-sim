//! Whom one cast reaches, and what its hits put on them. In 94-p56c battle 4 Popukar (UID 606) blocks
//! 596 and 608, and Meteor (580) casts S2 in F1440 on five of the six enemies in her range.
use super::ability_tests::captured_battle;
use super::buff_tests::{flagged, stunning};
use super::search_tests::{Finder, selector};
use super::side_tests::{DATA, start};
use super::*;
use crate::engine::{Attribute, Flag, InstanceId};
use crate::parts::sorts;
use crate::stage::SpSource;
use crate::trace::Trace;
use serde_json::json;

pub(super) const C4: &str = "stage wk_armor_2
run seed=78182649
member 2147483651 char_500_noirc 0 30 0 0 -1 0
member 2147483654 char_126_shotst 1 1 0 0 1 7
member 2147483700 char_281_popka 1 1 0 0 0 7
op 40fffff0 0 2147483651 5 3 3
op 418bfff7 0 2147483654 4 3 0
op 4216aaa1 0 2147483700 6 4 3
op 423ffff4 2 2147483654 4 3 0
op 429d554c 2 2147483700 6 4 0
op 42a2aaa0 2 2147483654 4 3 0
";
const METEOR: u32 = 580;
const POPUKAR: u32 = 606;
/// The enemies in Meteor's range, the oldest first.
const SIX: [u32; 6] = [576, 578, 582, 596, 608, 613];

fn unit(b: &BattleController, uid: u32) -> InstanceId {
    let units = b.units().map(|(id, _)| id);
    units
        .into_iter()
        .find(|&id| b.instance_uid(id) == uid)
        .unwrap()
}

fn run_to(b: &mut BattleController, frame: u32) {
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
}

/// The captured battle after the update of `frame`.
fn at(frame: u32) -> BattleController {
    let mut b = captured_battle(573, C4);
    run_to(&mut b, frame);
    b
}

/// What `source` does and what its hits do from `frame` on, each behind its frame.
fn story(b: &BattleController, source: u32, frame: u32) -> Vec<(u32, String)> {
    let buffs = side_tests::buffs(b);
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let word = |r: &Record| {
        Some(match &r.event {
            Event::Effect { uid, target, .. } if *uid == source => format!("effect {target}"),
            Event::Launch {
                source: of, key, ..
            } if *of == source => format!("launch {key}"),
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if buffs[buff].0 == source => format!("{} on {uid}", buffs[buff].1),
            Event::Modify {
                uid,
                source: of,
                target_type: 0,
                ..
            } if *of == source => format!("hit {uid}"),
            Event::Sp { uid, before, after } if *uid == source && after < before => {
                format!("pay {}", before >> 32)
            }
            Event::CastEnd { uid, reason, .. } if *uid == source => format!("end {reason}"),
            Event::Log {
                log_type: 3,
                source: of,
                extra,
                ..
            } if extra == "2" => format!("die {}", of.uid),
            _ => return None,
        })
    };
    records.filter_map(|r| Some((r.frame, word(r)?))).collect()
}

fn words<'a>(story: &'a [(u32, String)], start: &str) -> Vec<&'a str> {
    let words = story.iter().map(|(_, word)| &**word);
    words.filter(|word| word.starts_with(start)).collect()
}

fn sp(b: &BattleController, uid: u32) -> i64 {
    b.unit(unit(b, uid)).sp.value().raw_value()
}

fn hide(b: &mut BattleController, uids: &[u32]) {
    for &uid in uids {
        let id = unit(b, uid);
        b.add_buff(id, None, flagged("hidden", Flag::Invincible))
            .unwrap();
    }
}

/// BlockedOrAdvancedSelector 2AC5EC0: up to `max(1, block capacity)` targets, first the held ones in
/// the order of the list, then the oldest in the range (2B03E4C).
#[test]
fn a_blocker_takes_those_it_holds_and_then_the_oldest_in_its_range() {
    let base = at(1445);
    let id = unit(&base, POPUKAR);
    let own = Finder {
        class: base.unit(id).searches.selectors[0].class.clone(),
        ..Finder::circle(100., json!({}))
    };
    let everyone: Vec<_> = base
        .enemies()
        .map(|(id, _)| base.instance_uid(id))
        .collect();
    assert_eq!(everyone[..4], [576, 578, 582, 585]);
    let cases: [(i32, [&[u32]; 3]); 8] = [
        (3, [&[608, 596], &[], &[608, 596, 576]]),
        (3, [&[608, 596, 582], &[], &[608, 596, 582]]),
        // The capacity counts, not the number held: three without anyone held, four with one more.
        (3, [&[], &[], &[576, 578, 582]]),
        (4, [&[582], &[], &[582, 576, 578, 585]]),
        (2, [&[608, 596, 582], &[], &[608, 596]]),
        (0, [&[], &[], &[576]]),
        // 2ABDF1C passes over an invincible one, which leaves its place to the next.
        (2, [&[608, 596, 582], &[608], &[596, 582]]),
        (2, [&[608], &[608, 576], &[578, 582]]),
    ];
    for (blocks, [held, hidden, expected]) in cases {
        let mut b = base.clone();
        b.unit_mut(id)
            .overwrite(Attribute::BlockCnt, Fp::from(blocks));
        let held: Vec<_> = held.iter().map(|&uid| unit(&b, uid)).collect();
        b.hold(id, &held);
        hide(&mut b, hidden);
        let found = own.found(&b, id).into_iter();
        let found: Vec<_> = found.map(|id| b.instance_uid(id)).collect();
        assert_eq!(found, expected, "{blocks} {held:?} {hidden:?}");
    }
    // One that finds a single target takes the first of the same list.
    let mut b = base.clone();
    let held = unit(&b, 608);
    b.hold(id, &[held]);
    let own = Finder {
        class: selector("BlockedOrAdvancedSelector", json!({ "_postFilter": 0 })),
        ..own
    };
    assert_eq!(own.found(&b, id), [unit(&b, 608)]);
}

/// 30A979C / 30A8D6C: the talent settles the selected ally, then itself, inside the hit.
#[test]
fn a_ranged_hit_and_its_taken_damage_passive_record_each_target_once() {
    use super::modifier_tests::does;
    use super::side_tests::{advance_until, events, find, targets};

    let mut input = super::ability_tests::input(&[
        ("char_123_fang", 1, (2, 3), 0),
        ("char_107_liskam", 4, (2, 2), 0),
    ]);
    input.squad[1].phase = 1;
    for member in &mut input.squad {
        (member.skill, member.skill_level) = (0, 1);
    }
    let mut run = Run::load(&DATA.0, "act21side_05", &DATA.1, &input).unwrap();
    run.initial = run.cap;
    let mut fragment = run.stage.waves[0].fragments.remove(3);
    fragment.actions.truncate(1);
    fragment.pre_delay = 0.;
    run.stage.waves[0].fragments = vec![fragment];
    let mut base = start(run);
    let mage = |b: &BattleController| find(b, "enemy_1280_sgmag");
    advance_until(&mut base, |b| mage(b).is_some());
    let source = base.instance_uid(mage(&base).unwrap());
    let mut operators = base.operators().map(|(id, _)| id);
    let ally = base.instance_uid(operators.next().unwrap());
    let id = operators.next().unwrap();
    let owner = base.instance_uid(id);
    let hit = |ignore| {
        let mut b = base.clone();
        if ignore {
            does(&mut b, id, BuffEvent::BeforeApplyingModifier, |_, s| {
                if s.modifier.is_damage() {
                    s.modifier.ignore_for_sp = true;
                }
            });
        }
        advance_until(&mut b, |b| b.unit(id).hp < base.unit(id).hp);
        assert_eq!(targets(&b, source), [owner]);
        assert!(targets(&b, owner).is_empty());
        let rows = events(&b).filter_map(|e| match *e {
            Event::Effect { uid, target, .. } => Some(("effect", uid, target)),
            Event::Launch { source, .. } => Some(("launch", source, 0)),
            Event::Modify {
                uid,
                source,
                target_type: 0,
                ..
            } => Some(("damage", source, uid)),
            Event::CastEnd { uid, .. } if uid == owner => Some(("end", uid, 0)),
            _ => None,
        });
        let mut expected = vec![("effect", source, owner), ("launch", source, 0)];
        if !ignore {
            expected.extend([("effect", owner, ally), ("effect", owner, owner)]);
        }
        expected.push(("damage", source, owner));
        assert_eq!(rows.collect::<Vec<_>>(), expected);
        (b.unit(id).hp, sp(&b, ally), sp(&b, owner))
    };
    let (hp, fang, liskam) = hit(true);
    assert_eq!(hit(false), (hp, fang + (1 << 32), liskam + (2 << 32)));
}

/// The attack SP come once per cast (2692534-90), however many targets it reaches.
#[test]
fn a_cast_on_two_targets_gives_one_attack_sp() {
    let mut b = at(1445);
    let id = unit(&b, POPUKAR);
    let own = &mut b.unit_mut(id).sp;
    own.kinds = SpSource::Attack as i32;
    own.set(Fp::from(0));
    let mut alone = b.clone();
    run_to(&mut b, 1474);
    let hits = |b: &BattleController| story(b, POPUKAR, 1474);
    assert_eq!(words(&hits(&b), "effect"), ["effect 596", "effect 608"]);
    assert_eq!(sp(&b, POPUKAR), 1 << 32);
    alone
        .unit_mut(id)
        .overwrite(Attribute::BlockCnt, Fp::from(1));
    run_to(&mut alone, 1474);
    assert_eq!(words(&hits(&alone), "effect"), ["effect 596"]);
    assert_eq!(sp(&alone, POPUKAR), 1 << 32);
}

/// The block capacity cuts the list of one cast, which gives one attack SP all the same.
#[test]
fn a_cast_on_as_many_as_it_can_block_gives_one_attack_sp() {
    let mut b = at(1445);
    let id = unit(&b, POPUKAR);
    let c = b.character_mut(id);
    c.unit.sp.kinds = SpSource::Attack as i32;
    c.unit.sp.set(Fp::from(0));
    c.unit.overwrite(Attribute::BlockCnt, Fp::from(3));
    let ranges = c.unit.ranges.clone();
    for range in ranges {
        b.ranges.get_mut(&range).shapes = vec![Shape::Circle {
            center: (0., 0.),
            radius: 100.,
        }];
    }
    assert!(b.enemies().count() > 3);
    run_to(&mut b, 1474);
    let story = story(&b, POPUKAR, 1474);
    let expected = ["effect 596", "effect 608", "effect 576"];
    assert_eq!(words(&story, "effect"), expected);
    assert_eq!(sp(&b, POPUKAR), 1 << 32);
}

/// DoCastOnTargets 2693824 judges each target when its turn comes: alive, and nothing else.
#[test]
fn a_dead_target_is_passed_over_and_the_next_is_still_hit() {
    let base = at(1473);
    let first = unit(&base, 596);
    let walk = |mut b: BattleController| {
        run_to(&mut b, 1474);
        let story = story(&b, POPUKAR, 1474);
        story.into_iter().map(|(_, word)| word).collect::<Vec<_>>()
    };
    // The first hit kills the first target.
    let mut b = base.clone();
    b.unit_mut(first).hp = Fp::from(1);
    let expected = ["effect 596", "die 596", "hit 596", "effect 608", "hit 608"];
    assert_eq!(walk(b), expected);
    // It died between the start of the cast and its event.
    let mut b = base.clone();
    b.finish_me(first, Reason::HpZero);
    assert_eq!(walk(b), ["effect 608", "hit 608"]);
    // Both are out of the range by then.
    let mut b = base.clone();
    let c = b.character_mut(unit(&base, POPUKAR));
    c.unit.direction = (c.unit.direction + 2) % 4;
    let expected = ["effect 596", "hit 596", "effect 608", "hit 608"];
    assert_eq!(walk(b), expected);
}

/// BEFORE_SPELL_START 2696368-9C: the list is made when the event comes, in F1457.
#[test]
fn a_strike_chooses_its_targets_at_its_event() {
    let base = at(1445);
    assert_eq!(sp(&base, METEOR), 0);
    let shots = |mut b: BattleController| {
        run_to(&mut b, 1472);
        story(&b, METEOR, 1445)
    };
    // Captured: the sixth one stays out.
    let captured = shots(base.clone());
    let expected = [613, 576, 578, 582, 596].map(|uid| format!("effect {uid}"));
    assert_eq!(words(&captured, "effect"), expected);
    // One leaves after the start of the cast and another is there instead.
    let mut b = base.clone();
    hide(&mut b, &[613]);
    let expected = SIX[..5].iter().map(|uid| format!("effect {uid}"));
    assert_eq!(words(&shots(b), "effect"), expected.collect::<Vec<_>>());
    // Without anyone it goes on to its normal end, and the SP are gone.
    let mut b = base.clone();
    let everyone: Vec<_> = b.enemies().map(|(id, _)| b.instance_uid(id)).collect();
    hide(&mut b, &everyone);
    let end = captured.iter().find(|(_, word)| word == "end 0").unwrap();
    assert_eq!(shots(b.clone()), std::slice::from_ref(end));
    run_to(&mut b, end.0);
    assert_eq!(sp(&b, METEOR), 0);
}

/// Whatever ends it before the event: no shot, no buff, and no SP back (2A6105C).
#[test]
fn a_strike_that_is_interrupted_does_nothing_and_stays_paid() {
    for withdrawn in [false, true] {
        let mut b = at(1450);
        let id = unit(&b, METEOR);
        assert!(b.unit(id).back);
        if withdrawn {
            b.finish_me(id, Reason::Withdraw);
        } else {
            b.add_buff(id, None, stunning()).unwrap();
            // SKILL goes to IDLE first (2B74538), then to STUN, which only her front has
            // (26A62DC-63F4).
            for back in [true, false] {
                b.on_tick(|_, _| {});
                assert_eq!((sp(&b, METEOR), b.unit(id).back), (0, back));
            }
        }
        run_to(&mut b, 1480);
        let story = story(&b, METEOR, 1450);
        let words: Vec<_> = story.iter().map(|(_, word)| &**word).collect();
        assert_eq!(words, ["end 1"], "{withdrawn}");
    }
}

/// _AttachBuffs 29EEDE8 needs no source: the shots of one that has left still weaken.
#[test]
fn the_buff_of_a_shot_outlives_the_shooter() {
    let mut b = at(1458);
    b.finish_me(unit(&b, METEOR), Reason::Withdraw);
    run_to(&mut b, 1470);
    let mut hits = story(&b, 0, 1458);
    hits.retain(|(_, word)| word.starts_with("hit") || word.starts_with("shotst"));
    let expected =
        [582, 613, 576, 578, 596].map(|uid| [format!("shotst_s_2 on {uid}"), format!("hit {uid}")]);
    let words: Vec<_> = hits.into_iter().map(|(_, word)| word).collect();
    assert_eq!(words, expected.concat());
}

/// 94-p56c battle 3, an enemy with DEF 50: an ordinary hit loses 927712935936 (seq 1599526), and
/// that of S1 1563368098304 (seq 1601986-2001), since its own debuff comes first.
#[test]
fn the_debuff_of_a_shot_weakens_its_own_target_before_the_damage() {
    let mut head = Trace::parse(&format!("trace 3 test\n{C4}")).unwrap().header;
    let meteor = &mut head.input.squad[1];
    assert_eq!((&*meteor.character, meteor.skill), ("char_126_shotst", 1));
    let card = meteor.card;
    meteor.skill = 0;
    // S1 casts by itself.
    head.input
        .operations
        .retain(|op| (op.card, op.op) != (card, 2));
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, &head.stage_id, prefabs, &head.input).unwrap();
    for spec in &mut run.enemies {
        spec.panel.set(Attribute::Def, Fp::from(50));
        spec.panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    let mut b = start(run);
    let paid = |b: &BattleController| {
        let mut records = b.trace().unwrap().iter();
        records.find_map(|r| match r.event {
            Event::Sp { uid, before, after } if after < before => Some((r.frame, uid, before)),
            _ => None,
        })
    };
    while paid(&b).is_none() {
        b.on_tick(|_, _| {});
    }
    let (frame, meteor, before) = paid(&b).unwrap();
    // An ability without a selector takes the first target of the attack that it replaces (2694688).
    let mut other = b.clone();
    let id = unit(&b, meteor);
    let found: Vec<_> = b.enemies().map(|(id, _)| id).take(2).collect();
    other.refund_skill(id);
    assert_eq!(found.len(), 2);
    let (ability, target) = other.hook_attack(id, found[0]);
    assert_ne!(ability, other.unit(id).parts[0]);
    assert_eq!(target, found[0]);
    // 1599960-83: the first attack with 4 SP pays all of them, and launches 17 frames later.
    assert_eq!(before, 4 << 32);
    run_to(&mut b, frame + 60);
    let shots = story(&b, meteor, 0);
    let shots = shots.iter().filter(|(_, word)| word.starts_with("launch"));
    let shots: Vec<_> = shots
        .map(|(frame, word)| (*frame, &word["launch ".len()..]))
        .collect();
    assert!(shots[..4].iter().all(|&(_, key)| key == "projectile_arrow"));
    assert_eq!(shots[4], (frame + 17, "projectile_shotst_s1"));
    let buffs = side_tests::buffs(&b);
    let hits: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match &r.event {
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if buffs[buff].0 == meteor && *uid != meteor => Some(buffs[buff].1.to_owned()),
            Event::Modify {
                source,
                target_type: 0,
                real,
                ..
            } if *source == meteor => Some(real.to_string()),
            _ => None,
        })
        .collect();
    let ordinary = "-927712935936";
    let expected = [
        ordinary,
        ordinary,
        ordinary,
        ordinary,
        "shotst_s_1",
        "-1563368098304",
    ];
    assert_eq!(hits[..6], expected);
}

/// 2AFCC58: each candidate that is alive is asked once, in the order in which they come, and goes before the
/// first that does not precede it. So RANDOM draws for one candidate alone and for those that the limit drops,
/// and ALL has no limit.
#[test]
fn a_sort_asks_each_living_candidate_once() {
    let mut b = at(1400);
    let six = SIX.map(|uid| unit(&b, uid));
    let rank = |b: &mut BattleController, kind, most, from: &[InstanceId]| {
        let mut found = from.to_vec();
        let before = b.random_imp().clone();
        let owner = b.reference(six[0]);
        b.rank(&mut found, sorts(kind).unwrap(), &owner, most);
        let draws = (0..).find(|&draws| {
            let mut random = before.clone();
            (0..draws).for_each(|_| _ = random.value());
            random.value() == b.random_imp().clone().value()
        });
        let uids = found.iter().map(|&id| b.instance_uid(id));
        (uids.collect::<Vec<_>>(), draws.unwrap())
    };
    let mut reversed = six;
    reversed.reverse();
    assert_eq!(rank(&mut b, 0, 1, &reversed), (SIX.to_vec(), 0));
    let (all, draws) = rank(&mut b.clone(), 14, 128, &six);
    assert_eq!((all.len(), draws), (6, 6));
    let (first, draws) = rank(&mut b.clone(), 14, 2, &six);
    assert_eq!((&*first, draws), (&all[..2], 6));
    assert_eq!(rank(&mut b.clone(), 14, 1, &six[..1]).1, 1);
    // One that is dead is not asked, and the first before itself.
    b.unit_mut(six[1]).hp = Fp::from(0);
    assert_eq!(rank(&mut b.clone(), 14, 128, &six).1, 5);
    assert_eq!(rank(&mut b, 11, 1, &six).0, [SIX[0]]);
}

/// 2B02084: hatred alone compares in steps of 0.1, but behind the defence in steps of 0.001.
#[test]
fn equal_steps_leave_the_order_to_the_uid() {
    let mut b = at(1400);
    let pair = [576, 578].map(|uid| unit(&b, uid));
    fn weigh(b: &mut BattleController, id: InstanceId, _: &Reference) -> Option<Weights> {
        let near = b.instance_uid(id) == 578;
        let weight = Fp::from_float(if near { 3.13 } else { 3.17 });
        let prior = Fp::from(0);
        Some(Weights { prior, weight })
    }
    for (number, first) in [(4, 576), (75, 576), (8, 578), (22, 578)] {
        let mut found = pair.to_vec();
        let owner = b.reference(pair[0]);
        b.rank(&mut found, &Sort { number, weigh }, &owner, 1);
        assert_eq!(found, [unit(&b, first)], "{number}");
    }
}
