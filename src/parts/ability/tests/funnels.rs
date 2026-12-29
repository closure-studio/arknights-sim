//! The drones of funnel casters.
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
    let mut b = posted(ROCKR, 0, 0, ((4, 5), 2));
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

fn with_trait(shipped: &Shipped, character: &str) -> (BattleController, InstanceId, InstanceId) {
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
        let atk = b.unit(id).atk().as_float();
        let start = b.trace().unwrap().len();
        cast(&mut b, &a, target);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 60);
        let hits: Vec<_> = dealt(&b, id, target, start)
            .into_iter()
            .map(|x| x / atk)
            .filter(|x| *x < 0.99)
            .collect();
        assert!(hits.len() >= 2, "{hits:?}");
        near(&hits[..2], &[0.2, second]);
    }
    refusal(from, from.2, "_useExtraActiveCntAbility", json!(1));
    refusal(from, from.2, "_alwaysUseFunnelSelector", json!(1));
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
