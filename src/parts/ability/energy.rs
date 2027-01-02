//! EnergyBuffAbility. The board is a request; only a successful AddBuff sets the stack handle.
use super::action::EmptyAbility;
use crate::engine::{
    BattleController as B, BlackboardValue::Number, BuffId, InstanceId, ability::AbilityClass,
};
use crate::entity::{AbilityRef, Assignment, BuffData, States};
use std::sync::Arc;

const ENERGY: &str = "blacksteel_energy";

#[derive(Debug)]
pub(super) struct Energy {
    pub buff: Arc<BuffData>,
    pub cast: Option<String>,
}

#[derive(Clone)]
struct Charge {
    data: Arc<BuffData>,
    max: i32,
    buff: Option<BuffId>,
    cast: Option<AbilityRef>,
}

impl Charge {
    fn count(&self, b: &B) -> Option<i32> {
        let buff = self.buff?;
        b.unit(buff.target).buffs.stack(buff.uid, false)
    }
}

impl AbilityClass for Energy {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(false))
    }
    fn init_state(&self, own: &mut States) {
        own.add(Charge {
            data: self.buff.clone(),
            max: 1,
            buff: None,
            cast: None,
        });
    }
    // 308FFC8
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        EmptyAbility(false).set_data(b, a, id, data);
        let max = b
            .board(Some(&b.ability(a).board))
            .int("max_stack_cnt")
            .unwrap_or(1);
        let state = b.ability_mut(a).own.get_mut::<Charge>();
        state.max = max;
        state.buff = None;
        state.cast = None;
    }
    // 309020C, 3090280
    fn located(&self, b: &mut B, a: &AbilityRef) {
        let initial = b
            .board(Some(&b.ability(a).board))
            .int("init_stack_cnt")
            .unwrap_or(0);
        let max = b.ability(a).own.get::<Charge>().max;
        b.assign_ability_board(a, ENERGY, Number(initial.min(max) as f32));
        if let Some(name) = &self.cast {
            let cast = b.named_ability(b.ability_owner(a), name);
            b.ability_mut(a).own.get_mut::<Charge>().cast = cast;
        }
        update(b, a);
    }
    // 30900F8, 309016C
    fn detach(&self, b: &mut B, a: &AbilityRef) {
        EmptyAbility(false).detach(b, a);
        b.assign_ability_board(a, ENERGY, Number(0.));
        update(b, a);
    }
}

// 30903D4, 308FCB4
pub(in crate::parts) fn update(b: &mut B, a: &AbilityRef) {
    let Some(state) = b.ability(a).own.find::<Charge>() else {
        return;
    };
    if state.cast.as_ref().is_some_and(|cast| b.affecting(cast)) {
        return;
    }
    let (max, data) = (state.max, state.data.clone());
    let requested = b.board(Some(&b.ability(a).board)).int(ENERGY).unwrap_or(0);
    let wanted = if requested < 0 { 0 } else { requested.min(max) };
    b.assign_ability_board(a, ENERGY, Number(wanted as f32));
    let current = b.ability(a).own.get::<Charge>().count(b).unwrap_or(0);
    if wanted == current {
        return;
    }
    let owner = b.ability_owner(a);
    if wanted > current {
        for _ in current..wanted {
            if let Some(buff) = b.give_ability_buff(a, owner, &data) {
                b.ability_mut(a).own.get_mut::<Charge>().buff = Some(buff);
            }
        }
        let state = b.ability(a).own.get::<Charge>();
        if let Some(cast) = state.cast.clone().filter(|_| state.count(b) == Some(max)) {
            b.cast_on(&cast, Some(owner), None, true);
        }
    } else {
        for _ in wanted..current {
            if b.ability(a).own.get::<Charge>().count(b).is_none() {
                break;
            }
            b.unstack_buffs(owner, &data.key, None, (1, true));
            if b.ability(a).own.get::<Charge>().count(b) == Some(0) {
                b.ability_mut(a).own.get_mut::<Charge>().buff = None;
            }
        }
    }
}

#[test]
fn b5_esabr_hud_attaches_the_energy_ability_and_only_growth_to_max_casts() {
    use crate::engine::{By, action::BUFF, scheduler::MAIN};
    use crate::stage::{
        GameData, Run,
        prefab::shipped::{LEVEL_INPUTS, scheduler_nodes},
    };
    use std::path::Path;

    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let mut run = Run::load(&data, "act28side_01", &LEVEL_INPUTS, &Default::default()).unwrap();
    let action = scheduler_nodes(
        &[("TriggerSpecifiedAbility", "enemy_esabr_add_energy")],
        &mut run,
    )
    .pop()
    .unwrap();
    let mut b = B::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[0].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1353_esabr", route, &Default::default())
        .unwrap();
    b.on_tick(|_, _| {});
    let a = b.named_ability(id, ENERGY).unwrap();
    let over = b.named_ability(id, "over_energy").unwrap();
    let board = b.ability(&a).board.clone();
    let max = b.board(Some(&board)).int("max_stack_cnt").unwrap();
    let count = |b: &B| b.stack_of(id, "act28side_energy_buff", By::Anyone, false);
    let trigger = |b: &mut B, amount: i32| {
        b.assign_ability_board(&a, ENERGY, Number(amount as f32));
        let mut s = b.snapshot();
        s.buff = b
            .enabled_buffs(id, "blacksteel_energy[mark]", By::Anyone)
            .next();
        let event = b.unit(id).buffs.board(s.buff.unwrap().uid).unwrap().clone();
        b.run_actions(&action, Some(&event), BUFF, &mut s)
    };
    assert_eq!(b.board(Some(&board)).int(ENERGY), Some(0));
    assert!(trigger(&mut b, max - 1));
    assert_eq!(count(&b), max - 1);
    assert!(!b.affecting(&over));
    let mut below = b.clone();
    assert!(trigger(&mut b, max + 1));
    assert_eq!(count(&b), max);
    assert_eq!(b.board(Some(&board)).int(ENERGY), Some(max));
    assert!(b.affecting(&over));
    assert!(trigger(&mut b, 1));
    assert_eq!(count(&b), max);
    assert!(trigger(&mut below, 1));
    assert_eq!(count(&below), 1);
    below.detach_ability(&a);
    assert_eq!(count(&below), 0);
    assert_eq!(below.board(Some(&board)).int(ENERGY), Some(0));
}
