//! The list is immutable. Its nodes share only their own two mutable values with in-flight shots.
use crate::engine::ability::{AbilityClass, Animated};
use crate::engine::action::{ActionList, ActionNode};
use crate::engine::projectile::Scaling;
use crate::engine::{BattleController, Fp, InstanceId, Modifier};
use crate::entity::{
    AbilityRef, Assignment, Attribute, BUFF_ATTACK, DamageType, Element, FinishReason, HitRef,
    States,
};
use crate::parts::node::flow::Pass::AlwaysNext;
use crate::parts::node::hit::{Damage, DamageKind, ElementHit};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub(crate) struct HitState {
    pub scale: Fp,
    pub cached: Fp,
    /// SetSharedFlag, for whom the hit is.
    pub flags: u32,
    pub side: Option<crate::entity::BattleSide>,
    /// The custom key of its modifier, which NewDamageNode of its class gives (304B22C).
    pub key: Option<&'static str>,
}
impl HitState {
    /// ApplyDamage.ctor 322426C; zero is a possible attack.
    fn new(scale: Fp) -> Self {
        Self {
            scale,
            cached: Fp::from(-1),
            flags: 0,
            side: None,
            key: None,
        }
    }
    pub(crate) fn attack(&self, current: Option<Fp>) -> Option<Fp> {
        current.or_else(|| (self.cached != Fp::from(-1)).then_some(self.cached))
    }
}
/// BattleUtil.MergeScale 2BF7F8C.
pub(crate) fn merge_scale(base: Fp, factor: Fp) -> Fp {
    (base * factor).max(Fp::from(0))
}

#[derive(Clone)]
pub(crate) struct HitList<T> {
    pub original: Fp,
    pub extra: Option<Damage>,
    pub main: T,
    pub element: Option<ElementHit>,
    pub actions: ActionList,
}
impl<T: ActionNode + Clone + 'static> HitList<T> {
    pub fn new(original: Fp, extra: Option<Damage>, main: T, element: Option<ElementHit>) -> Self {
        let mut list: Vec<Box<dyn ActionNode>> = Vec::new();
        if let Some(node) = &extra {
            list.push(Box::new(node.clone()));
            list.push(Box::new(AlwaysNext));
        }
        list.push(Box::new(main.clone()));
        if let Some(node) = &element {
            list.push(Box::new(AlwaysNext));
            list.push(Box::new(node.clone()));
        }
        Self {
            original,
            extra,
            main,
            element,
            actions: ActionList::new(list),
        }
    }
    /// 30181C8: neither the initial scale nor the other nodes change when replacing the main hit.
    pub fn replace(&mut self, main: T) {
        *self = Self::new(
            self.original,
            self.extra.clone(),
            main,
            self.element.clone(),
        );
    }
    /// m_damageNode, the very object in the list.
    fn main_node(&self) -> Arc<dyn ActionNode> {
        self.actions
            .shared(if self.extra.is_some() { 2 } else { 0 })
    }
    pub fn scale(&self, x: Fp, overwrite: bool) -> Fp {
        if overwrite {
            x
        } else {
            merge_scale(self.original, x)
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct BasicAttack<D = DamageType> {
    pub base: Animated,
    pub kind: D,
    pub extra: Option<DamageType>,
    pub scale: Fp,
    pub key: String,
    pub attack: u8,
    pub dynamic: bool,
    pub deliver: bool,
    pub element: Option<Element>,
    pub ratio: f32,
}
/// What CreateDamageNode of its class marks its hits with.
#[derive(Clone)]
pub(super) struct Marks(pub u32);
/// The custom modifier key that NewDamageNode of its class gives to its hits.
#[derive(Clone)]
pub(super) struct ModifierKey(pub &'static str);
/// The assigned list and its original epDamageRatio, independent of the last chain jump.
#[derive(Clone, Default)]
pub(in crate::parts) struct BasicState(Option<HitList<Damage>>, Fp);

/// AbstractBasicAttack.atkScale 3017FB4, not the current damage node's scale (30181C8).
pub(in crate::parts) fn original_scale(b: &BattleController, a: &AbilityRef) -> Option<Fp> {
    Some(b.ability(a).own.find::<BasicState>()?.0.as_ref()?.original)
}

impl<D: DamageKind> BasicAttack<D> {
    fn hits(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        scale: Fp,
        ep: Fp,
        flags: u32,
    ) -> HitList<Damage> {
        let extra = self
            .extra
            .map(|kind| b.new_damage_node(a, Some(kind), scale, flags));
        // 30191D4: the main node exists even for NONE.
        let main = b.new_damage_node(a, self.kind.into(), scale, flags);
        let element = self
            .element
            .filter(|_| ep > Fp::from(0))
            .map(|kind| ElementHit {
                state: b.make_hit(ep),
                kind: Some(kind),
                continuous: false,
            });
        HitList::new(scale, extra, main, element)
    }
    /// 301AF34: a second list with its own scale, for the targets that are not the main one.
    pub(super) fn splash(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        scale: Fp,
        flags: u32,
    ) -> ActionList {
        let BasicState(list, ep) = b.ability(a).own.get::<BasicState>();
        let (original, ep) = (list.as_ref().expect("assigned attack").original, *ep);
        self.hits(b, a, merge_scale(scale, original), ep, flags)
            .actions
    }
}

impl<D: DamageKind> AbilityClass for BasicAttack<D> {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(BasicState::default());
    }
    fn attack_type(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        self.attack
    }
    fn dynamic_type(&self, _: &BattleController, _: &AbilityRef) -> bool {
        self.dynamic
    }
    fn purpose(&self, b: &BattleController, a: &AbilityRef) -> u8 {
        self.base.purpose(b, a) | crate::engine::OptionsData::DAMAGE
    }
    fn is_harmful(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, id, data);
        let board = Some(&b.ability(a).board);
        let scale = merge_scale(self.scale, b.fp(board, &self.key, 1.));
        let ep = b.fp(board, "ep_damage_ratio", self.ratio).max(Fp::from(0));
        let marks = b.ability(a).own.find::<Marks>().map_or(0, |marks| marks.0);
        let list = self.hits(b, a, scale, ep, marks);
        *b.ability_mut(a).own.get_mut() = BasicState(Some(list), ep);
    }
    fn damage_node(&self, b: &BattleController, a: &AbilityRef) -> Option<HitRef> {
        let list = b.ability(a).own.get::<BasicState>().0.as_ref()?;
        list.main.damage_hit().cloned()
    }
    /// 30194E0: one draw before any start callbacks, shared by every target and segment.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        let unit = b.unit(b.ability_owner(a));
        let rate = match self.kind.into() {
            Some(DamageType::Physical) => unit.get(Attribute::HitratePhysical),
            Some(DamageType::Arts) => unit.get(Attribute::HitrateMagical),
            _ => Fp::from(1),
        };
        b.ability_mut(a).missed = rate < Fp::from(1) && !b.dice(rate.as_float());
        self.base.cast_start(b, a);
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        b.ability_mut(a).missed = false;
        self.base.cast_end(b, a, reason);
    }
    /// ApplyAtkScale 30181C8.
    fn scale_shot(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        x: Fp,
        how: Scaling,
    ) -> Option<Fp> {
        let BasicState(list, ratio) = b.ability(a).own.get::<BasicState>();
        let list = list.as_ref()?;
        let (before, kind) = (list.original, list.main.kind);
        let scale = list.scale(x, how.overwrite);
        // 3018424: replace the element node too, leaving in-flight lists and their caches alone.
        let element = list
            .element
            .as_ref()
            .filter(|_| how.element)
            .map(|hit| (*ratio * x, hit.state.clone()));
        b.replace_damage(a, kind, scale, self.deliver, element);
        Some(before)
    }
}
/// Direct serialized lists own distinct nodes; their shots share the same bindings (29E68C0, 268BFF8).
#[derive(Clone, Default)]
struct SharedHits(Vec<(Arc<dyn ActionNode>, ActionList)>);

impl ActionList {
    /// Bind one cache per serialized hit. Binding does not itself preprocess a shot (29E65BC).
    pub(in crate::parts) fn bind_hits(&self, b: &mut BattleController) -> Self {
        let mut bound = self.clone();
        for (i, node) in self.nodes().enumerate() {
            // An earlier $id may already have rebound this $ref (92EEE34).
            if !Arc::ptr_eq(&bound.shared(i), &self.shared(i)) {
                continue;
            }
            if let Some(hit) = node.bind_hit(b, &mut None) {
                bound = bound.with(&self.shared(i), hit);
            }
        }
        bound
    }
}

impl BattleController {
    pub(in crate::parts) fn bind_shared_hits(
        &mut self,
        a: &AbilityRef,
        list: &ActionList,
    ) -> ActionList {
        if list.is_empty() {
            return list.clone();
        }
        let first = list.shared(0);
        if let Some(hits) = self.ability(a).own.find::<SharedHits>() {
            if let Some((_, bound)) = hits.0.iter().find(|(key, _)| Arc::ptr_eq(key, &first)) {
                return bound.clone();
            }
        }
        let bound = list.bind_hits(self);
        let own = &mut self.ability_mut(a).own;
        if own.find::<SharedHits>().is_none() {
            own.add(SharedHits::default());
        }
        own.get_mut::<SharedHits>().0.push((first, bound.clone()));
        bound
    }
    pub(crate) fn make_hit(&mut self, scale: Fp) -> HitRef {
        self.hit_states.insert(HitState::new(scale))
    }
    pub(crate) fn hit_state(&self, h: &HitRef) -> HitState {
        *self.hit_states.get(h)
    }
    /// Without a source there is no attack any more (3222AE4).
    pub(crate) fn cache_attack(&mut self, h: &HitRef, source: Option<InstanceId>) {
        let attack = source.map_or(Fp::from(-1), |id| self.unit(id).atk());
        let side = source.map(|id| self.unit(id).side);
        let state = self.hit_states.get_mut(h);
        state.cached = attack;
        state.side = side;
    }
    fn inherit_hit_cache(&mut self, to: &HitRef, from: &HitRef) {
        let previous = self.hit_state(from);
        let state = self.hit_states.get_mut(to);
        state.cached = previous.cached;
        state.side = previous.side;
    }
    pub(crate) fn preprocess_actions(&mut self, list: &ActionList, source: Option<InstanceId>) {
        for node in list.nodes() {
            node.prepare_shot(self, source);
        }
    }
    fn new_damage_node(
        &mut self,
        a: &AbilityRef,
        kind: Option<DamageType>,
        scale: Fp,
        flags: u32,
    ) -> Damage {
        let state = self.make_hit(scale);
        let key = self.ability(a).own.find::<ModifierKey>().map(|key| key.0);
        let own = self.hit_states.get_mut(&state);
        (own.flags, own.key) = (flags, key);
        Damage {
            kind,
            state,
            cached: self.cached_damage(a),
            way: self.apply_way(a),
            attack: self.attack_type(a),
            dynamic: self.dynamic_type(a),
        }
    }
    pub(super) fn replace_basic_actions(&mut self, a: &AbilityRef, actions: ActionList) {
        let state = self.ability_mut(a).own.get_mut::<BasicState>();
        state.0.as_mut().expect("assigned attack").actions = actions;
    }
    pub(crate) fn basic_actions(&self, a: &AbilityRef) -> Option<ActionList> {
        Some(
            self.ability(a)
                .own
                .get::<BasicState>()
                .0
                .as_ref()?
                .actions
                .clone(),
        )
    }
    /// 29D2CF8 / 29D2DF4: only melee keeps the replacement in the list.
    pub(super) fn install_split_hit(
        &mut self,
        a: &AbilityRef,
        node: Option<Arc<dyn ActionNode>>,
    ) -> Damage {
        let list = self
            .ability_mut(a)
            .own
            .get_mut::<BasicState>()
            .0
            .as_mut()
            .expect("assigned attack");
        if let Some(node) = node {
            list.actions = list.actions.with(&list.main_node(), node);
        }
        list.main.clone()
    }
    /// CreateAndReplaceDamageNode 3018578: the list of a projectile with a hit of its own scale in the place of
    /// that of the ability.
    pub(crate) fn split_shot(
        &mut self,
        a: &AbilityRef,
        list: &ActionList,
        scale: Fp,
    ) -> ActionList {
        let Some(own) = &self.ability(a).own.get::<BasicState>().0 else {
            return list.clone();
        };
        let (kind, old) = (own.main.kind, own.main_node());
        let flags = self.hit_state(&own.main.state).flags;
        let node = self.new_damage_node(a, kind, scale, flags);
        let owner = self.ability(a).owner.lock(self);
        node.prepare_shot(self, owner);
        list.with(&old, Arc::new(node))
    }
    fn replace_damage(
        &mut self,
        a: &AbilityRef,
        kind: Option<DamageType>,
        scale: Fp,
        deliver: bool,
        element: Option<(Fp, HitRef)>,
    ) {
        let list = &self.ability(a).own.get::<BasicState>().0;
        let old = list.as_ref().expect("assigned attack").main.state.clone();
        let flags = self.hit_state(&old).flags;
        let node = self.new_damage_node(a, kind, scale, flags);
        let ep = element.map(|(scale, previous)| {
            let state = self.make_hit(scale);
            if deliver {
                self.inherit_hit_cache(&state, &previous);
            }
            state
        });
        if deliver {
            self.inherit_hit_cache(&node.state, &old);
        }
        let list = self
            .ability_mut(a)
            .own
            .get_mut::<BasicState>()
            .0
            .as_mut()
            .expect("assigned attack");
        if let Some(state) = ep {
            list.element.as_mut().unwrap().state = state;
        }
        list.replace(node);
    }
    /// 3018424 / 3018570: the original ratio is shared, not the previous product.
    pub(in crate::parts) fn set_element_scale(&mut self, a: &AbilityRef, factor: Fp) -> bool {
        let Some(BasicState(list, ratio)) = self.ability(a).own.find::<BasicState>() else {
            return false;
        };
        if let Some(hit) = list.as_ref().and_then(|list| list.element.as_ref()) {
            let state = hit.state.clone();
            self.hit_states.get_mut(&state).scale = *ratio * factor;
        }
        true
    }
    /// 3018330, of an AbstractBasicAttack.
    pub(crate) fn change_damage_kind(&mut self, a: &AbilityRef, kind: DamageType) {
        if self.damage_node(a).is_none() {
            return;
        }
        let Some(BasicState(Some(list), _)) = self.ability(a).own.find::<BasicState>() else {
            return;
        };
        if list.main.kind != Some(kind) {
            self.replace_damage(a, Some(kind), list.original, false, None);
        }
    }
    // 3022E4C, 302304C: merge or restore both ApplyDamage nodes, not the element node.
    pub(super) fn charge_scale(&mut self, a: &AbilityRef, parent: Option<Fp>) {
        let Some(list) = &self.ability(a).own.get::<BasicState>().0 else {
            return;
        };
        let scale = parent.map_or(list.original, |p| merge_scale(p, list.original));
        let main = list.main.state.clone();
        let extra = list.extra.as_ref().map(|node| node.state.clone());
        self.hit_states.get_mut(&main).scale = scale;
        if let Some(extra) = extra {
            self.hit_states.get_mut(&extra).scale = scale;
        }
    }
    pub(crate) fn scale_attack(&mut self, a: &AbilityRef, x: Fp, overwrite: bool) {
        if let Some(list) = &self.ability(a).own.get::<BasicState>().0 {
            let scale = list.scale(x, overwrite);
            let node = list.main.state.clone();
            self.hit_states.get_mut(&node).scale = scale;
        }
    }
    /// 27C431C: a projectile carries its own roll even after its ability has finished.
    pub(crate) fn missed_attack(&self, hit: &Modifier, force: bool) -> bool {
        if force || hit.attack_type == BUFF_ATTACK || hit.source(self).is_none() {
            return false;
        }
        let snapshot = self.snapshot();
        if let Some(shot) = snapshot.projectile {
            return self.shot(shot).missed;
        }
        snapshot.ability.is_some_and(|a| self.ability(&a).missed)
    }
}
