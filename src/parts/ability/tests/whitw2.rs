//! The funnels that others add for char_1038_whitw2, and the wolves of its third skill.
use super::funnels::{dummy, posted};
use super::*;
use crate::engine::Buff;
use crate::parts::ability::funnel::{extra, whitw2};

const KEY: &str = "char_1038_whitw2";
const WOLVES: (AssetKind, &str, &str) = (Character, KEY, "Whitw2Skill3FunnelRangedAttack");

fn funnels(b: &BattleController, id: InstanceId, name: &str) -> usize {
    let a = b.named_ability(id, name).unwrap();
    let children = &b.ability(&a).children;
    children
        .iter()
        .filter(|(c, _)| b.ability(c).attached)
        .count()
}
fn arrived(skill: i32) -> (BattleController, InstanceId) {
    let mut b = posted(KEY, 2, skill, ((4, 5), 3));
    while b.operators().next().is_none() {
        frames(&mut b, 1);
    }
    frames(&mut b, 60);
    let id = b.operators().next().unwrap().0;
    (b, id)
}

fn up() -> Buff {
    Buff {
        key: "up".into(),
        flags: vec![crate::entity::Flag::Levitate],
        modifiers: vec![],
        lifetime: None,
    }
}
/// The first enemy, once it walks.
fn arrival(b: &mut BattleController) -> InstanceId {
    loop {
        frames(b, 1);
        assert!(b.fixed_frame_cnt() < 3000);
        if let Some((id, _)) = b.enemies().find(|(id, _)| b.moves_by_itself(*id)) {
            return id;
        }
    }
}

/// 32FC82C by the passive buff of the first skill, 302F928, 302F484 and 30F5B40: one funnel more takes part, also after
/// the attack has gone and come again. The other skills do not add it.
#[test]
fn an_added_funnel_takes_part_and_is_not_forgotten() {
    let name = "M0FunnelsNormalAttack";
    let (mut b, id) = arrived(0);
    let (other, by) = arrived(1);
    let (more, plain) = (funnels(&b, id, name), funnels(&other, by, name));
    assert_eq!(more, plain + 1);
    let a = b.named_ability(id, name).unwrap();
    b.detach_ability(&a);
    b.attach_ability(&a, id, false);
    assert_eq!(funnels(&b, id, name), more);
    // There are three, however many are added.
    assert!(extra::add(&mut b, id, &[name.into()], 9));
    assert_eq!(funnels(&b, id, name), 3);
    // Without a name, or on somebody without the talent, nothing is added.
    assert!(!extra::add(&mut b, id, &[], 1));
    let enemy = arrival(&mut b);
    assert!(!extra::add(&mut b, enemy, &[name.into()], 1));
}

/// 302DDEC and 302ED78: with `_alwaysUseFunnelSelector` the funnels choose by themselves, though nothing has been cast
/// and their owner can attack.
#[test]
fn remote_funnels_can_leave_without_a_cast() {
    let class = "MultiFunnelRemoteAttack";
    for (alone, keyless, sent) in [(1, false, true), (0, false, false), (1, true, true)] {
        let mut own = Shipped::open();
        let field = (class, "_alwaysUseFunnelSelector");
        own.set(Character, KEY, field, json!(alone));
        if keyless {
            own.set(Character, KEY, (class, "_projectileKey"), json!(""));
        }
        let (mut b, id, target) = super::funnels::with_trait(&own, KEY);
        b.unit_mut(id).clips = Shipped::clips(KEY);
        let at = b.root_position(id);
        b.enemy_mut(target).place((at[0] + 1., at[1]));
        // The search of the first skill leaves out who walks (2B0A2F4).
        b.add_buff(target, None, up()).unwrap();
        frames(&mut b, 1);
        let a = attach_of(&own, &mut b, id, (Character, KEY, class), &[("cnt", 1.)]);
        assert!(b.unit(id).can_attack());
        b.tick_ability(&a, crate::engine::FIXED_DELTA_TIME_FP);
        let children = b.ability(&a).children.clone();
        let casts = children.iter().filter(|(c, _)| b.ability(c).cast.active);
        assert_eq!(casts.count() > 0, sent, "{alone}");
    }
}

/// 3038FEC, 3038C2C: `cnt` + 1 wolves leave from a ring round the tile of the target, the first one before its face.
/// Those that join later (3039A64) only leave while the others are out, and all of them go with the ability.
#[test]
fn the_wolves_leave_in_a_ring() {
    let own = Shipped::open();
    let (mut b, id, _) = two();
    let board = [("cnt", 1.), ("range_radius", 0.25)];
    let a = attach_of(&own, &mut b, id, WOLVES, &board);
    whitw2::attach(&mut b, &a, id, 9);
    assert_eq!(b.shots().len(), 0);
    cast(&mut b, &a, id);
    b.emit(UnitEvent::Attack, id, Arg::Nothing);
    frames(&mut b, 1);
    let keys = |b: &BattleController| -> Vec<String> {
        let shots = b.shots();
        let shots = shots.iter().filter_map(|shot| shot.lock(b));
        shots.map(|id| b.shot(id).data.key.to_string()).collect()
    };
    let one = |i, end| format!("projectile_chr_whitw2_funnel_s3_{i}{end}");
    assert_eq!(keys(&b), [one(1, ""), one(2, "")]);
    let enemy = b.enemies().next().unwrap().0;
    dummy(&mut b, enemy);
    // 3039CE4: no fifth wolf.
    assert!(whitw2::attach(&mut b, &a, enemy, 4));
    assert_eq!(b.shots().len(), 2);
    assert!(whitw2::attach(&mut b, &a, enemy, 3));
    assert_eq!(keys(&b)[2], one(4, "_attach"));
    // It takes along the hits of its funnel, which has no projectile of its own.
    let child = b.ability(&a).children[3].0.clone();
    let class = b.ability(&child).class.clone();
    let hits = class.shot_actions(&mut b, &child, 0).unwrap();
    assert!(!hits.is_empty());
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    assert!(!whitw2::attach(&mut b, &attack, enemy, 0));
    b.detach_ability(&a);
    frames(&mut b, 1);
    assert_eq!(keys(&b).len(), 0);
}

const WOLF: &str = "projectile_chr_whitw2_funnel_s3_1_logic";
const MARK: &str = "whitw2_s3_a[trace_target_mark]";
const START: [f32; 3] = [4., 3., 0.];

/// A wolf that flies straight for `times`, launched by the first funnel of the third skill.
fn wolf(b: &mut BattleController, id: InstanceId, radius: f32) -> InstanceId {
    let named = |a: &&AbilityRef| &*b.ability(a).meta.name == "WolvesDispersed";
    let pack = b.unit(id).parts.iter().find(named).unwrap().clone();
    let from = b.ability(&pack).children[0].0.clone();
    let board = b.ability(&from).board.clone();
    b.write(Some(&board), "times", BlackboardValue::Number(0.2));
    b.write(
        Some(&board),
        "range_radius",
        BlackboardValue::Number(radius),
    );
    let data = Shipped::open().projectile(WOLF).unwrap();
    b.launch(crate::engine::projectile::Launch {
        data: &data,
        from: crate::engine::projectile::Origin::Ability(from),
        start: crate::entity::Aim::Fixed(START),
        target: crate::entity::Aim::Fixed(START),
    })
    .unwrap()
}
fn step(b: &mut BattleController, shot: InstanceId, count: usize) -> [f32; 3] {
    for _ in 0..count {
        b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
    }
    b.shot(shot).position
}
fn apart([x, y, _]: [f32; 3], [u, v, _]: [f32; 3]) -> f32 {
    (x - u).hypot(y - v)
}

/// 2EE30EC: half a circle of half the radius, at 1 a second, and then the circle about the place where it began.
/// After n steps on the half circle it is r * sin(n / 30 / r) away from there.
#[test]
fn a_wolf_without_prey_goes_round_in_place() {
    let (mut b, id) = arrived(2);
    let near = |found: f32, wanted: f32| assert!((found - wanted).abs() < 2e-3, "{found} {wanted}");
    for (radius, still_half) in [(1.25_f32, false), (2., true)] {
        let mut b = b.clone();
        let enemies: Vec<_> = b.enemies().map(|(id, _)| id).collect();
        enemies.iter().for_each(|&e| b.unit_mut(e).hp = Fp::from(0));
        let shot = wolf(&mut b, id, radius);
        // The sixth step ends the 0.2 seconds, and it circles in it already.
        let from = step(&mut b, shot, 5);
        let at = step(&mut b, shot, 30);
        near(apart(at, from), radius * (1. / radius).sin());
        // pi * r / 2 seconds later it is on the circle, for r = 2 only after 95 steps.
        let at = step(&mut b, shot, 40);
        let half = radius * (70. / 30. / radius).sin();
        near(apart(at, from), if still_half { half } else { radius });
        let at = step(&mut b, shot, 60);
        near(apart(at, from), radius);
        assert_eq!(b.shot_target(shot), None);
    }
    b.finish_me(id, Reason::Withdraw);
}

/// 2EE7A8C, 2EE82D4: after its straight flight it marks an enemy and flies to it, and stays with it. An enemy that is
/// lost on the way loses the mark, and one that is lost later keeps it (2EE7E6C is only of the way).
#[test]
fn a_wolf_marks_its_prey_and_stays_with_it() {
    let (mut b, id) = arrived(2);
    let enemy = arrival(&mut b);
    dummy(&mut b, enemy);
    b.release_from_blocker(enemy);
    b.enemy_mut(enemy).place((START[0] + 1., START[1]));
    frames(&mut b, 1);
    let shot = wolf(&mut b, id, 1.25);
    step(&mut b, shot, 5);
    assert_eq!((b.shot_target(shot), buffs(&b, enemy, MARK)), (None, 0));
    step(&mut b, shot, 1);
    assert_eq!(
        (b.shot_target(shot), buffs(&b, enemy, MARK)),
        (Some(enemy), 1)
    );
    // Lost on the way.
    let mut lost = b.clone();
    lost.set_disappeared(enemy, true);
    step(&mut lost, shot, 1);
    lost.set_disappeared(enemy, false);
    assert_eq!(buffs(&lost, enemy, MARK), 0);
    // It arrives, and one step later it goes with its prey.
    while !b.shot(shot).reached {
        step(&mut b, shot, 1);
        assert!(b.shot(shot).time < Fp::from(9));
    }
    step(&mut b, shot, 1);
    b.set_position(enemy, (START[0] + 3., START[1] - 1.));
    let at = step(&mut b, shot, 1);
    assert_eq!(at, [START[0] + 3., START[1] - 1., 0.]);
    // What it did as it arrived has taken the mark, so there has to be another.
    b.add_buff(
        enemy,
        None,
        Buff {
            key: MARK.into(),
            flags: vec![],
            ..up()
        },
    )
    .unwrap();
    // Lost there: two draws for its new place, and it looks for another.
    let drawn = b.random_imp().drawn;
    b.set_disappeared(enemy, true);
    step(&mut b, shot, 1);
    assert_eq!(b.random_imp().drawn, drawn + 2);
    b.set_disappeared(enemy, false);
    assert_eq!(buffs(&b, enemy, MARK), 1);
}

/// 2ECE5F4: the funnel of the first skill leaves an enemy that walks. Those of the others stay with it.
#[test]
fn the_first_funnel_stays_only_on_who_stands() {
    let (mut b, id) = arrived(2);
    let enemy = arrival(&mut b);
    for (key, stands, stays) in [
        ("projectile_chr_whitw2_funnel_s1_1", false, false),
        ("projectile_chr_whitw2_funnel_s1_1", true, true),
        ("projectile_chr_whitw2_funnel_s2_1", false, true),
    ] {
        let mut b = b.clone();
        if stands {
            b.add_buff(enemy, None, up()).unwrap();
            frames(&mut b, 1);
        }
        let named = |a: &&AbilityRef| &*b.ability(a).meta.name == "WolvesDispersed";
        let from = b.unit(id).parts.iter().find(named).unwrap().clone();
        let data = Shipped::open().projectile(key).unwrap();
        let shot = b
            .launch(crate::engine::projectile::Launch {
                data: &data,
                from: crate::engine::projectile::Origin::Ability(from),
                start: b.hit_mount(enemy),
                target: b.hit_mount(enemy),
            })
            .unwrap();
        b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
        let flies = b.instance_uid(shot) != 0 && !b.shot(shot).stopped;
        let state = b.enemy(enemy).state();
        assert_eq!(flies, stays, "{key} {stands} {state:?}");
    }
}
