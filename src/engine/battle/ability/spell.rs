//! Selection and settlement are separate: a passive can settle a single target without casting.
use crate::engine::action::{ActionList, FROM_ABILITY};
use crate::engine::context::Layer;
use crate::engine::{BattleController, BoardRef, BuffEvent, BuffId, Flag, InstanceId, ObjectPtr};
use crate::entity::{
    AbilityEvent, AbilityPtr, AbilityRef, Attachment, Attachments, BuffData, Effects, Family,
    FinishReason, TargetSource,
};
use crate::math::Vec2;
use crate::stage::{GridPosition, SpSource};
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    pub(crate) fn ability_position(&self, id: InstanceId) -> Vec2 {
        let [x, y, _] = self.root_position(id);
        (x, y)
    }
    pub(crate) fn input_target(&self, a: &AbilityRef) -> Option<InstanceId> {
        self.ability(a).cast.input?.lock(self)
    }
    /// UpdateTargets 2693B44: refresh the original point only on the spell-time path.
    pub(crate) fn standard_targets(&mut self, a: &AbilityRef, refresh: bool) -> bool {
        let input = self.input_target(a);
        if refresh {
            if let Some(id) = input {
                self.ability_mut(a).cast.point = self.ability_position(id);
            }
        }
        self.ability_mut(a).cast.targets.clear();
        let point = self.ability(a).cast.point;
        let center = match self.target_source(a) {
            TargetSource::None => return true,
            TargetSource::Owner => self
                .ability(a)
                .owner
                .lock(self)
                .map(|id| self.ability_position(id)),
            TargetSource::Input => input.map(|id| self.ability_position(id)),
            TargetSource::Point => Some(point),
            TargetSource::Grid => {
                Some(GridPosition::from_vector_position(point.0, point.1).center())
            }
        };
        if let (Some(selector), Some(at)) = (self.ability_selector(a), center) {
            if let Some(found) = self.find_targets_at(&selector, at, input) {
                for id in found {
                    let ptr = ObjectPtr::new(self, id);
                    self.ability_mut(a).cast.targets.push(ptr);
                }
            }
        }
        // 26946AC: replace the tail even if the selector had room for another target.
        if self.always_include(a) && input.is_some_and(|id| self.alive(id)) {
            let cast = &mut self.ability_mut(a).cast;
            let ptr = cast.input.expect("the live input has a pointer");
            if !cast.targets.contains(&ptr) {
                cast.targets.pop();
                cast.targets.push(ptr);
            }
        }
        self.allows_no_target(a) || !self.ability(a).cast.targets.is_empty()
    }

    /// OnEvent 268E4E4: run actions under the temporary pair, then tell the behaviours outside it.
    pub(crate) fn ability_event(&mut self, a: &AbilityRef, event: AbilityEvent) {
        if !matches!(event, AbilityEvent::SpellOn | AbilityEvent::AttackFinish) {
            let source = self.ability(a).owner;
            self.within(
                |top| {
                    top.ability = Some(a.clone());
                    top.source = Some(source);
                },
                |b| {
                    if let Some(list) = b.event_actions(a, event) {
                        b.run_ability_actions(a, &list);
                    }
                },
            );
        }
        self.behaviours(a, |b, c, i| c.event(b, a, i, event));
    }
    pub(crate) fn run_ability_actions(&mut self, a: &AbilityRef, list: &ActionList) {
        let board = self.ability(a).board.clone();
        let mut snapshot = self.snapshot();
        self.run_actions(list, Some(&board), FROM_ABILITY, &mut snapshot);
    }
    /// Enemy.CanDoAbilitySpellOn 2B8E14C, also queried by 32CE104 before the spell.
    pub(crate) fn palsy_interrupts(&self, a: &AbilityRef) -> bool {
        let owner = self.ability_owner(a);
        self.is_enemy(owner)
            && !self.ignores_palsy(a)
            && matches!(self.ability(a).family, Family::Attack | Family::Combat)
            && self.unit(owner).has(Flag::Palsy)
    }
    /// 26920D0. A skill cast is not an attack slot.
    pub(crate) fn standard_spell_start(&mut self, a: &AbilityRef) -> bool {
        if !self.owner_can_spell(a) {
            self.finish_cast(a, FinishReason::OwnerDead, false);
            return false;
        }
        if self.palsy_interrupts(a) {
            self.finish_cast(a, FinishReason::Palsy, false);
            return false;
        }
        self.spell(a)
    }
    pub(crate) fn attachments(&self, a: &AbilityRef) -> Attachments {
        let own = self.ability(a);
        own.owner.lock(self)?;
        Some((own.owner, own.family))
    }
    pub(crate) fn ability_effects(&self, a: &AbilityRef) -> Effects {
        Effects {
            buffs: self.active_buffs(a),
            attachments: self.attachments(a),
            actions: self.event_actions(a, AbilityEvent::SpellOn),
        }
    }
    /// ExecuteSpell 269225C: take all three lists once before any SPELL_ON listeners.
    pub(crate) fn standard_spell(&mut self, a: &AbilityRef) -> bool {
        let source = self.ability(a).owner;
        self.within(
            |top| {
                top.ability = Some(a.clone());
                top.source = Some(source);
            },
            |b| {
                let effects = b.ability_effects(a);
                b.ability_event(a, AbilityEvent::SpellOn);
                let main = b.input_target(a);
                b.within(
                    |top| top.main_target = main,
                    |b| b.notify_ability(a, BuffEvent::AbilitySpellOn),
                );
                let any = b.cast_on_targets(a, &effects);
                if b.ability(a).harms && (any || b.allows_no_target(a)) {
                    if b.ability(a).cast.spells == 0 {
                        b.gave_damage_or_heal(a);
                    }
                    b.notify_ability(a, BuffEvent::OutputAtkOrHealEachSpell);
                }
                any || b.no_target(a, &effects)
            },
        )
    }
    pub(crate) fn output_attack_or_heal(&mut self, a: &AbilityRef) {
        self.notify_ability(a, BuffEvent::OutputAtkOrHeal);
        if let Some(owner) = self.ability(a).owner.lock(self) {
            self.gain_sp(owner, SpSource::Attack);
        }
    }
    pub(crate) fn standard_no_target(&mut self, a: &AbilityRef, effects: &Effects) -> bool {
        if !self.allows_no_target(a) {
            self.finish_cast(a, FinishReason::TargetDead, false);
            return false;
        }
        self.within(
            |top| {
                top.target = None;
                top.main_target = None;
            },
            |b| b.apply_on_target(a, None, effects),
        );
        true
    }
    /// DoCastOnTargets 2693824: callbacks may remove the remaining targets or kill the owner.
    pub(crate) fn standard_targets_hit(&mut self, a: &AbilityRef, effects: &Effects) -> bool {
        let mut any = false;
        for i in 0.. {
            let Some(&ptr) = self.ability(a).cast.targets.get(i) else {
                break;
            };
            let Some(target) = ptr.lock(self).filter(|&id| self.alive(id)) else {
                continue;
            };
            any = true;
            self.cast_on_target(a, Some(target), effects);
            if let Some(selector) = self.ability_selector(a) {
                self.selector_cast_on(&selector, target);
            }
            if !self.ability(a).cast.active {
                break;
            }
            if !self.owner_can_spell(a) {
                self.finish_cast(a, FinishReason::OwnerDead, false);
                break;
            }
        }
        any
    }
    /// 2691904: a standalone settlement deliberately has no selector acknowledgement or output SP.
    pub(crate) fn standard_target_hit(
        &mut self,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        let own = self.ability(a);
        self.record(Event::Effect {
            uid: own.owner.cached_uid(),
            class: own.name.into(),
            target: target.map_or(0, |id| self.instance_uid(id)),
        });
        let ptr = target.map(|id| ObjectPtr::new(self, id));
        let input = self.input_target(a);
        self.within(
            |top| {
                top.target = ptr;
                top.main_target = input;
            },
            |b| {
                if let Some(target) = target {
                    let board = b.ability(a).board.clone();
                    b.apply_attachments(
                        effects.attachments,
                        target,
                        b.ability(a).owner.lock(b),
                        &board,
                        Some(&AbilityPtr::new(b, a)),
                    );
                    if b.buffs_apply(a) {
                        for data in effects.buffs.iter() {
                            if data.damage_missable && b.ability(a).missed {
                                continue;
                            }
                            b.give_ability_buff(a, target, data);
                        }
                    }
                }
                b.apply_on_target(a, target, effects);
            },
        );
        self.behaviours(a, |b, c, i| c.cast_on_target(b, a, i, target));
        if let Some(owner) = self.ability(a).owner.lock(self) {
            self.raise(
                BuffEvent::AbilityCastOnTarget,
                owner,
                Layer {
                    target: ptr,
                    ability: Some(a.clone()),
                    ..Layer::default()
                },
            );
        }
    }
    pub(crate) fn apply_effects(
        &mut self,
        a: &AbilityRef,
        _: Option<InstanceId>,
        effects: &Effects,
    ) {
        if let Some(list) = &effects.actions {
            self.run_ability_actions(a, list);
        }
    }
    pub(crate) fn give_ability_buff(
        &mut self,
        a: &AbilityRef,
        target: InstanceId,
        data: &Arc<BuffData>,
    ) -> Option<BuffId> {
        let (own, by) = (self.ability(a), AbilityPtr::new(self, a));
        let (owner, board) = (own.owner.lock(self), own.board.clone());
        self.new_buff_from_boards(target, owner, data, &board, None, Some(&by))
    }
    /// 268CD24: Apply may change the next entry or the count.
    pub(crate) fn apply_attachments(
        &mut self,
        attachments: Attachments,
        target: InstanceId,
        owner: Option<InstanceId>,
        board: &BoardRef,
        ability: Option<&AbilityPtr>,
    ) {
        let Some((host, family)) = attachments else {
            return;
        };
        for index in 0.. {
            let Some(entry) = host
                .lock(self)
                .and_then(|id| self.unit(id).attachment(family, index))
                .cloned()
            else {
                break;
            };
            (entry.apply)(self, &entry.by, target, owner, ability, board);
        }
    }
}

impl Attachment {
    /// 268CAD8: negative skips the draw, one still draws. The attachment supplies the second board.
    pub(crate) fn buffs(
        by: &AbilityRef,
        families: u32,
        probability: f32,
        buffs: Arc<[Arc<BuffData>]>,
        extra: BoardRef,
        check: Option<crate::engine::Validator>,
    ) -> Self {
        Self {
            by: by.clone(),
            families,
            behaviour: None,
            apply: Arc::new(move |b, by, target, owner, ability, board| {
                if let Some(validator) = &check {
                    if !b.validator_takes(validator, by, target, false) {
                        return;
                    }
                }
                if probability >= 0. && !b.dice(probability) {
                    return;
                }
                for data in buffs.iter() {
                    b.new_buff_from_boards(target, owner, data, board, Some(&extra), ability);
                }
            }),
        }
    }
}
