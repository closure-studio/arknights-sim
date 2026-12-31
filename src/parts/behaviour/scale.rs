//! UpdateAtkScaleByTraitData and UpdateAtkScaleByTalentData snapshot the trait or a talent when data are assigned, not
//! at each cast.
use crate::engine::ability::BehaviourClass;
use crate::engine::projectile::Scaling;
use crate::engine::{
    BattleController, Blackboard, Fp, InstanceId, TargetOptions, Validator, ValidatorClass,
};
use crate::entity::{AbilityEvent, AbilityRef, PartState, States};
use crate::parts::ability::hit::merge_scale;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct DivideByTargets {
    pub event: AbilityEvent,
    pub key: String,
}

impl BehaviourClass for DivideByTargets {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(0f32)
    }

    // 31403E8: repeated casts divide the assigned value, not the last quotient.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if self.key != "atk_scale" {
            let initial = b
                .board(Some(&b.ability(a).board))
                .number(&self.key)
                .unwrap_or_default();
            *b.behaviour_mut::<f32>(a, i) = initial;
        }
    }

    // 31404C0/3140568/3140784: count live locked targets at the configured event.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if self.event != event {
            return;
        }
        let count = b
            .ability(a)
            .cast
            .targets
            .iter()
            .filter(|p| p.lock(b).is_some_and(|id| b.alive(id)))
            .count();
        if count == 0 {
            return;
        }
        if self.key == "atk_scale" {
            if b.damage_node(a).is_some() {
                // 3018258/3018328: merge in place, keeping the node.
                b.scale_attack(a, Fp::from_float(1. / count as f32), false);
            }
        } else {
            let value = *b.behaviour::<f32>(a, i) / count as f32;
            b.write(
                Some(&b.ability(a).board.clone()),
                &self.key,
                crate::engine::BlackboardValue::Number(value),
            );
        }
    }
}

#[derive(Debug)]
pub(crate) struct TraitAttack {
    /// `_talentKey` of an UpdateAtkScaleByTalentData.
    pub talent: Option<String>,
    pub default: f32,
    pub overwrite: bool,
}
#[derive(Clone, Copy, Default)]
struct Factor(Fp);
/// 314A37C samples the host at cast start; Fixed (314A798) waits for SPELL_ON.
#[derive(Debug)]
pub(crate) struct HostAttack<const ON_CAST: bool>;
impl<const ON_CAST: bool> BehaviourClass for HostAttack<ON_CAST> {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Factor::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let factor = b.fp(Some(&b.ability(a).board), "atk_scale", 1.);
        b.behaviour_mut::<Factor>(a, i).0 = factor;
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if ON_CAST {
            self.apply(b, a, i);
        }
    }
    fn event(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        event: crate::entity::AbilityEvent,
    ) {
        if !ON_CAST && event == crate::entity::AbilityEvent::SpellOn {
            self.apply(b, a, i);
        }
    }
}
impl<const ON_CAST: bool> HostAttack<ON_CAST> {
    fn apply(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if b.damage_node(a).is_none() {
            return;
        }
        let id = b.ability_owner(a);
        if let Some(atk) = b.host_attack(id) {
            let factor = b.behaviour::<Factor>(a, i).0 * atk / b.unit(id).atk();
            b.scale_attack(a, factor, true);
        }
    }
}
/// 314EA44: the first talent of this name whose ability has any data.
fn talent_board<'b>(b: &'b BattleController, id: InstanceId, key: &str) -> Option<&'b Blackboard> {
    let talents = b.unit(id).talents.iter().enumerate();
    let named = talents.filter(|(_, talent)| *talent.spec.key == *key);
    let mut boards = named.filter_map(|(i, _)| {
        let ability = b.talent_ability(id, i)?;
        Some(b.board(Some(&b.ability(&ability).board)))
    });
    boards.find(|board| !board.entries().is_empty())
}
impl BehaviourClass for TraitAttack {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Factor::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let owner = b.ability_owner(a);
        let own = match &self.talent {
            None => b.unit(owner).trait_board.as_deref(),
            Some(key) => talent_board(b, owner, key),
        };
        let factor = own.and_then(|board| board.number("atk_scale"));
        let factor = Fp::from_float(factor.unwrap_or(self.default));
        b.behaviour_mut::<Factor>(a, i).0 = factor;
    }
    /// 314EE54, 314F1C0: only a basic attack has a node to scale, including for shots in flight.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if b.damage_node(a).is_some() {
            b.scale_attack(a, b.behaviour::<Factor>(a, i).0, self.overwrite);
        }
    }
}
/// UpdateHealScaleByTraitData
#[derive(Debug)]
pub(crate) struct TraitHeal {
    pub default: f32,
    pub default_element: f32,
    pub kind: HealKind,
    pub overwrite: bool,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum HealKind {
    Hp,
    Element,
    /// `_applyEPScaleForEPHealNode`: each cast scales what the one before it has left.
    ElementNode,
}
/// m_healScale and m_epHealScale
#[derive(Clone, Copy, Default)]
struct Heals(Fp, Fp);
impl BehaviourClass for TraitHeal {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Heals::default())
    }
    /// 3150A78. Without a board in the trait both defaults count (3150C34).
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let board = b.unit(b.ability_owner(a)).trait_board.clone();
        let read = |key, default| {
            let value = board.as_ref().and_then(|board| board.number(key));
            Fp::from_float(value.unwrap_or(default))
        };
        *b.behaviour_mut(a, i) = Heals(
            read("heal_scale", self.default),
            read("ep_heal_ratio", self.default_element),
        );
    }
    /// 3150C50
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let Heals(hp, element) = *b.behaviour(a, i);
        match self.kind {
            HealKind::Hp => b.scale_heal(a, hp, self.overwrite),
            HealKind::Element => b.scale_element_heal(a, element, self.overwrite),
            HealKind::ElementNode => b.scale_element_heal_on(a, element),
        }
    }
}
/// UpdateAtkScaleByLastCastTime
#[derive(Debug)]
pub(crate) struct Rested {
    /// `_createNewNodeEachTime`: a shot in flight keeps the scale of its own cast.
    pub each: bool,
}
#[derive(Clone, Copy, Default)]
struct Rest {
    since: Fp,
    times: [Fp; 2],
    scales: [Fp; 2],
}
impl BehaviourClass for Rested {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Rest::default())
    }
    /// 314E3C4
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let board = Some(&b.ability(a).board);
        let rest = Rest {
            since: Fp::from(0),
            times: ["min_delta", "max_delta"].map(|key| b.fp(board, key, 0.)),
            scales: ["min_atk_scale", "max_atk_scale"].map(|key| b.fp(board, key, 1.)),
        };
        *b.behaviour_mut(a, i) = rest;
    }
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        let rest = b.behaviour_mut::<Rest>(a, i);
        rest.since = rest.since + dt;
    }
    /// 314E5C8: only an AbstractBasicAttack has a hit to scale, but every cast counts as the last one.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if b.damage_node(a).is_some() {
            let scale = b.behaviour::<Rest>(a, i).scale();
            if self.each {
                b.scale_shot(a, scale, Scaling::default());
            } else {
                b.scale_attack(a, scale, false);
            }
        }
        b.behaviour_mut::<Rest>(a, i).since = Fp::from(0);
    }
}
impl Rest {
    /// 314E7C0, with MathUtil.InverseLerp 99E9AE0 and TSMath.Lerp 99F1AD8.
    fn scale(&self) -> Fp {
        let ([from, to], [low, high]) = (self.times, self.scales);
        let share = if from == to {
            Fp::from(0)
        } else {
            (self.since - from) / (to - from)
        };
        low + share.clamp(Fp::from(0), Fp::from(1)) * (high - low)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScaleSource {
    Talent = 0,
    Trait = 1,
    SpellCnt = 2,
}

#[derive(Debug)]
pub(crate) struct SourceConfig {
    pub source: ScaleSource,
    pub talent_key: String,
    pub default: f32,
    pub key: String,
    pub spell_cnt: i32,
    pub validator: Option<Validator>,
}

/// UpdateAtkScaleFromSourceData (314F310–315028C).
#[derive(Debug)]
pub(crate) struct SourceScale {
    pub configs: Vec<SourceConfig>,
    pub overwrite: bool,
    pub each: bool,
}

#[derive(Clone, Default)]
struct SourceScaleState {
    entries: Vec<(usize, Fp)>,
    spell_cnts: BTreeMap<i32, usize>,
    checks: Vec<Vec<(Arc<dyn ValidatorClass>, States)>>,
    spell_cnt: i32,
}

impl SourceScale {
    fn owner_valid(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        cfg_idx: usize,
        owner: InstanceId,
    ) -> bool {
        let Some(v) = &self.configs[cfg_idx].validator else {
            return true;
        };
        let mut checks =
            std::mem::take(&mut b.behaviour_mut::<SourceScaleState>(a, i).checks[cfg_idx]);
        let ok = b.checks_take(
            v,
            &mut checks,
            &|b, o| Some(TargetOptions::bind(o, b, owner)),
            Some(owner),
            owner,
            false,
        );
        b.behaviour_mut::<SourceScaleState>(a, i).checks[cfg_idx] = checks;
        ok
    }

    /// 314FC4C: merge snapshotted trait/talent scales whose optional validator passes.
    fn trait_or_talent_scale(&self, b: &mut BattleController, a: &AbilityRef, i: usize) -> Fp {
        let owner = b.ability_owner(a);
        let entries = b.behaviour::<SourceScaleState>(a, i).entries.clone();
        let mut acc = Fp::from(1);
        for (cfg_idx, val) in entries {
            if self.owner_valid(b, a, i, cfg_idx, owner) {
                acc = merge_scale(acc, val);
            }
        }
        acc
    }

    /// 314FAB4, 314FF84: an AbstractBasicAttack or a ProjectileToTileAbility.
    fn apply(&self, b: &mut BattleController, a: &AbilityRef, scale: Fp) {
        if crate::parts::ability::hit::original_scale(b, a).is_none() {
            return;
        }
        if self.each {
            b.scale_shot(
                a,
                scale,
                Scaling {
                    overwrite: self.overwrite,
                    ..Scaling::default()
                },
            );
        } else {
            b.scale_attack(a, scale, self.overwrite);
        }
    }
}

impl BehaviourClass for SourceScale {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(SourceScaleState::default())
    }
    /// 314F310, 314F6E8, 314F844.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let Some(owner) = b.ability(a).owner.lock(b) else {
            b.behaviour_mut::<SourceScaleState>(a, i).entries.clear();
            return;
        };
        if !b.is_character(owner) {
            b.behaviour_mut::<SourceScaleState>(a, i).entries.clear();
            return;
        }
        let board = b.board(Some(&b.ability(a).board)).clone();
        let mut entries = Vec::new();
        let mut spell_cnts = b.behaviour::<SourceScaleState>(a, i).spell_cnts.clone();
        let mut checks = vec![Vec::new(); self.configs.len()];
        for (idx, cfg) in self.configs.iter().enumerate() {
            match cfg.source {
                ScaleSource::Talent => {
                    if let Some(tb) = talent_board(b, owner, &cfg.talent_key) {
                        let val = tb.number(&cfg.key).unwrap_or(cfg.default);
                        entries.push((idx, Fp::from_float(val)));
                    }
                }
                ScaleSource::Trait => {
                    if let Some(tb) = b.unit(owner).trait_board.as_deref() {
                        if !tb.entries().is_empty() {
                            let val = tb.number(&cfg.key).unwrap_or(cfg.default);
                            entries.push((idx, Fp::from_float(val)));
                        }
                    }
                }
                ScaleSource::SpellCnt => {
                    if cfg.spell_cnt >= 0 {
                        spell_cnts.entry(cfg.spell_cnt).or_insert(idx);
                    }
                }
            }
            if let Some(v) = &cfg.validator {
                v.set_data(&board, &mut checks[idx]);
            }
        }
        let state = b.behaviour_mut::<SourceScaleState>(a, i);
        state.entries = entries;
        state.spell_cnts = spell_cnts;
        state.checks = checks;
    }
    /// 314FAB4.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let scale = self.trait_or_talent_scale(b, a, i);
        self.apply(b, a, scale);
        b.behaviour_mut::<SourceScaleState>(a, i).spell_cnt = 0;
    }
    /// 314FEE0, 314FF84.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        let (cnt, cfg_idx) = {
            let state = b.behaviour::<SourceScaleState>(a, i);
            (
                state.spell_cnt,
                state.spell_cnts.get(&state.spell_cnt).copied(),
            )
        };
        if let Some(cfg_idx) = cfg_idx {
            let owner = b.ability_owner(a);
            if self.owner_valid(b, a, i, cfg_idx, owner) {
                let base = self.trait_or_talent_scale(b, a, i);
                let cfg = &self.configs[cfg_idx];
                let extra = b.fp(Some(&b.ability(a).board), &cfg.key, cfg.default);
                self.apply(b, a, merge_scale(base, extra));
            }
        }
        if event == AbilityEvent::SpellOn {
            b.behaviour_mut::<SourceScaleState>(a, i).spell_cnt = cnt + 1;
        }
    }
}
