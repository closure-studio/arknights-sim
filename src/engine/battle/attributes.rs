//! What follows a change of what modifies a unit (chapter 12 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{BuffId, Fp, InstanceId, UnitEvent};
use crate::entity::{
    Attribute, AttributeModifier, Attributes, Buffs, Character, Flag, Masks, Provider, Range,
    flags_in,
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
        for (flags, combos) in [
            (masks.flags, masks.combos),
            (masks.immunes, masks.combo_immunes),
        ] {
            for flag in flags_in(flags) {
                self.flag_changed(target, flag);
            }
            for _ in 0..combos.count_ones() {
                self.combo_changed(target);
            }
        }
        self.show_buff(own);
    }

    /// The modifier `by`, which only gives a `flag`, comes or goes.
    pub(super) fn give_flag(&mut self, id: InstanceId, by: Provider, flag: Flag, on: bool) {
        let flags = &mut self.unit_mut(id).attributes.flags;
        if flags.holds(by) == on {
            return;
        }
        let masks = Masks {
            flags: flag.bit(),
            ..Masks::default()
        };
        match on {
            true => flags.add(by, &masks),
            false => flags.remove(by, &masks),
        }
        self.flag_changed(id, flag);
    }

    /// The modifier of UnbalanceState (2B97550).
    pub(super) fn unbalance(&mut self, id: InstanceId, on: bool) {
        self.give_flag(id, Provider::Unbalance, Flag::BlockFree, on);
    }

    /// BasicSkill.set_registeredAsModifier 2A56300, of a skill that stops the SP of its operator (2A53A68).
    pub(super) fn stop_sp(&mut self, id: InstanceId, on: bool) {
        self.give_flag(id, Provider::Skill, Flag::SpRecoverStopped, on);
    }

    /// Entity._OnAbnormalFlagDirty 27C3D4C. The state machine asks for the flag by itself.
    fn flag_changed(&mut self, id: InstanceId, flag: Flag) {
        self.unit_mut(id).attributes.flags.rank(flag);
        self.emit(UnitEvent::AbnormalFlagDirty, id, Layer::default());
        self.combo_changed(id);
    }

    /// Entity._OnAbnormalComboDirty 27C3F1C.
    fn combo_changed(&mut self, id: InstanceId) {
        self.raise(BuffEvent::AbnormalFlagDirty, id, Layer::default());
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
            self.attribute_changed(own.target, attribute, None);
        }
    }

    /// Attributes.MarkAttributeDirty 26FCB8C. `by` is the buff that brings the change.
    fn mark_attribute(&mut self, id: InstanceId, attribute: Attribute, by: Option<BuffId>) {
        self.unit_mut(id).attributes.mark(attribute);
        self.attribute_changed(id, attribute, by);
    }

    /// Entity.OnAttributeDirty 27C383C and what overrides it, though `attribute` can still have the same
    /// value.
    fn attribute_changed(&mut self, id: InstanceId, attribute: Attribute, by: Option<BuffId>) {
        match attribute {
            Attribute::MaxHp => {
                let hp = self.unit(id).rescaled_hp();
                // The row of a buff that has just come follows that of the HP, but comes before a death, as
                // the row of its end needs it.
                self.set_hp(id, hp, None, |battle, before| {
                    battle.record_recovery(id, before);
                    if battle.unit(id).hp == Fp::from(0) {
                        by.into_iter().for_each(|by| battle.show_buff(by));
                    }
                });
            }
            Attribute::MaxEp => {
                // The old one is without what the level of an enemy adds (27C3978).
                let unit = self.unit_mut(id);
                let old = unit.attributes.cached(attribute);
                unit.ep.rescale(old, unit.max_ep());
            }
            // Whatever the new level is (2B6A628, 2B6A6BC).
            Attribute::TauntLevel if !self.is_enemy(id) => {
                let count = self.build_count;
                let character = self.character_mut(id);
                character.built_hatred = Character::built_hatred(count, character.built_at);
            }
            Attribute::BlockCnt => {
                let enemy = self.is_enemy(id);
                if !enemy {
                    self.release_excess(id);
                }
                // 2B6A6F4, 2B88770.
                self.raise(BuffEvent::BlockCntChange, id, Layer::default());
                // 2B887A0-C4.
                if enemy && self.unit(id).int(Attribute::BlockCnt) == 0 {
                    self.release(id);
                }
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
        self.unit_mut(id).react(attribute);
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
        let unit = self.unit_mut(buff.target);
        if unit.buffs.set_term(buff.uid, new) {
            unit.attributes.add(new.attribute, buff.uid);
            self.mark_attribute(buff.target, new.attribute, None);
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
        buffs: &Buffs,
        uid: u32,
        (id, own): (InstanceId, &Attributes),
    ) {
        let source = buffs.source(uid).and_then(|source| source.lock(self));
        if source == Some(id) {
            own.take_snapshot(buffs);
        } else if let Some(source) = source.and_then(|source| self.any_unit(source)) {
            source.attributes.take_snapshot(&source.buffs);
        }
    }
}
