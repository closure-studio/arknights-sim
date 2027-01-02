use super::*;
use crate::engine::{Attribute, Buff};
use crate::entity::{AbilityPtr, BuffData, Terms};

pub(super) fn with_skill() -> (Battle, InstanceId, Snapshot) {
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_284_spot".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: (1_f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 2, col: 2 },
            direction: 1,
        }],
    };
    let mut run = Run::load(&DATA, "main_00-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    let mut s = b.snapshot();
    s.ability = Some(b.main_skill(id));
    let ptr = AbilityPtr::new(&b, s.ability.as_ref().unwrap());
    s.buff = Some(charges(&mut b, id, &ptr));
    (b, id, s)
}

fn charges(b: &mut Battle, id: InstanceId, ptr: &AbilityPtr) -> crate::engine::BuffId {
    let data = BuffData::from(Buff {
        key: "charges".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    b.create_buff(
        (id, Some(id)),
        &data.into(),
        Blackboard::default(),
        Some(ptr),
        None,
    )
    .unwrap()
}
