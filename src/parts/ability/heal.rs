//! Heal and RangedHeal (303D69C, 303F1A8).
use super::hit::{HitList, merge_scale};
use crate::engine::ability::{AbilityClass, Animated};
use crate::engine::action::ActionList;
use crate::engine::{BattleController, Fp, InstanceId};
use crate::entity::{
    AbilityEvent, AbilityRef, Assignment, Effects, HitRef, MELEE, RANGED, Shot, States,
};
use crate::parts::node::hit::{ElementHit, Heal as HealNode};

#[derive(Debug)]
pub(crate) struct Heal {
    pub base: Animated,
    pub hp_ratio: bool,
    pub continuous: bool,
    pub ignore_free: bool,
    pub no_node: bool,
    pub ep: bool,
    pub scale_ep: bool,
    pub force_cached: bool,
}
#[derive(Clone, Default)]
struct Healing(Option<HitList<HealNode>>);
impl Heal {
    fn node(&self, b: &mut BattleController, scale: Fp) -> HealNode {
        HealNode {
            state: b.make_hit(scale),
            hp_ratio: self.hp_ratio,
            continuous: self.continuous,
            ignore_free: self.ignore_free,
            force_cached: self.force_cached,
        }
    }
}
impl AbilityClass for Heal {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Healing::default());
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        MELEE
    }
    fn purpose(&self, b: &BattleController, a: &AbilityRef) -> u8 {
        self.base.purpose(b, a) | 2
    }
    fn is_harmful(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        if self.no_node {
            return;
        }
        let board = Some(&b.ability(a).board);
        let scale = b.fp(board, "heal_scale", 1.);
        let ep = self.ep.then(|| b.fp(board, "ep_heal_ratio", 1.));
        let main = self.node(b, scale);
        let element = ep.map(|ratio| ElementHit {
            kind: None,
            continuous: self.continuous,
            state: b.make_hit(if self.scale_ep {
                merge_scale(scale, ratio)
            } else {
                ratio
            }),
        });
        b.ability_mut(a).own.get_mut::<Healing>().0 =
            Some(HitList::new(scale, None, main, element));
    }
    fn heal_node(&self, b: &BattleController, a: &AbilityRef) -> Option<HitRef> {
        Some(
            b.ability(a)
                .own
                .get::<Healing>()
                .0
                .as_ref()?
                .main
                .state
                .clone(),
        )
    }
    fn scale_shot(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        scale: Fp,
        overwrite: bool,
    ) -> bool {
        let Some(list) = &b.ability(a).own.get::<Healing>().0 else {
            return false;
        };
        let node = self.node(b, list.scale(scale, overwrite));
        b.ability_mut(a)
            .own
            .get_mut::<Healing>()
            .0
            .as_mut()
            .expect("assigned heal")
            .replace(node);
        true
    }
    fn event_actions(
        &self,
        b: &BattleController,
        a: &AbilityRef,
        event: AbilityEvent,
    ) -> Option<ActionList> {
        if event != AbilityEvent::SpellOn {
            return None;
        }
        Some(
            b.ability(a)
                .own
                .get::<Healing>()
                .0
                .as_ref()?
                .actions
                .clone(),
        )
    }
}
#[derive(Debug)]
pub(crate) struct RangedHeal {
    pub base: Heal,
    pub shot: Shot,
}
impl AbilityClass for RangedHeal {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        RANGED
    }
    fn event_actions(
        &self,
        _: &BattleController,
        _: &AbilityRef,
        _: AbilityEvent,
    ) -> Option<ActionList> {
        None
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if event != 0 {
            return None;
        }
        let actions = self.base.event_actions(b, a, AbilityEvent::SpellOn)?;
        b.prepare_shot(a, &actions);
        Some(actions)
    }
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: &Effects,
    ) {
        self.base.cast_on_target(b, a, target, &Effects::default());
        if let Some(id) = target {
            b.launch_ability(a, id, &self.shot);
        }
    }
}
