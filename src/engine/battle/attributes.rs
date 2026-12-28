//! What follows a change of what modifies a unit (chapter 12 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use super::modifier::HpSwitches;
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{Arg, BuffId, Fp, InstanceId, UnitEvent};
use crate::entity::{
    Attribute, AttributeModifier, Attributes, Buffs, Flag, Masks, Provider, Range, flags_in,
};

impl BattleController {
    /// Attributes.AddModifier 26FD140 or RemoveModifier 26FEAF8 for the buff `own`. Its flags count first, or no
    /// longer do. It comes into the set of each attribute, or goes from each. Then one attribute after the
    /// other is marked, and Entity.OnAttributeDirty 27C383C follows before the next one is (26FD770-A0,
    /// 26FF128-58): all that a change of the maximum HP brings about, a death or a buff that averts it, still
    /// reads the old value of a later attribute, unless that was dirty before. What hears of the flags comes last (26FE084): one by one those that it gives, the
    /// combinations, and then what it is immune to of both, whether or not any of them holds now. Nobody hears
    /// of an anti. All that follows comes again as a buff that is in no set any more goes (26FF118-58).
    pub(super) fn modify(&mut self, own: BuffId, on: bool) {
        let BuffId { target, uid } = own;
        let unit = self.unit_mut(target);
        let (masks, attributes) = (unit.buffs.masks(uid), unit.buffs.attributes(uid));
        match on {
            true => unit.attributes.flags.add(Provider::Buff(uid), &masks),
            false => unit.attributes.flags.remove(Provider::Buff(uid), &masks),
        }
        for &attribute in &attributes {
            match on {
                true => unit.attributes.add(attribute, uid),
                false => unit.attributes.remove(attribute, uid),
            }
        }
        for attribute in attributes {
            self.mark_attribute(target, attribute, Some(own));
        }
        self.masks_changed(target, &masks);
        self.show_buff(own);
    }

    fn masks_changed(&mut self, target: InstanceId, masks: &Masks) {
        for (flags, combos) in [
            (masks.flags, masks.combos),
            (masks.immunes, masks.combo_immunes),
        ] {
            for flag in flags_in(flags) {
                self.flag_changed(target, flag);
            }
            for _ in 0..combos.count_ones() {
                self.raise(BuffEvent::AbnormalFlagDirty, target, Layer::default());
                // 27C3F1C runs before the checker (3097F48), not via a synthetic flag.
                self.emit(UnitEvent::AbnormalComboDirty, target, Arg::Nothing);
            }
        }
    }

    /// The modifier `by`, which only gives these `flags`, comes or goes.
    pub(crate) fn give_flags(&mut self, id: InstanceId, by: Provider, flags: &[Flag], on: bool) {
        let masks = Masks {
            flags: flags.iter().fold(0, |mask, flag| mask | flag.bit()),
            ..Masks::default()
        };
        self.give_masks(id, by, &masks, on);
    }
    /// The same for one that also keeps flags away, of which it is heard after those that it gives.
    pub(super) fn give_masks(&mut self, id: InstanceId, by: Provider, masks: &Masks, on: bool) {
        let own = &mut self.unit_mut(id).attributes.flags;
        if own.holds(by) == on {
            return;
        }
        match on {
            true => own.add(by, masks),
            false => own.remove(by, masks),
        }
        self.masks_changed(id, masks);
    }

    /// BasicSkill.set_registeredAsModifier 2A56300, of a skill that stops the SP of its operator (2A53A68).
    pub(super) fn stop_sp(&mut self, id: InstanceId, on: bool) {
        self.give_flags(id, Provider::Skill, &[Flag::SpRecoverStopped], on);
    }

    /// Entity._OnAbnormalFlagDirty 27C3D4C. The state machine asks for the flag by itself.
    fn flag_changed(&mut self, id: InstanceId, flag: Flag) {
        self.unit_mut(id).attributes.flags.rank(flag);
        self.emit(UnitEvent::AbnormalFlagDirty, id, Arg::Flag(flag));
        self.raise(BuffEvent::AbnormalFlagDirty, id, Layer::default());
        // GroundBoundController.OnAbnormalFlagDirty 2BB02A4, which hears of it last.
        if self.is_enemy(id) {
            self.bind_to_ground(id, flag);
        }
    }

    /// Attributes.MarkAttributesDirty 2700FB0 for all that the buff `own` modifies, after its stack has
    /// changed (27422A0-D4).
    pub(super) fn remodify(&mut self, own: BuffId) {
        let unit = self.unit_mut(own.target);
        let attributes = unit.buffs.attributes(own.uid);
        for &attribute in &attributes {
            unit.attributes.mark(attribute);
        }
        for attribute in attributes {
            // 2701064.
            let old = self.unit(own.target).attributes.cached(attribute);
            self.attribute_changed(own.target, attribute, old, None);
        }
    }

    /// Attributes.MarkAttributeDirty 26FCB8C. `by` is the buff that brings the change.
    fn mark_attribute(&mut self, id: InstanceId, attribute: Attribute, by: Option<BuffId>) {
        let attributes = &mut self.unit_mut(id).attributes;
        attributes.mark(attribute);
        let old = attributes.cached(attribute);
        self.attribute_changed(id, attribute, old, by);
    }

    pub(crate) fn common_attribute_changed(
        &mut self,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
        by: Option<BuffId>,
    ) {
        match attribute {
            Attribute::MaxHp => {
                // 27C3B28-78.
                let unit = self.unit(id);
                let hp = unit.hp / old * unit.max_hp();
                // The row of a buff that has just come follows that of the HP, but comes before a death, as
                // the row of its end needs it.
                self.set_hp(id, hp, HpSwitches::default(), &mut |battle, before| {
                    battle.record_recovery(id, before);
                    if battle.unit(id).hp == Fp::from(0) {
                        by.into_iter().for_each(|by| battle.show_buff(by));
                    }
                });
            }
            Attribute::MaxEp => {
                // The old one is without what the level of an enemy adds (27C3978).
                let new = self.max_ep(id);
                self.unit_mut(id).ep.rescale(old, new);
            }
            Attribute::SpRecovery | Attribute::SpRecoverRatio => {
                // What is due at the old rate comes first (27C66E0).
                self.recover_sp(id, Fp::from(0));
                let unit = self.unit_mut(id);
                let period = unit.sp_period();
                unit.sp.retime(period);
            }
            _ => {}
        }
        if let Attribute::MaxHp | Attribute::HpRecovery | Attribute::HpRecoveryByMaxHp = attribute {
            // What is due at the old rate comes first (27C3B7C-C38).
            self.recover_hp(id, Fp::from(0));
        }
        if let Attribute::MaxEp | Attribute::EpRecovery = attribute {
            self.recover_ep(id, Fp::from(0));
        }
        if attribute == Attribute::RangeForwardExtend {
            let extend = self.unit(id).get(attribute);
            self.extend_ranges(id, extend);
        }
        self.unit_mut(id).react(attribute);
        match attribute {
            Attribute::AttackSpeed | Attribute::BaseAttackTime => self.push_attack_time(id),
            Attribute::SlowDown => self.push_slow_down(id),
            _ => {}
        }
    }

    /// OverrideDataRange 26FCC70, or ClearDataRangeOverride 26FCE20 without a `range`. An override without
    /// either end does nothing (26FCDFC). To `refresh` is to read the value.
    pub(crate) fn override_range(
        &mut self,
        id: InstanceId,
        own: Attribute,
        range: Option<Range>,
        refresh: bool,
    ) {
        if range == Some((None, None)) {
            return;
        }
        let range = range.unwrap_or_default();
        self.unit_mut(id).attributes.set_range(own, range);
        self.mark_attribute(id, own, None);
        if refresh {
            self.unit(id).get(own);
        }
    }

    /// Attributes.OverwriteRawData 26FCA94, whatever the raw value was before. To `refresh` is to read the
    /// value.
    pub(crate) fn overwrite_raw(
        &mut self,
        id: InstanceId,
        own: Attribute,
        value: Fp,
        refresh: bool,
    ) {
        self.unit_mut(id).attributes.raw.set(own, value);
        self.mark_attribute(id, own, None);
        if refresh {
            self.unit(id).get(own);
        }
    }

    /// Buff.TryUpdateAttributeModifier 274327C, with AddModifierToSingleAttribute 26FFB24 for one that acts.
    pub(crate) fn set_modifier(&mut self, buff: BuffId, new: AttributeModifier) {
        self.update_terms(buff, new.attribute, |terms| {
            *terms.of(new.operation) = new.value
        });
    }

    pub(crate) fn update_terms(
        &mut self,
        buff: BuffId,
        attr: Attribute,
        update: impl FnOnce(&mut crate::entity::Terms),
    ) {
        let unit = self.unit_mut(buff.target);
        if unit.buffs.update_terms(buff.uid, attr, update) {
            unit.attributes.add(attr, buff.uid);
            self.mark_attribute(buff.target, attr, None);
        }
    }

    /// [`Buffs::reload`] for the `buffs` of the unit `id`, which has these attributes.
    pub(super) fn reload(
        &self,
        buffs: &mut Buffs,
        uid: u32,
        (id, own): (InstanceId, &Attributes),
    ) -> bool {
        let source = buffs.source(uid).and_then(|source| source.lock(self));
        let board = self.board(buffs.board(uid));
        let reloaded = buffs.reload(uid, board, |buffs, attribute| {
            let source = source?;
            if source == id {
                return Some(own.get(attribute, buffs));
            }
            Some(self.any_unit(source)?.get(attribute))
        });
        if reloaded {
            self.take_snapshot(buffs, uid, (id, own));
        }
        reloaded
    }

    /// Buff.TakeSnapshotToBuffAttribute 274A1BC for one of the `buffs` of the unit `id`, which has these
    /// attributes. Every load of its modifiers ends with it (274070C).
    pub(super) fn take_snapshot(
        &self,
        buffs: &mut Buffs,
        uid: u32,
        (id, own): (InstanceId, &Attributes),
    ) {
        let source = buffs.source(uid).and_then(|source| source.lock(self));
        let saved = if source == Some(id) {
            own.take_snapshot(buffs)
        } else if let Some(source) = source.and_then(|source| self.any_unit(source)) {
            source.attributes.take_snapshot(&source.buffs)
        } else {
            return;
        };
        buffs.save_attributes(uid, saved);
    }
}
