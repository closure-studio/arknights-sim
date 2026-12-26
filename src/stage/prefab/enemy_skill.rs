//! What the prefab of an enemy says of its skills. Which of them are there is up to its data.
use super::common::short;
use super::modes::EnemySkillPart;
use super::search::TriggerPrefab;
use super::*;
use crate::entity::{EnemySkillBehaviour, EnemySkillClass};
use crate::parts::enemy::skill::{ENEMY_SKILL_BEHAVIOURS, ENEMY_SKILLS};
use crate::parts::find;
use crate::read::Rule::Skills;

/// See the fields of [`crate::entity::EnemySkillSpec`].
pub(in crate::stage) struct EnemySkillPrefab {
    pub class: Arc<dyn EnemySkillClass>,
    pub behaviours: Vec<Arc<dyn EnemySkillBehaviour>>,
    pub trigger: Option<TriggerPrefab>,
    pub families: i32,
    pub asks_parents: bool,
    pub limit: i32,
    pub resets_main: bool,
    pub waits_first: bool,
    pub initial: f32,
    pub ignores_silence: bool,
    pub immune_stun: bool,
    /// `_addEnemyIdToSignalId`.
    pub signals: bool,
    /// `_castLikeAttack`: its ability counts as an attack instead of a skill (27AB268).
    pub like_attack: bool,
}

impl EnemySkillPrefab {
    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, part: &EnemySkillPart) -> Checked<Self> {
        let component = &h.components[&h.ids[&part.path_id]];
        let (d, name) = (&component.data, short(component.name));
        let read = find(ENEMY_SKILLS, name)
            .ok_or_else(|| f.reject(component.name, Skills("no registered skill of an enemy")))?;
        let own = &f.below(&format!("{} {name}.", part.key));
        let mut raw = Raw(own, d);
        let class = read(&mut raw)?;
        let trigger = d.get("_trigger").and_then(|own| own.trigger(h));
        let trigger =
            trigger.map_err(|_| own.reject("_trigger", Data("require a local trigger")))?;
        let trigger = trigger.map(|t| search::any_trigger(&own.below("_trigger."), h, t.path_id));
        let beside = h.components.values().filter(|c| c.owner == component.owner);
        let behaviours = every(beside.filter_map(|c| {
            let name = short(c.name);
            let read = find(ENEMY_SKILL_BEHAVIOURS, name)?;
            let below = &own.below(&format!("{name}."));
            let read = read(&mut Raw(below, &c.data));
            c.data.close(below);
            Some(read)
        }));
        let prefab = Self {
            class,
            behaviours: behaviours?,
            trigger: trigger.transpose()?,
            families: raw.whole("_familyMask")?,
            asks_parents: raw.truth("_checkParentActive")?,
            limit: raw.whole("_maxTriggerTime")?,
            resets_main: raw.truth("_resetMainAbilityCdWhenCastEnd")?,
            waits_first: raw.truth("_resetCdWaitFirstPeriod")?,
            initial: raw.whole("_overwriteInitCooldown")? as f32,
            ignores_silence: raw.truth("_ignoreSilence")?,
            immune_stun: raw.truth("_immuneStunWhenAffecting")?,
            signals: raw.truth("_addEnemyIdToSignalId")?,
            like_attack: raw.truth("_castLikeAttack")?,
        };
        d.close(own);
        Ok(prefab)
    }
}
