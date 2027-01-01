use super::ability_tests::{RANG, input};
use super::buff_tests::{buff, flagged, run_for, struck};
use super::side_tests::{DATA, advance_until, start};
use super::*;
use crate::engine::{Attribute, Buff, Flag, InstanceId, ObjectPtr, Operation as Op};
use crate::entity::DamageType;
use crate::stage::{Module, Operation};

const MATOIMARU: &str = "char_289_gyuki";
const PLUME: &str = "char_192_falco";

const ATK: Fp = Fp::from_raw(2576980377600);

fn matoimaru(redeployed: bool) -> (BattleController, InstanceId) {
    let mut input = input(&[(MATOIMARU, 1, (3, 5), 0)]);
    let member = &mut input.squad[0];
    (member.phase, member.level) = (2, 40);
    member.module = Some(Module {
        id: "uniequip_002_gyuki".into(),
        level: 1,
    });
    if redeployed {
        let again = Operation {
            stamp: 20f32.to_bits(),
            ..input.operations[0]
        };
        input.operations.push(again);
    }
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.squad[0].panel.set(Attribute::RespawnTime, Fp::from(1));
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() > 0
    });
    let enemy = b.enemies().next().unwrap().0;
    (b, enemy)
}

fn operator(b: &BattleController) -> InstanceId {
    b.operators().next().unwrap().0
}

fn told(b: &mut BattleController, act: impl FnOnce(&mut BattleController)) -> Vec<String> {
    let from = b.trace().unwrap().len();
    let units: Vec<u32> = b.operators().map(|(id, _)| b.instance_uid(id)).collect();
    act(b);
    let buffs = side_tests::buffs(b);
    let word = |event: &Event| {
        Some(match event {
            Event::Modify {
                applied: 0, reason, ..
            } => format!("cancel {reason}"),
            Event::Modify {
                source,
                target_type: 0,
                amount,
                real,
                ..
            } => {
                let own = units.contains(source);
                let by = if own { "own" } else { "enemy" };
                format!("{by} {amount} {real}")
            }
            Event::Hp { before, after, .. } => format!("hp {before} {after}"),
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => format!("on {}", buffs[buff].1),
            Event::BuffOff { .. } => "off".into(),
            Event::HpZero { .. } => "zero".into(),
            Event::Log {
                log_type: 3, extra, ..
            } => format!("finish {extra}"),
            Event::Card { to, .. } => format!("card {to}"),
            Event::Log {
                log_type: 9, after, ..
            } => format!("cost {}", f32::from_bits(*after)),
            Event::CostMod { delta, .. } => format!("change {delta}"),
            Event::UnitState { to, .. } => format!("state {to}"),
            _ => return None,
        })
    };
    let rows = &b.trace().unwrap()[from..];
    rows.iter().filter_map(|r| word(&r.event)).collect()
}

fn hit(b: &mut BattleController, enemy: InstanceId, target: InstanceId) -> Vec<String> {
    told(b, |b| {
        struck(b, Some(enemy), target, ATK, DamageType::Physical)
    })
}

const HITS: [(i64, i64, i64); 13] = [
    (18028554766464, -2078764173120, 15949790593344),
    (15949790593344, -2078764173120, 13871026420224),
    (13871026420224, -2078764173120, 11792262247104),
    (11792262247104, -2078764173120, 9713498073984),
    (9713498073984, -2078764173120, 7634733900864),
    (7634733900864, -2078764173120, 5555969727744),
    (5555969727744, -2078764173120, 3477205554624),
    (3477205554624, -2078764173120, 1398441381504),
    // F1480 #1597946-80 and F5428 #2112629.
    (1398441381504, 5812980632540, 7211422014044),
    (7211422014044, -2078764173120, 5132657840924),
    (5132657840924, -2078764173120, 3053893667804),
    (3053893667804, -2078764173120, 975129494684),
    // F1796 #1627479-533 and F5744 #2174741-95.
    (975129494684, -975129494684, 0),
];

const HEAL: [&str; 2] = [
    "hp 4294967296 18028554766464",
    "own 18028554766464 18024259799168",
];
const LOWER: &str = "hp 18028554766464 7211422014044";
const REBORN: &str = "on gyuki_e_muso[reborn_effect]";

fn second(buff: Buff) -> Buff {
    Buff {
        lifetime: Some(Fp::from(1)),
        ..buff
    }
}

fn swollen(modifiers: &[(Attribute, Op, f32)]) -> (BattleController, InstanceId, BuffId) {
    let (mut b, _) = matoimaru(false);
    let id = operator(&b);
    let modifiers = [&[(Attribute::MaxHp, Op::Multiplier, 99.)], modifiers].concat();
    let larger = second(buff("larger", &modifiers));
    let larger = b.add_buff(id, None, larger).unwrap().unwrap();
    (b, id, larger)
}
