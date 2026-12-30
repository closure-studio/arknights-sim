//! Heal and RangedHeal (303D69C, 303F1A8).
use super::hit::{HitList, merge_scale};
use crate::engine::ability::{AbilityClass, Animated};
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, Scaling};
use crate::engine::{BattleController, Fp, InstanceId, ObjectPtr};
use crate::entity::{
    AbilityEvent, AbilityRef, Assignment, Effects, MELEE, MountKind, ProjectileData, RANGED, States,
};
use crate::parts::node::hit::{ElementHit, Heal as HealNode};
use std::sync::Arc;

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
/// m_healNode and m_elementHealNode, and m_elementHealScale.
#[derive(Clone, Default)]
struct Healing(Option<HitList<HealNode>>, Fp);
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
impl Heal {
    #[cfg(test)]
    pub fn main_node(b: &BattleController, a: &AbilityRef) -> Option<crate::entity::HitRef> {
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
        let ep = ep.map(|ratio| {
            if self.scale_ep {
                merge_scale(scale, ratio)
            } else {
                ratio
            }
        });
        let main = self.node(b, scale);
        let element = ep.map(|scale| ElementHit {
            kind: None,
            continuous: self.continuous,
            state: b.make_hit(scale),
        });
        let list = HitList::new(scale, None, main, element);
        *b.ability_mut(a).own.get_mut() = Healing(Some(list), ep.unwrap_or_default());
    }
    /// ApplyHealScale 303DD74. It counts from the scale that its data gave.
    fn scale_shot(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        scale: Fp,
        how: Scaling,
    ) -> Option<Fp> {
        let list = b.ability(a).own.get::<Healing>().0.as_ref()?;
        let before = list.original;
        let node = self.node(b, list.scale(scale, how.overwrite));
        let own = b.ability_mut(a).own.get_mut::<Healing>();
        own.0.as_mut().expect("assigned heal").replace(node);
        Some(before)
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
/// What a behaviour scales is the node itself, so a projectile in flight sees the change.
impl BattleController {
    /// ApplyHealScale 303DD74
    pub(crate) fn scale_heal(&mut self, a: &AbilityRef, x: Fp, overwrite: bool) {
        if let Some(Healing(Some(list), _)) = self.ability(a).own.find() {
            let (node, scale) = (list.main.state.clone(), list.scale(x, overwrite));
            self.hit_states.get_mut(&node).scale = scale;
        }
    }
    /// ApplyElementHealScale 303DED4
    pub(crate) fn scale_element_heal(&mut self, a: &AbilityRef, x: Fp, overwrite: bool) {
        let from = self.ability(a).own.find().map(|own: &Healing| own.1);
        let from = from.unwrap_or_default();
        self.change_element_heal(a, |_| if overwrite { x } else { merge_scale(from, x) });
    }
    /// ApplyElementHealScaleForElementHealNode 303E854 goes on from what the node has.
    pub(crate) fn scale_element_heal_on(&mut self, a: &AbilityRef, x: Fp) {
        self.change_element_heal(a, |scale| merge_scale(scale, x));
    }
    fn change_element_heal(&mut self, a: &AbilityRef, change: impl FnOnce(Fp) -> Fp) {
        let own = self.ability(a).own.find();
        let list = own.and_then(|own: &Healing| own.0.as_ref());
        if let Some(node) = list.and_then(|list| list.element.clone()) {
            let state = self.hit_states.get_mut(&node.state);
            state.scale = change(state.scale);
        }
    }
}

/// MultiMeleeHeal 303ECFC / 303F080: the first heal is not an additional spell.
#[derive(Debug)]
pub(crate) struct MultiMeleeHeal {
    pub base: Heal,
    pub additional: i32,
    pub delta: f32,
}
impl AbilityClass for MultiMeleeHeal {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn another_spell(&self, _: &mut BattleController, _: &AbilityRef, count: i32) -> bool {
        count <= self.additional
    }
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> crate::engine::Routine {
        crate::engine::wait_for_fixed_seconds(self.delta * b.anim_scale(a))
    }
}

/// ContinuouslyRangedHeal 303D5A0. The repeat shot is selected at cast start, not on impact.
#[derive(Debug)]
pub(crate) struct Continuous {
    pub base: RangedHeal,
    pub scale: f32,
    pub scale_ep: bool,
    pub second: Arc<ProjectileData>,
}
#[derive(Clone, Default)]
struct Streak {
    scale: Fp,
    last: Option<ObjectPtr>,
    shot: Option<Arc<ProjectileData>>,
}
impl AbilityClass for Continuous {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Streak::default());
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let scale = b.fp(
            Some(&b.ability(a).board),
            "heal_continuously_scale",
            self.scale,
        );
        b.ability_mut(a).own.get_mut::<Streak>().scale = scale;
    }
    // 303E2F8: reset the weak target and repeat flag, not the assigned scale.
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        let own = b.ability_mut(a).own.get_mut::<Streak>();
        own.last = None;
        own.shot = None;
    }
    // 303DBDC / 303DAB8: compare locked input targets and mutate the existing nodes.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        let target = b.input_target(a);
        let own = b.ability(a).own.get::<Streak>();
        let repeat = own.last.and_then(|p| p.lock(b)) == target;
        let scale = own.scale;
        let healing = b.ability(a).own.get::<Healing>();
        let hp = healing.0.as_ref().expect("assigned heal").original;
        let ep = healing.1;
        let ptr = target.map(|id| ObjectPtr::new(b, id));
        let own = b.ability_mut(a).own.get_mut::<Streak>();
        own.shot = repeat.then(|| self.second.clone());
        if !repeat {
            own.last = ptr;
        }
        b.scale_heal(a, if repeat { scale } else { hp }, !repeat);
        if self.scale_ep {
            b.scale_element_heal(a, if repeat { scale } else { ep }, !repeat);
        }
        self.base.cast_start(b, a);
    }
}

#[derive(Debug)]
pub(crate) struct RangedHeal {
    pub base: Heal,
    pub shot: Arc<ProjectileData>,
    pub mount: MountKind,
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
        effects: &Effects,
    ) {
        let direct = Effects {
            actions: effects.actions.clone(),
            ..Effects::default()
        };
        self.base.cast_on_target(b, a, target, &direct);
        if let Some(target) = target {
            // 303F290 / 303DF8C: resolve the projectile after the direct actions.
            let shot = b
                .ability(a)
                .own
                .find::<Streak>()
                .and_then(|own| own.shot.clone());
            b.launch(Launch {
                data: shot.as_ref().unwrap_or(&self.shot),
                from: Origin::Ability(a.clone()),
                start: b.aim_at(b.ability_owner(a), self.mount),
                target: b.aim_at(target, MountKind::HIT),
            });
        }
    }
}
