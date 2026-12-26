//! Unlocked talents attach in prefab order, including a module's extra talent first (2B6926C).
use super::assembly::{Assembly, Parameters};
use super::parameters::PartPrefabs;
use super::prefab::{ActiveCast, ModulePart, SkillPrefab, Start};
use super::squad::Loader;
use super::{Member, SkillCast};
use crate::engine::{Blackboard, RangeOptions};
use crate::entity::{Assignment, Combat, ComponentKey, Family};
use crate::parts::node::{Castable, Own, User};
use crate::read::{Result, Rule::Data};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct ActiveTalent {
    pub mode: Option<usize>,
    pub dummy: bool,
    pub abilities: Vec<ComponentKey>,
}

#[derive(Default)]
pub(super) struct Talents {
    pub default_mode: usize,
    pub active: Vec<ActiveTalent>,
    pub own_trait: Vec<ComponentKey>,
}

impl Talents {
    pub fn read(
        loader: &mut Loader<'_>,
        m: &Member,
        unit: &Assembly<'_>,
        parts: &PartPrefabs,
        reaches: &[(Arc<Blackboard>, RangeOptions)],
        reach: impl Fn(Option<&str>, f32) -> Result<RangeOptions>,
    ) -> Result<(Self, Combat)> {
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!()
        };
        let Loader {
            log,
            file,
            prefabs,
            ref mut templates,
            ..
        } = *loader;
        let mut result = Self::default();
        let graph = prefabs.graph(log, &m.character)?;
        let added = prefabs.module_talent(log, parts.talent.as_ref())?;
        let mut active = Vec::new();
        for (i, definition) in graph.talents.iter().enumerate() {
            if parameters.keyed(&definition.key).next().is_none() {
                continue;
            }
            result.default_mode = definition.default_mode.unwrap_or(result.default_mode);
            if unit
                .talents
                .iter()
                .any(|t| t.definition.path_id == definition.path_id)
            {
                let known = &prefabs.talents(&m.character)[i];
                let candidate = parameters.keyed(&definition.key).next().unwrap();
                let path = format!("squad[{}].{} ", m.card, candidate.board.source);
                let prefab = known.as_ref().map_err(|why| log.broken(file, &path, why))?;
                active.push((definition, prefab, m.character.as_str()));
            }
        }
        if let Some((definition, prefab)) = added.filter(|(definition, _)| {
            unit.talents
                .iter()
                .any(|t| t.definition.path_id == definition.path_id)
        }) {
            active.insert(
                0,
                (
                    definition,
                    prefab,
                    parts.talent.as_ref().unwrap().key.as_str(),
                ),
            );
        }
        let commons = prefabs.actives(&m.character).iter();
        let all = commons.chain(active.iter().flat_map(|(_, p, _)| &p.active));
        templates.own = Own {
            abilities: Ok(all
                .map(|a| Castable {
                    name: a.name.clone(),
                    buffs: matches!(a.cast, ActiveCast::Buffs(_)),
                })
                .collect()),
            enters_state: unit.skill.as_ref().is_some_and(|s| match &s.cast {
                SkillCast::Buff(cast) => cast.enters_state,
                SkillCast::Attack { prefab, .. } => prefabs
                    .skill(prefab)
                    .and_then(SkillPrefab::attack)
                    .is_some_and(|a| matches!(a.start, Start::Cast { enters: true, .. })),
            }),
        };
        // A common passive can already name an ability of an unlocked talent.
        let mut combat = prefabs.combat(
            log,
            &m.character,
            true,
            |mode| reaches[mode].clone(),
            Some(templates),
        )?;
        for (def, prefab, key) in active {
            let talent = unit
                .talents
                .iter()
                .find(|t| t.definition.path_id == def.path_id)
                .unwrap();
            let board: Blackboard = talent
                .received
                .iter()
                .map(|p| (p.key.clone(), p.value.clone()))
                .collect();
            let candidate = parameters.keyed(&def.key).next().unwrap();
            let id = candidate.range_id.as_deref().filter(|s| !s.is_empty());
            let path = format!("squad[{}].{}", m.card, candidate.board.source);
            if id.is_some()
                && candidate.attack_range().is_none()
                && prefab.aura.as_ref().is_none_or(|a| a.range.is_none())
            {
                return Err(log.refuse(
                    file,
                    format!("{path} rangeId"),
                    Data("require none, or talent_override_rangeid_flag for its mode"),
                ));
            }
            if prefab.aura.as_ref().is_some_and(|a| a.range.is_some()) && id.is_none() {
                return Err(log.refuse(
                    file,
                    format!("{path} rangeId"),
                    Data("require a range key for the aura"),
                ));
            }
            let range = reach(id, board.number("ability_range_radius").unwrap_or(-1.))?;
            let data = Assignment {
                family: Family::Talent,
                signal: None,
                range,
                board: Arc::new(board),
            };
            let user = User {
                log,
                file,
                path: &path,
            };
            let path = def.ability.as_ref().map(|a| a.path_id);
            let a = prefabs.add_ability(user, key, path, data, &mut combat, templates)?;
            result.active.push(ActiveTalent {
                mode: def.mode,
                dummy: prefab.dummy,
                abilities: vec![a],
            });
        }
        let board = parameters
            .trait_candidate
            .as_ref()
            .map(|c| Arc::new(c.board.blackboard.clone()));
        combat.trait_board = board.clone();
        let own = graph
            .abilities
            .iter()
            .find(|own| own.field == "_traitAbility");
        let source = if let Some(part) = &parts.trait_ability {
            if !matches!(prefabs.module_part(log, part)?, ModulePart::Trait(_)) {
                return Err(log.refuse(&part.file, &part.path, Data("require a trait")));
            }
            Some((&part.key, None))
        } else {
            own.map(|own| (&m.character, Some(own.ability.path_id)))
        };
        if let Some((key, path)) = source {
            let candidate = parameters.trait_candidate.as_ref();
            let origin = candidate.map_or_else(
                || format!("squad[{}].{}._traitAbility", m.card, m.character),
                |c| format!("squad[{}].{}", m.card, c.board.source),
            );
            if let Some(c) = candidate {
                for (field, value) in [("prefabKey", &c.prefab_key), ("rangeId", &c.range_id)] {
                    if value.as_ref().is_some_and(|s| !s.is_empty()) {
                        return Err(log.refuse(
                            file,
                            format!("{origin} {field}"),
                            Data("require none for a trait with an ability"),
                        ));
                    }
                }
            }
            let user = User {
                log,
                file,
                path: &origin,
            };
            let data = Assignment {
                family: Family::General,
                signal: None,
                range: reach(None, -1.)?,
                board: board.unwrap_or_default(),
            };
            result.own_trait.push(prefabs.add_ability(
                user,
                key,
                path,
                data,
                &mut combat,
                templates,
            )?);
        }
        Ok((result, combat))
    }
}
