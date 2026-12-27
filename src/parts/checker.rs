//! The checker owns its subscriptions. Neither a cast nor a change of the toggle owns them.
use crate::engine::ability::BuffList;
use crate::engine::{BattleController, BattleEvent, BuffId, Fp, Listener, ObjectPtr, UnitEvent};
use crate::entity::{AbilityRef, States};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) trait Checker: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn init(&self, state: &mut States);
    fn load(&self, b: &mut BattleController, a: &AbilityRef);
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool;
    fn attached(&self, b: &mut BattleController, a: &AbilityRef);
    fn detached(&self, b: &mut BattleController, a: &AbilityRef);
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) -> Option<bool>;
    fn restore_delay(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        Fp::from(0)
    }
}
#[derive(Debug)]
pub(crate) enum Tags {
    Map(Vec<String>),
    Game(bool),
}
impl Checker for Tags {
    fn init(&self, _: &mut States) {}
    fn load(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn initial(&self, b: &BattleController, _: &AbilityRef) -> bool {
        match self {
            Self::Map(keys) => b.contains_map_tag(keys),
            Self::Game(check) => *check && b.stage().rules.game_tag.as_deref() == Some("roguelike"),
        }
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        matches!(self, Self::Map(_)).then(|| self.initial(b, a))
    }
}
#[derive(Debug)]
struct RogueLife {
    min: i32,
    max: i32,
    equal: bool,
}
pub(crate) fn rogue(
    r: &mut (impl crate::read::Fields + ?Sized),
) -> crate::read::Result<Arc<dyn Checker>> {
    Ok(Arc::new(RogueLife {
        min: r.whole("_minLifePoint")?,
        max: r.whole("_maxLifePoint")?,
        equal: r.truth("_checkLifePointEqualMax")?,
    }))
}
#[derive(Clone, Copy)]
struct Bounds(i32, i32);
impl Checker for RogueLife {
    fn init(&self, own: &mut States) {
        own.add(Bounds(self.min, self.max));
    }
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        if !matches!(b.mode.kind(), 1 | 14) {
            return;
        }
        let Some(input) = b.game().unwrap().inputs.rogue else {
            return;
        };
        let bounds = if self.equal {
            Bounds(input.max_hp, input.max_hp)
        } else {
            Bounds(
                self.min,
                b.board(Some(&b.ability(a).board))
                    .int("life_point")
                    .unwrap_or(self.max),
            )
        };
        *b.ability_mut(a).own.get_mut() = bounds;
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        if !matches!(b.mode.kind(), 1 | 14) {
            return false;
        }
        let game = b.game().unwrap();
        let Some(input) = game.inputs.rogue else {
            return false;
        };
        // 30A3468 caps the live value by input.hp, not maxHp.
        let life = game.life_point().min(input.hp);
        let Bounds(min, max) = *b.ability(a).own.get::<Bounds>();
        life >= min && (max < 0 || life <= max)
    }
    fn attached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn detached(&self, _: &mut BattleController, _: &AbilityRef) {}
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        matches!(b.mode.kind(), 1 | 14).then(|| self.initial(b, a))
    }
}
#[derive(Debug)]
pub(crate) struct Blocked {
    pub min: i32,
    pub max: i32,
    pub use_min: bool,
    pub buffs: BuffList,
}
#[derive(Clone, Default)]
struct Blocking {
    min: i32,
    max: i32,
    given: Vec<(ObjectPtr, Vec<BuffId>)>,
    listener: Option<Listener>,
}
impl Blocked {
    fn update(b: &mut BattleController, a: &AbilityRef, buffs: &BuffList) {
        if buffs.is_empty() {
            return;
        }
        let owner = b.ability_owner(a);
        let targets = b.blockees(owner);
        let mut old = std::mem::take(&mut b.ability_mut(a).own.get_mut::<Blocking>().given);
        let mut given = Vec::new();
        for id in targets {
            let ptr = ObjectPtr::new(b, id);
            if let Some(i) = old.iter().position(|v| v.0 == ptr) {
                given.push(old.remove(i));
            } else {
                given.push((
                    ptr,
                    buffs
                        .iter()
                        .filter_map(|data| b.give_ability_buff(a, id, data))
                        .collect(),
                ));
            }
        }
        b.ability_mut(a).own.get_mut::<Blocking>().given = given;
        for (_, list) in old {
            for buff in list {
                b.remove_buff(buff);
            }
        }
    }
}
impl Checker for Blocked {
    fn init(&self, state: &mut States) {
        state.add(Blocking::default());
    }
    /// 309C5C4: `cnt` overrides exactly one bound.
    fn load(&self, b: &mut BattleController, a: &AbilityRef) {
        let count = b.board(Some(&b.ability(a).board)).int("cnt");
        let state = b.ability_mut(a).own.get_mut::<Blocking>();
        (state.min, state.max) = if self.use_min {
            (count.unwrap_or(self.min), self.max)
        } else {
            (self.min, count.unwrap_or(self.max))
        };
    }
    fn initial(&self, b: &BattleController, a: &AbilityRef) -> bool {
        let state = b.ability(a).own.get::<Blocking>();
        let owner = b.ability_owner(a);
        // 309C72C: of an enemy only whether it is in combat.
        let n = match b.is_enemy(owner) {
            true => i32::from(b.in_combat(owner)),
            false => b.blockees(owner).len() as i32,
        };
        n >= state.min && (state.max < 0 || n <= state.max)
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        let me = a.clone();
        let buffs = self.buffs.clone();
        let cb: Listener = Arc::new(move |b, _| Self::update(b, &me, &buffs));
        b.unit_mut(owner)
            .events
            .listen(UnitEvent::BlockeeChanged, false, &cb);
        b.events.listen(BattleEvent::RallypointReborn, false, &cb);
        b.ability_mut(a).own.get_mut::<Blocking>().listener = Some(cb);
        Self::update(b, a, &self.buffs);
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        let state = b.ability_mut(a).own.get_mut::<Blocking>();
        let old = std::mem::take(&mut state.given);
        if let Some(cb) = state.listener.take() {
            if let Some(id) = b.ability(a).owner.lock(b) {
                b.unit_mut(id).events.forget(UnitEvent::BlockeeChanged, &cb);
            }
            b.events.forget(BattleEvent::RallypointReborn, &cb);
        }
        for (_, list) in old {
            for buff in list {
                b.remove_buff(buff);
            }
        }
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, _: Fp) -> Option<bool> {
        Some(self.initial(b, a))
    }
}
