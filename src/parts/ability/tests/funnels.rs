//! The drones of funnel casters.
use super::casts::strike;
use super::spells::refusal;
use super::*;
use crate::entity::ComponentKey;
use crate::stage::{GridPosition, Operation};

const ROCKR: &str = "char_4040_rockr";
const WHITW2: &str = "char_1038_whitw2";
const VOLLEY: (AssetKind, &str, &str) = (Character, WHITW2, "MultiFunnelsNormalAttack");

/// What `source` has dealt to `target` since the row `from` of the trace.
pub(super) fn dealt(
    b: &BattleController,
    source: InstanceId,
    target: InstanceId,
    from: usize,
) -> Vec<f32> {
    let (source, target) = (b.instance_uid(source), b.instance_uid(target));
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|row| match row.event {
        Event::Modify {
            uid,
            source: by,
            target_type: 0,
            amount,
            ..
        } if (uid, by) == (target, source) => Some(Fp::from_raw(amount).as_float()),
        _ => None,
    });
    rows.collect()
}
/// An enemy that stands where it is and takes whatever comes, without resistance.
pub(super) fn dummy(b: &mut BattleController, id: InstanceId) {
    for (attribute, value) in [
        (Attribute::MaxHp, 1_000_000),
        (Attribute::Res, 0),
        (Attribute::MoveSpeed, 0),
    ] {
        b.overwrite_raw(id, attribute, Fp::from(value), true);
    }
    b.unit_mut(id).hp = Fp::from(1_000_000);
}
pub(super) fn near(got: &[f32], want: &[f32]) {
    let close = |(got, want): (&f32, &f32)| (got - want).abs() < 0.001;
    let all = got.len() == want.len() && got.iter().zip(want).all(close);
    assert!(all, "{got:?} instead of {want:?}");
}

/// A battle in which this operator alone is deployed at once. `skill` counts from 0.
pub(super) fn posted(
    character: &str,
    phase: usize,
    skill: i32,
    ((row, col), direction): ((i32, i32), u8),
) -> BattleController {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let data = GameData::open(&root.join("data")).unwrap();
    let prefabs = PrefabData::open(&root.join("prefab_data")).unwrap();
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: character.into(),
            phase,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: 0,
            op: 0,
            card: 1,
            tile: GridPosition { row, col },
            direction,
        }],
    };
    let mut run = Run::load(&data, "main_00-01", &prefabs, &input).unwrap();
    run.initial = run.cap;
    let mut b = BattleController::new(0);
    b.record_trace();
    b.start_game(Arc::new(run));
    b
}

/// 302DAB0 and 30F6504 with the trait of the shipped operator: 20% more by 15% for each hit on the same enemy, up to
/// 110%. Another enemy starts again.
#[test]
fn a_funnel_hits_the_same_enemy_harder_each_time() {
    check_streak(ROCKR);
    check_streak("char_328_cammou");
}

fn check_streak(character: &str) {
    let mut b = posted(character, 0, 0, ((4, 5), 2));
    let mut met = Vec::new();
    while met.len() < 2 {
        assert!(b.fixed_frame_cnt() < 9000);
        frames(&mut b, 1);
        let Some((id, _)) = b.operators().next() else {
            continue;
        };
        let hit = |enemy: &InstanceId| !met.contains(enemy) && !dealt(&b, id, *enemy, 0).is_empty();
        let Some(enemy) = b.enemies().map(|(id, _)| id).find(hit) else {
            continue;
        };
        met.push(enemy);
        dummy(&mut b, enemy);
        frames(&mut b, 600);
        let atk = b.unit(id).atk().as_float();
        let hits = dealt(&b, id, enemy, 0).into_iter().map(|hit| hit / atk);
        // The attack itself always hits with all of it.
        let hits: Vec<_> = hits.filter(|hit| (hit - 1.).abs() > 0.01).collect();
        // Others come nearer to the exit than the second one.
        let count = if met.len() == 1 { 8 } else { 2 };
        near(
            &hits[..count],
            &[0.2, 0.35, 0.5, 0.65, 0.8, 0.95, 1.1, 1.1][..count],
        );
        b.finish_me(enemy, Reason::Withdraw);
    }
}

/// Where this operator, facing left, has its SPECIAL_2.
fn special(character: &str, phase: usize, skill: i32) -> [f32; 2] {
    let mut b = posted(character, phase, skill, ((4, 5), 3));
    while b.operators().next().is_none() {
        frames(&mut b, 1);
    }
    frames(&mut b, 30);
    let id = b.operators().next().unwrap().0;
    let at = b.mount_point(id, crate::entity::MountKind(8));
    let [x, y, _] = b.root_position(id);
    [at[0] - x, at[1] - y]
}

#[test]
fn a_bake_record_has_more_mount_points_than_the_first_special_ones() {
    // `Funnel_s2` of its second skill launches from there, 26A57EC. The recording 130-r3.17 has the first point of its
    // flight at F3059.
    near(&special("char_4054_malist", 2, 1), &[-0.161, 0.679]);
    // 2706B3C: this one hangs on the node of the animator, which neither turns nor shrinks as the faces do.
    near(&special("char_4027_heyak", 0, 0)[..1], &[-1.]);
}

pub(super) fn with_trait(
    shipped: &Shipped,
    character: &str,
) -> (BattleController, InstanceId, InstanceId) {
    let mut spec = shipped
        .ability(Character, character, "MultiFunnelTrait")
        .unwrap()
        .specs;
    let board = [
        ("init_atk_scale", 0.2),
        ("delta_atk_scale", 0.15),
        ("max_atk_scale", 1.1),
        ("max_stack_cnt", 6.),
    ];
    let (mut b, id, _) = edited_neighbours(|run| {
        run.templates.extend(KNOWN.clone());
        let op = &mut run.squad[0];
        let key = ComponentKey(op.combat.abilities.len());
        op.combat.abilities.push(spec.pop().unwrap());
        op.combat.assigned.push((key, data(&board)));
        op.own_trait = vec![key];
    });
    let target = b.enemies().next().unwrap().0;
    dummy(&mut b, target);
    (b, id, target)
}

/// 302F7AC, 302EF78: `cnt` funnels more than one shoot with each attack. With
/// `_normalAttackMultiFunnelsButSingleAbility` (30F66CC) they count as one.
#[test]
fn several_funnels_can_count_as_one() {
    let mut shipped = Shipped::open();
    for (volley, scales) in [
        (1, [[0.2, 0.2], [0.35, 0.35]]),
        (0, [[0.2, 0.35], [0.5, 0.65]]),
    ] {
        let field = (
            "MultiFunnelTrait",
            "_normalAttackMultiFunnelsButSingleAbility",
        );
        shipped.set(VOLLEY.0, VOLLEY.1, field, json!(volley));
        let (mut b, id, target) = with_trait(&shipped, VOLLEY.1);
        let a = attach_of(&shipped, &mut b, id, VOLLEY, &[("cnt", 1.)]);
        let atk = b.unit(id).atk().as_float();
        for scales in scales {
            let from = b.trace().unwrap().len();
            cast(&mut b, &a, target);
            b.emit(UnitEvent::Attack, id, Arg::Nothing);
            frames(&mut b, 120);
            let hits = dealt(&b, id, target, from).into_iter().map(|hit| hit / atk);
            near(&hits.collect::<Vec<_>>(), &[scales[0], scales[1], 1.]);
        }
    }
}

/// 302DBD4 and 3018328: a funnel writes its scale into the damage that a shot in flight holds, so this one hits as hard
/// as the next.
#[test]
fn a_shot_in_flight_takes_the_scale_of_the_next_one() {
    let funnel = (Character, "char_4236_tmslot", "MultiFunnelNormalAttack");
    let (mut b, id, target) = with_trait(&SHIPPED, funnel.1);
    b.enemy_mut(target)
        .place(GridPosition { row: 3, col: 7 }.center());
    frames(&mut b, 1);
    let a = attach(&mut b, id, funnel, &[]);
    let (atk, from) = (b.unit(id).atk().as_float(), b.trace().unwrap().len());
    strike(&mut b, &a, target);
    strike(&mut b, &a, target);
    assert!(dealt(&b, id, target, from).is_empty());
    frames(&mut b, 60);
    let hits = dealt(&b, id, target, from).into_iter().map(|hit| hit / atk);
    near(&hits.collect::<Vec<_>>(), &[0.35, 0.35]);
}

/// 302F660: the funnels that take part come and go with the attack.
#[test]
fn only_the_funnels_that_take_part_are_attached() {
    let shipped = Shipped::open();
    for (more, count) in [(-1., 0), (0., 1), (1., 2), (9., 3)] {
        let (mut b, id, _) = two();
        let a = attach_of(&shipped, &mut b, id, VOLLEY, &[("cnt", more)]);
        let funnels: Vec<_> = b.ability(&a).children.iter().map(|c| c.0.clone()).collect();
        let on = |b: &BattleController| funnels.iter().filter(|a| b.ability(a).attached).count();
        assert_eq!((funnels.len(), on(&b)), (3, count));
        b.detach_ability(&a);
        assert_eq!(on(&b), 0);
    }
}

#[test]
fn a_funnel_trait_refuses_out_of_range_scales() {
    let from = (Character, ROCKR, "MultiFunnelTrait");
    refusal(from, from.2, "_initAtkScale", json!("7f7fffff"));
}

fn start_remote(character: &str) -> (BattleController, InstanceId, InstanceId) {
    let mut b = posted(character, 1, 1, ((4, 5), 2));
    while !b.operators().any(|(id, _)| b.unit(id).located)
        || !b.enemies().any(|(id, _)| b.moves_by_itself(id))
    {
        assert!(b.fixed_frame_cnt() < 3000);
        frames(&mut b, 1);
    }
    let id = b.operators().next().unwrap().0;
    let target = b
        .enemies()
        .find(|(id, _)| b.moves_by_itself(*id))
        .unwrap()
        .0;
    dummy(&mut b, target);
    b.change_own_sp(id, Fp::from(100), true);
    assert!(b.op_trig_skill(id, false, false));
    let (x, y) = b.grid(id).center();
    b.set_position(target, (x, y - 1.));
    (b, id, target)
}

/// 3027210, 2EA7DBC, 2EA8310: a single launch keeps hitting until its target is lost.
#[test]
fn cammou_reuses_the_remote_funnel_until_it_stops() {
    use crate::engine::{Flag, ability::Channel};
    use crate::entity::Provider;
    let (mut b, id, target) = start_remote("char_328_cammou");
    let from = b.trace().unwrap().len();
    for _ in 0..120 {
        frames(&mut b, 1);
        if !funnel_hits(&b, id, target, from).is_empty() {
            break;
        }
    }
    near(&funnel_hits(&b, id, target, from), &[0.2]);
    let attack = b.channel(id, Channel::Attack).unwrap();
    let child = b.ability(&attack).children[0].0.clone();
    assert!(b.ability(&child).cast.active);
    let mut lost = b.clone();
    lost.give_flags(target, Provider::Skill, &[Flag::TargetFree], true);
    frames(&mut lost, 3);
    assert!(!lost.ability(&child).cast.active);
    frames(&mut b, 3);
    assert!(b.ability(&child).cast.active);
    lost.give_flags(target, Provider::Skill, &[Flag::TargetFree], false);
    frames(&mut lost, 60);
    assert!(lost.ability(&child).cast.active);
    frames(&mut b, 57);
    near(&funnel_hits(&b, id, target, from), &[0.2, 0.35]);
}

/// The first pair has reached a stationary target before overload.
fn tmslot() -> (BattleController, InstanceId, InstanceId, AbilityRef) {
    let (mut b, id, target) = start_remote("char_4236_tmslot");
    for _ in 0..120 {
        let from = b.trace().unwrap().len();
        frames(&mut b, 1);
        let hits = funnel_hits(&b, id, target, from);
        if !hits.is_empty() {
            near(&hits, &[0.2, 0.2]);
            assert_eq!(b.unit(id).mode, 1);
            let a = b
                .channel(id, crate::engine::ability::Channel::Attack)
                .unwrap();
            assert_eq!(b.ability(&a).children.len(), 2);
            return (b, id, target, a);
        }
    }
    panic!("the two remote funnels never hit");
}

fn funnel_hits(b: &BattleController, id: InstanceId, target: InstanceId, from: usize) -> Vec<f32> {
    let atk = b.unit(id).atk().as_float();
    dealt(b, id, target, from)
        .into_iter()
        .map(|x| x / atk)
        .filter(|x| *x < 0.99)
        .collect()
}

/// 2EAEDC0: after ten steps of 1.3s - dt, doubling speed leaves fourteen steps, not a fresh period.
#[test]
fn tmslot_retimes_the_flying_pair_without_losing_progress() {
    let (mut b, id, target, _) = tmslot();
    let from = b.trace().unwrap().len();
    frames(&mut b, 10);
    b.overwrite_raw(id, Attribute::AttackSpeed, Fp::from(200), true);
    frames(&mut b, 13);
    assert!(funnel_hits(&b, id, target, from).is_empty());
    frames(&mut b, 1);
    near(&funnel_hits(&b, id, target, from), &[0.35, 0.35]);
}

/// 302EA54 / 30F6E54: discarding S2 interrupts both children and returns the first one's streak.
#[test]
fn tmslot_detaches_both_funnels_and_hands_the_count_back_to_normal() {
    let (mut b, id, target, a) = tmslot();
    let from = b.trace().unwrap().len();
    frames(&mut b, 39);
    near(&funnel_hits(&b, id, target, from), &[0.35, 0.35]);
    let children = b.ability(&a).children.clone();
    assert!(children.iter().all(|(c, _)| b.ability(c).cast.active));
    assert!(b.op_trig_skill(id, false, false));
    frames(&mut b, 2);
    assert_eq!(b.unit(id).mode, 0);
    for (child, _) in children {
        let own = b.ability(&child);
        assert!(!own.attached && !own.cast.active);
        assert_eq!(
            own.cast.reason,
            Some(crate::entity::FinishReason::Interrupted)
        );
    }
    let from = b.trace().unwrap().len();
    for _ in 0..90 {
        frames(&mut b, 1);
        let hits = funnel_hits(&b, id, target, from);
        if !hits.is_empty() {
            near(&hits, &[0.5]);
            return;
        }
    }
    panic!("no normal funnel after discarding S2");
}

/// 30F6080 / 302ECF4: only the parent cast can recall a pair still waiting to recover.
#[test]
fn tmslot_recasts_during_recovery_but_disarmed_ticks_wait_for_it() {
    use crate::engine::Flag;
    use crate::entity::Provider;
    let (mut b, id, target, a) = tmslot();
    let host = b.ability(&b.own_trait_ability(id).unwrap()).host;
    let children = b.ability(&a).children.clone();
    let active = |b: &BattleController| {
        children
            .iter()
            .filter(|(c, _)| b.ability(c).cast.active)
            .count()
    };
    b.give_flags(target, Provider::Skill, &[Flag::TargetFree], true);
    frames(&mut b, 3);
    b.give_flags(target, Provider::Skill, &[Flag::TargetFree], false);
    assert!(b.host_running(host));
    assert_eq!(active(&b), 0);

    let mut overloaded = b.clone();
    b.interrupt_ability(&a);
    cast(&mut b, &a, target);
    b.emit(UnitEvent::Attack, id, Arg::Nothing);
    frames(&mut b, 3);
    assert!(!b.host_running(host));
    assert_eq!(active(&b), 2);
    assert!(
        children
            .iter()
            .all(|(c, _)| b.input_target(c) == Some(target))
    );

    assert!(overloaded.force_overload(id));
    frames(&mut overloaded, 28);
    assert!(!overloaded.unit(id).can_attack());
    assert!(overloaded.ability(&a).cooldown.ready());
    assert!(overloaded.host_running(host));
    assert_eq!(active(&overloaded), 0);
    let from = overloaded.trace().unwrap().len();
    frames(&mut overloaded, 16);
    assert!(!overloaded.host_running(host));
    assert_eq!(active(&overloaded), 2);
    assert!(
        children
            .iter()
            .all(|(c, _)| overloaded.input_target(c).is_none())
    );
    near(&funnel_hits(&overloaded, id, target, from), &[0.35, 0.35]);
}

/// 30F6BEC: only the streak is shared, so the two launches still both deal damage.
#[test]
fn tmslot_remote_hits_use_the_first_launcher_of_the_same_name() {
    let key = "char_4236_tmslot";
    let from = (Character, key, "MultiFunnelRemoteAttack");
    let mut shipped = Shipped::open();
    let first_shot = "projectile_chr_tmslot_funnel_s2_1";
    if let Err(why) = shipped.projectile(first_shot) {
        // Older indexes lack this overload effect; the attack below is not overloaded.
        assert!(
            why.to_string().contains("tmslot_skill_02_start_overload"),
            "{why}"
        );
        crate::stage::prefab::shipped::silence(&mut shipped, first_shot);
    }
    for (by_name, alias, missing_delta, second) in [
        (1, None, false, 0.2),
        (1, Some("S2Funnel_1"), false, 0.35),
        (1, Some(""), false, 0.2),
        (1, Some("S2Funnel_1"), true, 0.2),
        (0, Some("S2Funnel_1"), false, 0.2),
    ] {
        if by_name == 0 {
            shipped.set(
                Character,
                key,
                ("MultiFunnelTrait", "_useFunnelSearchNameAsDataKey"),
                json!(0),
            );
        }
        let (mut b, id, target) = with_trait(&shipped, key);
        if missing_delta {
            // 30F5DD8 falls back to the trait prefab's zero, not the launcher's board.
            let talent = b.own_trait_ability(id).unwrap();
            let board = [
                ("init_atk_scale", 0.2),
                ("max_atk_scale", 1.1),
                ("max_stack_cnt", 6.),
            ];
            b.give_ability(&talent, id, &data(&board));
        }
        b.unit_mut(id).clips = Shipped::clips(key);
        let a = attach_of(
            &shipped,
            &mut b,
            id,
            from,
            &[("cnt", 1.), ("delta_atk_scale", 0.8)],
        );
        let children = b.ability(&a).children.clone();
        assert_eq!(children.len(), 2);
        assert_eq!(b.ability(&children[0].0).meta.name.as_ref(), "S2Funnel_1");
        assert_eq!(b.ability(&children[1].0).meta.name.as_ref(), "S2Funnel_2");
        if let Some(name) = alias {
            for (child, _) in children {
                Arc::make_mut(&mut b.ability_mut(&child).meta).name = name.into();
            }
        }
        let start = b.trace().unwrap().len();
        cast(&mut b, &a, target);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 60);
        let hits = funnel_hits(&b, id, target, start);
        assert!(hits.len() >= 2, "{hits:?}");
        near(&hits[..2], &[0.2, second]);
    }
    let shot = "projectile_chr_tmslot_funnel_s2_2";
    shipped.set(
        AssetKind::Projectile,
        shot,
        ("MultiFunnelHitBehaviour", "_waitFirstPeriod"),
        json!(1),
    );
    let why = shipped.projectile(shot).unwrap_err().to_string();
    assert!(why.contains("_waitFirstPeriod"), "{why}");
}

/// 302D0CC, 29FD0A0 and 26DF718: without a key the attack of the third form of char_4056_titi is cast and ends as ever,
/// but nothing flies.
#[test]
fn an_attack_without_a_projectile_key_is_cast_and_sends_nothing() {
    const TITI: &str = "char_4056_titi";
    const CLASS: &str = "RangedAttack";
    for (key, sent) in [("", 0), ("projectile_arrow", 1)] {
        let mut own = Shipped::open();
        own.change(Character, TITI, |_, rows| {
            let name = "Torappu.Battle.Abilities.RangedAttack";
            let at = |rows: &[serde_json::Value], id: i64| {
                rows.iter().position(|r| r[0].as_i64() == Some(id)).unwrap()
            };
            let (first, third) = (
                rows.iter().position(|r| r[1] == name).unwrap(),
                at(rows, 7302765911631410474),
            );
            // The third one, on the object of the first, which is the one that is read.
            let object = rows[first][2][0].clone();
            rows[first][2] = rows[third][2].clone();
            rows[first][2][0] = object;
        });
        if !key.is_empty() {
            own.set(Character, TITI, (CLASS, "_projectileKey"), json!(key));
        }
        let (mut b, id, target) = two();
        let a = attach_of(&own, &mut b, id, (Character, TITI, CLASS), &[]);
        cast(&mut b, &a, target);
        assert!(b.ability(&a).cast.active);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 1);
        let shots = b.shots();
        let own = shots
            .iter()
            .filter_map(|shot| shot.lock(&b))
            .filter(|&shot| {
                let from = b.shot(shot).ability.as_ref();
                from.and_then(|from| from.lock(&b)) == Some(&a)
            });
        assert_eq!(own.count(), sent, "{key}");
        assert_eq!(b.ability(&a).cast.spells, 1);
        frames(&mut b, 300);
        assert!(!b.ability(&a).cast.active);
    }
}
