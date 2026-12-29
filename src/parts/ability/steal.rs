//! StealAttributeAbility: each cast takes some of an attribute off its target, and its owner has the sum of it.
use super::action::EmptyAbility;
use crate::engine::ability::AbilityClass;
use crate::engine::{
    Attribute, BattleController, Blackboard, BlackboardValue, BuffId, Fp, InstanceId, ObjectPtr,
};
use crate::entity::{AbilityPtr, AbilityRef, Assignment, BuffData, Finished, Operation, States};
use std::collections::BTreeMap;
use std::sync::Arc;

/// 3101290: the entries of buff_table.json for the target and for the owner, by the name of the attribute.
pub(crate) fn buffs(attribute: &str) -> [String; 2] {
    ["steal_attr_target", "steal_attr_self"].map(|key| format!("{key}[{attribute}]"))
}

#[derive(Debug)]
pub(crate) struct Rule {
    pub attribute: Attribute,
    pub operation: Operation,
    /// The entry of the board that has what a target loses.
    pub key: &'static str,
    pub once: String,
    pub most: Most,
    /// `_finishTargetBuffWhenInvalid`
    pub ends_with_owner: bool,
    /// `_finishOwnerBuffWhenTargetInvalid`
    pub gives_back: bool,
    /// `_keepTargetAttributeAtLeastOneAfterSteal`
    pub leaves_one: bool,
    /// `_refreshStealValuesBeforeCast`
    pub refreshes: bool,
    pub taken: Arc<BuffData>,
    pub held: Arc<BuffData>,
}
/// The entry of the board that limits the sum.
#[derive(Debug)]
pub(crate) enum Most {
    Fixed(String),
    /// As a share of what its owner has without it.
    Scaled(String),
}
#[derive(Debug)]
pub(crate) struct Steal(pub Arc<Rule>);

#[derive(Clone)]
struct Stolen {
    rule: Arc<Rule>,
    once: f32,
    most: f32,
    total: f32,
    /// By the UID of the target. Native also keeps the entry of a buff that was not added.
    from: BTreeMap<u32, (Option<BuffId>, f32)>,
    /// Those of the casts since the last tick.
    fresh: Vec<(ObjectPtr, Option<BuffId>)>,
    held: Option<BuffId>,
}
impl Stolen {
    fn sum(&self) -> f32 {
        if self.total < self.most {
            self.total
        } else {
            self.most
        }
    }
}
fn own<'b>(b: &'b BattleController, a: &AbilityRef) -> &'b Stolen {
    b.ability(a).own.get()
}
fn own_mut<'b>(b: &'b mut BattleController, a: &AbilityRef) -> &'b mut Stolen {
    b.ability_mut(a).own.get_mut()
}
/// 3101194
fn refresh(b: &mut BattleController, a: &AbilityRef) -> bool {
    let rule = own(b, a).rule.clone();
    let board = b.board(Some(&b.ability(a).board));
    let number = |key: &str| board.number(key).unwrap_or(0.);
    let once = number(&rule.once);
    let most = match &rule.most {
        Most::Fixed(key) => number(key),
        // 31016DC
        Most::Scaled(key) => {
            let has = b.unit(b.ability_owner(a)).get(rule.attribute).as_float();
            number(key) * (has - own(b, a).sum())
        }
    };
    let own = own_mut(b, a);
    (own.once, own.most) = (once, most);
    once <= most
}
/// AddBuffById without a board.
fn hold(b: &mut BattleController, a: &AbilityRef) {
    let data = own(b, a).rule.held.clone();
    let (id, by) = (b.ability_owner(a), AbilityPtr::new(b, a));
    let board = data.join(&Blackboard::default());
    let held = b.create_buff((id, Some(id)), &data, board, Some(&by), None);
    own_mut(b, a).held = held;
}
/// 3100E24
fn held(b: &mut BattleController, a: &AbilityRef) -> Option<BuffId> {
    if !own(b, a).held.is_some_and(|buff| b.has_buff(buff)) {
        hold(b, a);
    }
    own(b, a).held
}
/// 3101C5C
fn show(b: &mut BattleController, a: &AbilityRef) {
    if let Some(buff) = held(b, a) {
        let own = own(b, a);
        let (value, rule) = (Fp::from_float(own.sum()), own.rule.clone());
        b.update_terms(buff, rule.attribute, |terms| {
            *terms.of(rule.operation) = value;
        });
    }
}
fn owner_alive(b: &BattleController, a: &AbilityRef) -> bool {
    let owner = b.ability(a).owner.lock(b);
    owner.is_some_and(|id| b.alive(id))
}
/// TriggerByTarget 3101A34. Nothing happens if `buff` is not the one that `target` has from here.
pub(in crate::parts) fn lose(
    b: &mut BattleController,
    a: &AbilityRef,
    target: Option<InstanceId>,
    buff: Option<BuffId>,
) {
    let Some(own) = b.ability(a).own.find::<Stolen>() else {
        return;
    };
    let Some(uid) = target.map(|id| b.instance_uid(id)) else {
        return;
    };
    let Some(&(Some(had), value)) = own.from.get(&uid) else {
        return;
    };
    if !owner_alive(b, a) || !b.has_buff(had) || Some(had) != buff {
        return;
    }
    let own = own_mut(b, a);
    if own.rule.gives_back {
        own.total -= value;
    }
    own.from.remove(&uid);
    b.remove_buff(had);
    show(b, a);
}
impl AbilityClass for Steal {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(false))
    }
    fn init_state(&self, own: &mut States) {
        own.add(Stolen {
            rule: self.0.clone(),
            once: 0.,
            most: 0.,
            total: 0.,
            from: BTreeMap::new(),
            fresh: Vec::new(),
            held: None,
        });
    }
    /// 3100FB0. The template of what a target gets finds this ability again by its name.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        EmptyAbility(false).set_data(b, a, owner, data);
        refresh(b, a);
        let own = own_mut(b, a);
        own.total = 0.;
        own.from.clear();
        let name = BlackboardValue::String(b.ability(a).meta.name.to_string());
        b.assign_ability_board(a, "ability_name", name);
    }
    /// 3101498
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        EmptyAbility(false).reset(b, a);
        let own = own_mut(b, a);
        own.total = 0.;
        own.from.clear();
    }
    /// 3101804
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        EmptyAbility(false).attached(b, a);
        hold(b, a);
    }
    /// 31018F0
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        EmptyAbility(false).detached(b, a);
        if let Some(buff) = own_mut(b, a).held.take() {
            b.remove_buff(buff);
        }
    }
    /// 3101D5C: it is no cast, and nobody hears of it.
    fn cast_on(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        let Some(target) = target.filter(|&id| b.alive(id)) else {
            return false;
        };
        if !owner_alive(b, a) {
            return false;
        }
        let rule = &self.0;
        if rule.refreshes {
            if !refresh(b, a) {
                return false;
            }
            show(b, a);
        }
        let (uid, own) = (b.instance_uid(target), own(b, a));
        let mut value = own.once;
        if let Some(&(buff, old)) = own.from.get(&uid) {
            let Some(buff) = buff.filter(|&buff| b.has_buff(buff)) else {
                return false;
            };
            if old >= own.most {
                return false;
            }
            value = if value + old < own.most {
                value + old
            } else {
                own.most
            };
            let own = own_mut(b, a);
            own.total -= old;
            own.from.remove(&uid);
            b.remove_buff(buff);
        }
        let has = b.unit(target).get(rule.attribute).as_float();
        if rule.leaves_one && has - value < 1. {
            value = (has - 1.).max(0.);
        }
        own_mut(b, a).total += value;
        b.assign_ability_board(a, rule.key, BlackboardValue::Number(-value));
        let buff = b.give_ability_buff(a, target, &rule.taken);
        own_mut(b, a).from.insert(uid, (buff, value));
        if rule.ends_with_owner {
            if let (Some(parent), Some(buff)) = (held(b, a), buff) {
                b.derive(buff, parent, true);
            }
        }
        show(b, a);
        let target = ObjectPtr::new(b, target);
        own_mut(b, a).fresh.push((target, buff));
        true
    }
    /// 3102350
    fn cast_direct(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        if let Some(buff) = own(b, a).held {
            b.remove_buff(buff);
        }
        let own = own_mut(b, a);
        own.total = 0.;
        own.from.clear();
        true
    }
    /// 31024D0
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        EmptyAbility(false).tick_ability(b, a, dt);
        for (target, buff) in std::mem::take(&mut own_mut(b, a).fresh) {
            let target = target.lock(b);
            if !target.is_some_and(|id| b.alive(id)) {
                lose(b, a, target, buff);
            }
        }
    }
}
