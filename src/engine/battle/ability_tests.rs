use super::buff_tests::{buff, run_for, stunning};
use super::side_tests::{DATA, advance_until, events, find, mixed, start, targets, template};
use super::*;
use crate::engine::{Attribute, EnemyState, InstanceId, Operation as Op, TickEvent};
use crate::entity::{BattleSide, Character, ComponentKey, DamageType, Marker, ModeSpec};
use crate::parts::ability::attack::MeleeAttack;
use crate::parts::ability::ranged::{Plain, Ranged};
use crate::stage::{GridPosition, Input, Member, Operation};

mod mode_transition;

pub(super) const SLIME: &str = "enemy_1007_slime";
const MOCOCK: &str = "enemy_1028_mocock";
pub(super) const SPOT: &str = "char_284_spot";
pub(super) const RANG: &str = "char_503_rang";
const DURIN: &str = "char_501_durin";

pub(super) fn load(stage: &str, squad: &[(&str, u32, (i32, i32), u8)]) -> Run {
    let (data, prefabs) = &*DATA;
    Run::load(data, stage, prefabs, &input(squad)).unwrap()
}

pub(super) fn input(squad: &[(&str, u32, (i32, i32), u8)]) -> Input {
    Input {
        squad: (1..)
            .zip(squad)
            .map(|(card, &(character, ..))| Member {
                card,
                character: character.into(),
                phase: 0,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            })
            .collect(),
        operations: (1..)
            .zip(squad)
            .map(|(card, &(_, frame, (row, col), direction))| Operation {
                stamp: (frame as f32 / 30.).to_bits(),
                op: 0,
                card,
                tile: GridPosition { row, col },
                direction,
            })
            .collect(),
    }
}

// 41-p51-b, battle 2.
pub(in crate::engine) const MAIN_01_01: &str = "stage main_01-01
run seed=78182649
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483784 char_381_bubble 0 1 8 0 0 1
member 2147483667 char_501_durin 0 1 19 0 -1 0
op 3f7ffff0 0 2147483652 2 6 3
op 4185554d 0 2147483784 3 5 3
op 41effff1 0 2147483667 4 6 3
";

pub(in crate::engine) fn captured_battle(counter: u32, header: &str) -> BattleController {
    let h = crate::trace::Trace::parse(&format!("trace 4 test\n{header}"))
        .unwrap()
        .header;
    let (data, prefabs) = &*DATA;
    let run = Run::load(data, &h.stage_id, prefabs, &h.input).unwrap();
    // Two deck previews per card and one allocation per enemy template precede state 0 1.
    let loading = 2 * run.squad.len() + run.enemies.len();
    let mut battle = BattleController::with_global_counter(h.seed, counter - loading as u32);
    battle.record_trace();
    battle.start_replay(Arc::new(run), true);
    assert!(battle.trace().unwrap().iter().any(|r| matches!(r.event,
        Event::State { from: 0, to: 1, objects, .. } if objects == counter)));
    battle
}

// R1 c2 through the first activation of skill 3.
const RANDOM_GROUP: &str = "stage main_02-10
run seed=78182649
member 2147483813 char_102_texas 2 80 0 5 0 7
member 2147483820 char_1028_texas2 2 90 0 5 0 7
member 2147483821 char_274_astesi 2 80 0 5 1 7 uniequip_002_astesi 1
member 2147483822 char_478_kirara 2 80 0 5 0 7
member 2147483823 char_158_milu 2 80 0 5 0 7
member 2147483824 char_332_archet 2 90 0 5 0 7
member 2147483825 char_298_susuro 2 70 0 5 0 7
member 2147483826 char_103_angel 2 90 0 5 0 7
member 2147483827 char_264_f12yin 2 90 0 5 2 7
op 3ffffff0 0 2147483813 2 4 0
op 415ffff2 0 2147483827 2 6 1
op 4209fff7 2 2147483827 2 6 0
";

fn talent_draws(b: &BattleController) -> impl DoubleEndedIterator<Item = [u32; 5]> + '_ {
    b.trace()
        .unwrap()
        .windows(2)
        .filter_map(|pair| match (&pair[0].event, &pair[1].event) {
            (Event::Draw { index, value }, Event::Dice { prob, hit }) => Some([
                pair[0].frame,
                *index as u32 - 1,
                (f64::from_bits(*value) as f32).to_bits(),
                *prob,
                (*hit).into(),
            ]),
            _ => None,
        })
}

fn shooting(base: Option<bool>) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(RANG, 1, (1, 6), 0)]);
    run.initial = run.cap;
    run.squad[0].panel.set(Attribute::HpRecovery, Fp::from(2));
    for spec in &mut run.enemies {
        spec.panel.set(Attribute::Def, Fp::from(0));
        spec.panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    let class = &mut run.squad[0].combat.abilities[0].class;
    let shooter = class.concrete().downcast_ref::<Ranged<Plain>>().unwrap();
    let mut shooter = Ranged {
        base: shooter.base.clone(),
        own: shooter.own.clone(),
        kind: Plain,
    };
    shooter.own.cached = base;
    *class = Arc::new(shooter);
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() == 1
    });
    let (id, _) = b.operators().next().unwrap();
    (b, id)
}
