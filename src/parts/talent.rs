//! BasicTalent subclasses, addressed by the position of their component in the unit graph.
use crate::engine::{
    BattleController as Battle, Blackboard, BlackboardValue, By, Flag, Fp, InstanceId as Id,
    UnitEvent, ability::Channel,
};
use crate::entity::{AbilityRef, FinishReason, RebornData, Registrant, Replaced, TalentClass};
use crate::read::{Fields, Result, Rule::Skills, Unused};
use std::sync::Arc;

pub(super) mod composed;

type Class = Arc<dyn TalentClass>;
type Grants = Vec<Vec<super::buff::Request>>;
pub(crate) type Reader = fn(&mut dyn Fields, &mut Grants) -> Result<Class>;
#[derive(Debug)]
struct Physical;
pub(super) fn physical(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Physical))
}
impl TalentClass for Physical {
    fn assign(&self, b: &mut Battle, id: Id, i: usize) {
        let board = &b.unit(id).talents[i].spec.data.board;
        let material = crate::entity::Material {
            friction: board.number("friction_factor").unwrap_or(0.2),
            bounce: board.number("restitution_factor").unwrap_or(1.),
        };
        super::unit::bounce::assign_material(b, id, material);
    }
}

#[derive(Debug)]
pub(crate) struct Ordinary;
impl TalentClass for Ordinary {}
/// SandboxHudPluginTalent 2A908AC/2A90BE0 only registers the HUD plugin.
pub(super) fn sandbox_hud(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(Unused::Battle, &["_pluginName"]);
    ordinary(d)
}
/// BuffBlackboardStateHudPluginTalent 2A92340/2A92440: only the HUD plugin reads these keys.
pub(super) fn makoto_hud(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &[
            "_pluginName",
            "_suppressedByVanillaSkillMark",
            "_buffKey",
            "_blackboardKey",
        ],
    );
    ordinary(d)
}
/// CardIconWithNumPluginTalent 2A88EE4/2A88FF8/2A890A4: UI-only card HUD plugin.
pub(super) fn card_icon_hud(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &[
            "_checkValidBySkillIndex",
            "_pluginName",
            "_isAlwaysAttachedPlugin",
            "_iconId",
            "_filterStackedDeckBuffKey",
            "_alsoDisplayNumByBuffKey",
            "_useTokenCardAsSourceCard",
            "_deckSelector",
            "_selectOrder",
            "_extraCheckGroups",
            "_showValidator",
        ],
    );
    ordinary(d)
}
/// Svash2Skchr3CardIconPluginTalent 2A915D4/2A9165C: the price table that NeedShow fills is its own.
pub(super) fn card_icon_swap_hud(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(Unused::Battle, &["_deckSelectorRight"]);
    card_icon_hud(d)
}
/// CommonUICardPluginTalent 2A89B1C/2A89C7C: UI-only card HUD plugin.
pub(super) fn card_hud(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(Unused::Battle, &["_isAlwaysAttachedPlugin"]);
    sandbox_hud(d)
}
pub(super) fn ordinary(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Ordinary))
}
#[derive(Debug)]
struct Influenced;
impl TalentClass for Influenced {
    fn use_incoming(&self) -> bool {
        true
    }
}
pub(super) fn influenced(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Influenced))
}

#[derive(Debug)]
struct Trait(Vec<(bool, String)>);
pub(super) fn modify_trait(d: &mut dyn Fields) -> Result<Class> {
    let mut list = Vec::new();
    d.each("_modifiers", &mut |m| {
        let ty = m.member(
            "type",
            &[("ADDITION", 0), ("MULTIPLIER", 1)],
            Skills("require addition or multiplier"),
        )?;
        let key = m
            .word("key")?
            .ok_or_else(|| m.reject("key", Skills("require an entry name")))?;
        list.push((ty == 1, key));
        Ok(())
    })?;
    Ok(Arc::new(Trait(list)))
}
impl TalentClass for Trait {
    fn process_trait(&self, own: &Blackboard, board: &mut Blackboard) {
        for (multiply, k) in &self.0 {
            let Some(v) = own.number(k) else { continue };
            let was = board.number(k).unwrap_or(0.);
            board.put(
                k,
                BlackboardValue::Number(if *multiply { was * v } else { was + v }),
            );
        }
    }
}

#[derive(Debug)]
struct Synced;
pub(super) fn synced(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Synced))
}
impl TalentClass for Synced {
    fn attach(&self, b: &mut Battle, id: Id, i: usize) {
        b.talent_listen(id, i, UnitEvent::SkillStart, |b, id, i| {
            b.equip_talent(id, i, true)
        });
        b.talent_listen(id, i, UnitEvent::SkillEnd, |b, id, i| {
            b.equip_talent(id, i, false)
        });
    }
}
#[derive(Debug)]
struct Appear(UnitEvent);
pub(super) fn appear(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Appear(if d.truth("_castOnLocate")? {
        UnitEvent::Locate
    } else {
        UnitEvent::Born
    })))
}
impl TalentClass for Appear {
    fn attach(&self, b: &mut Battle, id: Id, i: usize) {
        b.equip_talent(id, i, true);
        b.talent_listen(id, i, self.0, |b, id, i| {
            if let Some(a) = b.talent_ability(id, i) {
                b.cast_direct(&a, None, false);
            }
        });
    }
}
#[derive(Debug)]
struct Presence;
pub(super) fn presence(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Presence))
}
impl TalentClass for Presence {
    fn attach(&self, b: &mut Battle, id: Id, i: usize) {
        let update = |b: &mut Battle, id: Id, i| b.equip_talent(id, i, !b.unit(id).disappeared);
        update(b, id, i);
        b.talent_listen(id, i, UnitEvent::AppearOrDisappear, update);
    }
}
#[derive(Debug)]
struct Silence(bool);
pub(super) fn silence(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Silence(d.truth("_isSilenceable")?)))
}
impl TalentClass for Silence {
    fn attach(&self, b: &mut Battle, id: Id, i: usize) {
        if !self.0 {
            b.equip_talent(id, i, true);
            return;
        }
        let update = |b: &mut Battle, id: Id, i| {
            b.equip_talent(id, i, b.unfinished(id) && !b.unit(id).has(Flag::Silenced))
        };
        update(b, id, i);
        b.talent_listen(id, i, UnitEvent::AbnormalFlagDirty, update);
    }
}

#[derive(Debug)]
struct Probability {
    mask: u32,
    key: String,
    from_buff: Option<String>,
    replace: bool,
    mode: bool,
}
pub(super) fn addition(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Probability {
        mask: d.whole("_familyMask")? as u32,
        key: d.word("_probKey")?.unwrap_or_else(|| "prob".into()),
        from_buff: None,
        replace: false,
        mode: false,
    }))
}
pub(super) fn replace(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Probability {
        mask: d.whole("_familyMask")? as u32,
        key: d.word("_probKey")?.unwrap_or_else(|| "prob".into()),
        from_buff: d.word("_syncProbWithBuffKey")?,
        replace: true,
        mode: d.truth("_isModeTalent")?,
    }))
}
impl TalentClass for Probability {
    fn probability(&self, board: &Blackboard) -> f32 {
        board.number(&self.key).unwrap_or(1.)
    }
    fn detach(&self, b: &mut Battle, id: Id, i: usize) {
        if self.mode {
            b.cancel_replacement(id, Registrant::Talent(i));
        } else if !self.replace {
            b.equip_talent(id, i, false);
        }
    }
    fn attach(&self, _: &mut Battle, _: Id, _: usize) {}
    fn before(&self, b: &mut Battle, id: Id, i: usize, _: Channel, attack: &AbilityRef) -> bool {
        let Some(a) = b.talent_ability(id, i) else {
            return true;
        };
        if self.mask & (1 << b.ability(attack).family as u32) == 0 || self.replace && attack == &a {
            return true;
        }
        let from = self
            .from_buff
            .as_ref()
            .and_then(|k| b.enabled_buffs(id, k, By::Anyone).next())
            .and_then(|v| b.unit(id).buffs.board(v.uid));
        let mut p = b.unit(id).talents[i].probability;
        if self.from_buff.is_some() {
            let board = from.map_or(&*b.unit(id).talents[i].spec.data.board, |r| {
                b.board(Some(r))
            });
            p = board.number(&self.key).unwrap_or(p);
            b.unit_mut(id).talents[i].probability = p;
        }
        if p < 1. - 1e-5 && !b.dice(p) {
            return true;
        }
        if self.replace {
            let t = b.unit(id).talents[i]
                .spec
                .trigger
                .map(|k| b.unit(id).triggers[k.0].clone());
            b.register_replacement(
                id,
                Replaced {
                    by: Registrant::Talent(i),
                    ability: a.clone(),
                    trigger: t,
                    cancel_on_miss: false,
                },
            );
            b.reset_cooldown(&a, false);
        } else {
            b.equip_talent(id, i, true);
        }
        true
    }
    fn after(&self, b: &mut Battle, id: Id, i: usize, _: Channel, a: &AbilityRef, _: FinishReason) {
        if !self.replace {
            b.equip_talent(id, i, false);
        } else if b.talent_ability(id, i).as_ref() == Some(a) {
            b.cancel_replacement(id, Registrant::Talent(i));
        }
    }
}

#[derive(Debug)]
struct Grant {
    manual: bool,
    limit: i32,
    requires: Option<String>,
    base: RebornData,
    extra: Vec<(RebornData, String, bool)>,
}
pub(super) fn reborn(d: &mut dyn Fields, grants: &mut Grants) -> Result<Class> {
    grant(d, false, grants)
}
pub(super) fn manual(d: &mut dyn Fields, grants: &mut Grants) -> Result<Class> {
    grant(d, true, grants)
}
fn grant(d: &mut dyn Fields, manual: bool, grants: &mut Grants) -> Result<Class> {
    let mut buffs = |v: &mut dyn Fields, name| {
        let mut row = Vec::new();
        v.each(name, &mut |b| {
            row.push(super::buff::request(b, |_, _| {})?);
            Ok(())
        })?;
        grants.push(row);
        Ok(())
    };
    buffs(d, "_buffs")?;
    let limit = d.whole("_maxRespawnCnt")?;
    let requires = d.word("_validWhenContainsBuff")?;
    let ability = d.word("_abilityName")?;
    let base = RebornData {
        mode: d.whole("_modeIndex")?,
        keep_alive: d.truth("_keepAlive")?,
        recharge: Fp::from_float(d.real("_hpRechargeRatio")?),
        retained: d.words("_buffsRetainedWhenReborn")?,
        handle: ability,
        detach: d.truth("_detachAbilityWhenReborn")?,
        finish_handle: d.truth("_finishHandleAbilityAfterReborn")?,
        ..Default::default()
    };
    let mut base = base;
    if !d.truth("_useAbilityToHandle")? {
        base.handle = None;
    }
    base.after_waves = d
        .truth("_rebornAfterWave")?
        .then_some(d.whole("_rebornAfterWaveCnt")?);
    d.ignore(Unused::Battle, &["_effects", "_clearEffectsAfterReborn"]);
    let mut extra = Vec::new();
    d.each("_extraRebornDataPresets", &mut |v| {
        let after_waves = v
            .truth("rebornAfterWave")?
            .then_some(v.whole("rebornAfterWaveCnt")?);
        v.ignore(Unused::Battle, &["effects", "clearEffectsAfterReborn"]);
        let row = RebornData {
            after_waves,
            mode: v.whole("modeIndex")?,
            keep_alive: v.truth("keepAlive")?,
            recharge: Fp::from_float(v.real("hpRechargeRatio")?),
            retained: v.words("buffsRetainedWhenReborn")?,
            handle: v.word("handleAbilityName")?,
            ..base.clone()
        };
        extra.push((
            row,
            v.word("durationKey")?.unwrap_or_default(),
            v.truth("useMinHpRatio")?,
        ));
        buffs(v, "buffs")
    })?;
    Ok(Arc::new(Grant {
        manual,
        limit,
        requires,
        base,
        extra,
    }))
}
impl TalentClass for Grant {
    fn grant(&self, b: &Battle, id: Id, i: usize, manual: bool) -> Option<RebornData> {
        if manual != self.manual
            || !manual
                && self
                    .requires
                    .as_ref()
                    .is_some_and(|k| b.enabled_buffs(id, k, By::Anyone).next().is_none())
        {
            return None;
        }
        let t = &b.unit(id).talents[i];
        let board = &t.spec.raw;
        let max = board.int("max_respawn_cnt").unwrap_or(self.limit);
        if max >= 0 && t.uses >= max {
            return None;
        }
        let index = t.uses as usize;
        let mut data = self.base.clone();
        if let Some(after) = &mut data.after_waves {
            *after = board.int("after_wave_cnt").unwrap_or(*after);
        }
        let mut duration = board.number("duration").unwrap_or(1.);
        let mut ratio = board.number("hp_ratio").unwrap_or(1.);
        if index <= self.extra.len() {
            for (row, key, min) in self.extra.iter().take(index) {
                duration = board.number(key).unwrap_or(duration);
                if *min {
                    ratio = board.number("min_hp_ratio").unwrap_or(ratio);
                }
                data = row.clone();
            }
        }
        data.grant = Some(i);
        data.duration = Fp::from_float(duration);
        data.ratio = t.inherited.unwrap_or_else(|| Fp::from_float(ratio));
        data.board = board.clone();
        if let Some(buffs) = t
            .spec
            .grants
            .get(if index <= self.extra.len() { index } else { 0 })
        {
            data.buffs = buffs.clone();
        }
        Some(data)
    }
}
