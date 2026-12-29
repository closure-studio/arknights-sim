//! The triggers of a battle (chapter 21 of P5_BATTLE_FRAMEWORK.md): whether an ability can act now, and on whom.
use super::super::BattleController;
use super::selector::SelectorRef;
use crate::engine::heap::Handle;
use crate::engine::{Flag, Fp, FrameTicker, InstanceId, ObjectPtr};
use crate::entity::{SelectorId, Targeting, TriggerId};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) type TriggerRef = Handle<Trigger>;

/// A trigger as the prefab has it.
#[derive(Clone, Debug)]
pub(crate) struct TriggerData {
    pub class: Arc<dyn TriggerClass>,
    /// The selector beside it (2B49758), or the one that it names (2B45BA8).
    pub selector: Option<SelectorId>,
    /// `_triggers` of a group.
    pub children: Vec<TriggerId>,
}

/// A trigger in a battle.
#[derive(Clone)]
pub(crate) struct Trigger {
    pub own: crate::entity::States,
    pub class: Arc<dyn TriggerClass>,
    pub owner: ObjectPtr,
    pub selector: Option<SelectorRef>,
    pub children: Vec<TriggerRef>,
    /// m_lastTarget.
    pub last: Option<ObjectPtr>,
    /// m_findTargetTicker.
    pub ticker: FrameTicker,
}

/// The class of a trigger. `crate::parts::target::trigger` has them.
pub(crate) trait TriggerClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// How many frames there are from one search to the next. One that does not search has none.
    fn contains(&self, b: &BattleController, t: &Trigger, point: crate::math::Vec2) -> bool {
        t.selector
            .as_ref()
            .is_some_and(|s| b.selector_contains(s, point, false))
    }
    fn period(&self) -> u32 {
        0
    }
    /// Whether its selector finds tiles instead of units.
    fn finds_tiles(&self) -> bool {
        false
    }
    /// Whether a new forward extension reaches its selector, which also asks its `validates`.
    fn extends(&self) -> bool {
        false
    }
    /// target (slot 8), which can have died since.
    fn target(&self, battle: &BattleController, own: &Trigger) -> Option<InstanceId> {
        own.last?.lock(battle)
    }
    /// isReadyToTrig (slot 9, 2B456C4) queries the previous search without advancing the ticker.
    fn ready(&self, battle: &BattleController, own: &Trigger) -> bool {
        self.target(battle, own).is_some()
    }
    /// Search (slot 13). Whether it says yes and whether it has a target are not the same.
    fn search(&self, battle: &mut BattleController, own: &TriggerRef, force: bool) -> bool;
    /// Reset (slot 12) binds the selector without assigning its board.
    fn reset(&self, battle: &mut BattleController, own: &TriggerRef, ability: &Targeting) {
        if let Some(selector) = battle.trigger(own).selector.clone() {
            // 2B47FB0 gives its Validator, that of a TileTrigger none (2B4AF84).
            let extra = self.extends().then(|| own.clone());
            battle.bind_selector(&selector, ability, extra);
        }
    }
    /// RangedSelectorTrigger.Validator can waive the trigger's extra visibility check (2B49568).
    fn ignores_free(&self) -> bool {
        false
    }
    /// SelectorTrigger.Validator 2B49858 (slot 16): what it adds to the check of its selector.
    fn validates(
        &self,
        battle: &BattleController,
        _: &Trigger,
        owner: InstanceId,
        id: InstanceId,
    ) -> bool {
        !battle.is_hidden_to(owner, id) && !battle.is_camouflaged_to(battle.unit(owner).side, id)
    }
}

impl BattleController {
    pub(crate) fn trigger(&self, trigger: &TriggerRef) -> &Trigger {
        self.triggers.get(trigger)
    }
    pub(crate) fn trigger_mut(&mut self, trigger: &TriggerRef) -> &mut Trigger {
        self.triggers.get_mut(trigger)
    }

    pub(super) fn make_trigger(
        &mut self,
        class: Arc<dyn TriggerClass>,
        selector: Option<SelectorRef>,
        children: Vec<TriggerRef>,
        owner: ObjectPtr,
    ) -> TriggerRef {
        let ticker = FrameTicker::new(class.period());
        self.triggers.insert(Trigger {
            own: Default::default(),
            class,
            owner,
            selector,
            children,
            last: None,
            ticker,
        })
    }

    /// SelectorTrigger.SetData 2B4A280 and GroupTrigger.SetData 2B46128.
    fn read_trigger_board(&mut self, trigger: &TriggerRef, board: &crate::engine::Blackboard) {
        if let Some(selector) = self.trigger(trigger).selector.clone() {
            self.read_selector_board(&selector, board);
        }
        for child in self.trigger(trigger).children.clone() {
            self.read_trigger_board(&child, board);
        }
    }
    /// SetData and then Reset for an ability of its unit.
    pub(crate) fn reset_trigger(&mut self, trigger: &TriggerRef, ability: &Targeting) {
        self.read_trigger_board(trigger, &ability.board);
        self.bind_trigger(trigger, ability);
    }
    /// Reset alone (2B47FB0). It can search at once.
    pub(crate) fn bind_trigger(&mut self, trigger: &TriggerRef, ability: &Targeting) {
        let own = self.trigger_mut(trigger);
        let class = Arc::clone(&own.class);
        own.own = Default::default();
        (own.last, own.ticker) = (None, FrameTicker::new(class.period()));
        class.reset(self, trigger, ability);
    }

    pub(crate) fn search_trigger(&mut self, trigger: &TriggerRef, force: bool) -> bool {
        let class = Arc::clone(&self.trigger(trigger).class);
        class.search(self, trigger, force)
    }
    pub(crate) fn trigger_contains(&self, t: &TriggerRef, point: crate::math::Vec2) -> bool {
        let own = self.trigger(t);
        own.class.contains(self, own, point)
    }
    pub(crate) fn attack_contains(
        &self,
        id: InstanceId,
        at: crate::math::Vec2,
        origin: bool,
    ) -> bool {
        let u = self.unit(id);
        let Some(mode) = u.combat.modes.get(u.mode) else {
            return false;
        };
        let inside =
            |i: crate::entity::SelectorId| self.selector_contains(&u.selectors[i.0], at, origin);
        if mode.extra_display.iter().copied().any(inside) {
            return true;
        }
        if let Some(key) = mode.display {
            return inside(key);
        }
        if origin {
            return self
                .mode_selector(id)
                .is_some_and(|s| self.selector_contains(&s, at, true));
        }
        if let Some(trigger) = &u.modes[u.mode].trigger {
            return self.trigger_contains(trigger, at);
        }
        // 2B5BD68: only the character's range can fall back to its skill, not attackRangeTiles.
        if !self.is_character(id) || !self.has_skill(id) {
            return false;
        }
        let skill = self.skill(id);
        if skill.state.hide_range {
            return false;
        }
        // 2A62300 / 2A55B90: an explicit display precedes the range ID gate and trigger.
        if let Some(display) = skill.display.filter(|_| !skill.fields.use_base_range) {
            return self.point_in_range(&u.ranges[display.0], at, false);
        }
        if !skill.fields.force_show_range && skill.ranges.skill.as_deref().is_none_or(str::is_empty)
        {
            return false;
        }
        if let Some(trigger) = skill.trigger.filter(|_| !skill.fields.use_base_range) {
            return self.trigger_contains(&u.triggers[trigger.0], at);
        }
        if let Some(selector) = self.ability_selector(&self.main_skill(id)) {
            return self.selector_contains(&selector, at, false);
        }
        let index = usize::try_from(skill.ranges.index).unwrap_or(u.default_mode);
        if !self.usable_mode(id, index) {
            return false;
        }
        if let Some(key) = u.combat.modes.get(index).and_then(|mode| mode.display) {
            return inside(key);
        }
        u.modes
            .get(index)
            .and_then(|m| m.trigger.as_ref())
            .is_some_and(|t| self.trigger_contains(t, at))
    }

    pub(crate) fn trigger_target(&self, trigger: &TriggerRef) -> Option<InstanceId> {
        let own = self.trigger(trigger);
        own.class.target(self, own)
    }

    /// OnAbilityExtendUpdated (slot 15): only a SelectorTrigger does anything (2B4A338).
    pub(super) fn extend_trigger(&mut self, trigger: &TriggerRef, extend: Fp) {
        let own = self.trigger(trigger);
        if let Some(selector) = own.selector.clone().filter(|_| own.class.extends()) {
            self.extend_selector(&selector, extend);
        }
    }

    /// Whether a search can begin (2B47110-34). One that is due starts the next period first, whatever it
    /// finds, and one that is forced before that leaves it.
    pub(crate) fn begin_search(&mut self, trigger: &TriggerRef, force: bool) -> bool {
        let frame = self.fixed_frame_cnt();
        self.trigger_mut(trigger).ticker.due(frame) || force
    }

    /// SelectorTrigger._IsHiddenToOwner 2B495CC, by the sides that they have now.
    fn is_hidden_to(&self, owner: InstanceId, id: InstanceId) -> bool {
        let unit = self.unit(id);
        let hides = unit.has(Flag::Hidden);
        if self.unit(owner).side == unit.side {
            // isHiddenToAlly 27B5858.
            return hides || unit.has(Flag::Invincible) && !unit.has(Flag::Doze);
        }
        // Unit.isHidden 2BC4350: never in close combat (isInCombat 2B7BBE8, 2B5AB7C).
        (hides || unit.has(Flag::Invincible)) && !self.in_combat(id)
    }

    /// Unit.isInCombat 2BC43D0 and that of an enemy, which also has a blocker (2B7BBE8).
    pub(crate) fn in_combat(&self, id: InstanceId) -> bool {
        self.is_enemy(id) && self.blocker(id).is_some() || !self.unit(id).block.list.is_empty()
    }
}
