use crate::engine::ability::{BehaviourClass, BuffList};
use crate::engine::{BattleController as B, Blackboard, BlackboardValue::Number, BuffId, Fp};
use crate::entity::{AbilityEvent, AbilityRef, LifeType, PartState};

#[derive(Debug)]
pub(crate) struct Decay {
    pub buffs: BuffList,
    pub start: AbilityEvent,
    pub key: String,
    pub max: (String, Fp),
    pub hold: (String, Fp),
    pub total: (String, Fp),
}
#[derive(Clone, Copy, Default)]
struct Curve {
    max: Fp,
    hold: Fp,
    total: Fp,
}
impl Curve {
    // 311E428
    fn value(self, elapsed: Fp) -> Fp {
        let elapsed = elapsed.clamp(Fp::default(), self.total);
        if elapsed.at_most(self.hold) || self.total.at_most(self.hold) {
            self.max
        } else {
            self.max
                * ((self.total - elapsed) / (self.total - self.hold))
                    .clamp(Fp::default(), Fp::from(1))
        }
    }
}
#[derive(Clone, Default)]
struct Independent {
    curve: Curve,
    active: Vec<(BuffId, Curve)>,
    generation: u32,
    updating: bool,
    clearing: bool,
}
impl Decay {
    // 311D820: detach may re-enter while removing the buffs.
    fn clear(b: &mut B, a: &AbilityRef, i: usize) {
        let state = b.behaviour_mut::<Independent>(a, i);
        state.generation = state.generation.wrapping_add(1);
        if state.clearing {
            return;
        }
        state.clearing = true;
        let buffs = std::mem::take(&mut state.active);
        if b.ability(a).owner.lock(b).is_some() {
            for (buff, _) in buffs {
                b.remove_buff(buff);
            }
        }
        b.behaviour_mut::<Independent>(a, i).clearing = false;
    }
    fn apply(&self, b: &mut B, buff: BuffId, value: Fp) {
        let mut board = Blackboard::default();
        board.put(&self.key, Number(value.as_float()));
        let source = b.boards.insert(board);
        b.set_priority_entries(buff, std::slice::from_ref(&self.key), &source);
    }
    // 311DB14
    fn update(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let state = b.behaviour::<Independent>(a, i);
        if state.updating || state.active.is_empty() {
            return;
        }
        if b.ability(a).owner.lock(b).is_none() {
            return Self::clear(b, a, i);
        }
        let (generation, count) = (state.generation, state.active.len());
        b.behaviour_mut::<Independent>(a, i).updating = true;
        for at in (0..count).rev() {
            let (buff, curve) = b.behaviour::<Independent>(a, i).active[at];
            let buffs = &b.unit(buff.target).buffs;
            if !buffs.mapped(buff.uid) || buffs.is_finished(buff.uid) {
                b.behaviour_mut::<Independent>(a, i).active.remove(at);
                continue;
            }
            let elapsed = buffs.state(buff.uid).unwrap().existing;
            if curve.total.at_most(elapsed) {
                b.behaviour_mut::<Independent>(a, i).active.remove(at);
                b.remove_buff(buff);
            } else {
                self.apply(b, buff, curve.value(elapsed));
            }
            if generation != b.behaviour::<Independent>(a, i).generation {
                break;
            }
        }
        b.behaviour_mut::<Independent>(a, i).updating = false;
    }
    // 311DE78
    fn add(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let Some(id) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) else {
            return;
        };
        let state = b.behaviour::<Independent>(a, i);
        let (generation, curve) = (state.generation, state.curve);
        if !b.ability(a).attached || state.clearing || curve.total.at_most(Fp::default()) {
            return;
        }
        for data in self.buffs.iter() {
            let board = b.ability(a).board.clone();
            if data.life == LifeType::Limited {
                b.write(
                    Some(&board),
                    data.duration_key(),
                    Number(curve.total.as_float()),
                );
            }
            b.write(Some(&board), &self.key, Number(curve.max.as_float()));
            let added = b.give_ability_buff(a, id, data);
            if generation != b.behaviour::<Independent>(a, i).generation || !b.ability(a).attached {
                if let Some(buff) = added {
                    b.remove_buff(buff);
                }
                break;
            }
            if let Some(buff) = added.filter(|buff| !b.unit(id).buffs.is_finished(buff.uid)) {
                b.behaviour_mut::<Independent>(a, i)
                    .active
                    .push((buff, curve));
                self.apply(b, buff, curve.max);
                if generation != b.behaviour::<Independent>(a, i).generation {
                    break;
                }
            }
        }
    }
}
impl BehaviourClass for Decay {
    fn state(&self) -> Box<dyn PartState> {
        Box::<Independent>::default()
    }
    // 311D5B0
    fn set_data(&self, b: &mut B, a: &AbilityRef, i: usize) {
        let board = b.board(Some(&b.ability(a).board));
        let read =
            |(key, fallback): &(String, Fp)| board.number(key).map_or(*fallback, Fp::from_float);
        let total = read(&self.total).max(Fp::default());
        b.behaviour_mut::<Independent>(a, i).curve = Curve {
            max: read(&self.max),
            total,
            hold: read(&self.hold).clamp(Fp::default(), total),
        };
    }
    // 311D74C, 311E39C
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            Self::clear(b, a, i);
        } else if event == self.start && !b.behaviour::<Independent>(a, i).clearing {
            self.update(b, a, i);
            self.add(b, a, i);
        }
    }
    fn tick(&self, b: &mut B, a: &AbilityRef, i: usize, _: Fp) {
        self.update(b, a, i);
    }
}
