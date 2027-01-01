//! Bind an assignment plan to the component instances of a battle. The preview has already
//! determined ordering, candidate precedence and the working boards.
use super::Member;
use super::assembly::{AssignmentPlan, Mounted};
use super::parameters::{MemberParameters, PartPrefabs};
use super::prefab::{AssetKind, TalentPrefab};
use super::squad::Loader;
use crate::engine::{Blackboard, RangeOptions};
use crate::entity::{
    Assignment, BehaviourData, Combat, ComponentKey, Family, Skill, SkillState, TalentSpec,
};
use crate::parts::node::{Subject, Templates, User};
use crate::read::{Result, Rule::Data, every};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Talents {
    pub active: Vec<TalentSpec>,
    pub own_trait: Vec<ComponentKey>,
    pub skill: Option<Skill>,
}

impl Talents {
    pub fn read(
        loader: &mut Loader<'_>,
        m: &Member,
        parameters: &MemberParameters,
        plan: &AssignmentPlan<'_>,
        parts: &PartPrefabs,
        reaches: &[(Arc<Blackboard>, RangeOptions)],
        reach: impl Fn(Option<&str>, f32) -> Result<RangeOptions>,
    ) -> Result<(Self, Combat)> {
        let Loader {
            log,
            file,
            prefabs,
            ref mut templates,
            ..
        } = *loader;
        let graph = prefabs.graph(log, &m.character)?;
        let active = every(plan.talents.iter().map(|t| {
            let path = format!("squad[{}].{} ", m.card, t.raw.source);
            let prefab = if let Some(p) = prefabs.talent_prefab(&t.asset, t.def) {
                p.as_ref().map_err(|why| log.broken(file, &path, why))?
            } else {
                let part = parts
                    .talents
                    .iter()
                    .find(|p| p.key == t.asset)
                    .expect("mounted module");
                prefabs
                    .module_talent(log, Some(part))?
                    .expect("mounted talent")
                    .1
            };
            Ok((t, prefab))
        }));
        let selected = parameters.skill.as_ref().zip(plan.selected.as_ref());
        let mut combat = prefabs.combat(
            log,
            &m.character,
            plan.skin.as_deref(),
            |i| reaches[i].clone(),
            Some(templates),
            Vec::new(),
        )?;
        combat.default_mode = plan.default_mode;
        let mut result = Self::default();
        // One that is refused leaves the others to be read, so that all their faults are told.
        let skill = selected.map(|(s, resolved)| {
            let key = s.prefab_key.as_deref().expect("resolved skill");
            let prefab = resolved.prefab;
            let part = prefab.part.as_ref().expect("resolved skill");
            let board = Arc::new(plan.skill.clone());
            let path = format!("squad[{}].{}.{}", m.card, m.character, s.board.source);
            let user = User {
                log,
                file,
                path: &path,
            };
            for (field, key) in &part.effects {
                templates.skipped_effect(user, field, key);
            }
            let data = Assignment {
                board: board.clone(),
                family: part.family,
                signal: Some("".into()),
                range: reach(
                    plan.skill_range.as_deref().filter(|s| !s.is_empty()),
                    plan.radius,
                )?,
            };
            let mut keys = std::collections::BTreeMap::new();
            let mut add = |&(path, ref signal): &(i64, Option<String>)| {
                if let Some(&known) = keys.get(&path) {
                    return Ok(known);
                }
                let mut assignment = data.clone();
                if let Some(more) = signal {
                    assignment.signal = Some(format!("{}{more}", s.signal).into());
                }
                if part.retrigger.as_ref().is_some_and(|own| own.0 == path) {
                    let range = board.text("extra_range_id").or(data.range.id.as_deref());
                    let radius = board
                        .number("extra_range_radius")
                        .unwrap_or(data.range.radius);
                    assignment.range = reach(range, radius)?;
                }
                let a = prefabs.add_ability(
                    user,
                    key,
                    (Some(path), None),
                    assignment,
                    &mut combat,
                    templates,
                )?;
                keys.insert(path, a);
                Ok(a)
            };
            let main = add(&(part.main, Some(String::new())))?;
            let extra = every(part.extra.iter().map(&mut add))?;
            let retrigger = part.retrigger.as_ref().map(add).transpose()?;
            // 2A51694: roots beside the main one use the table skill ID and unmodified range.
            let other_roots = every(part.other_roots.iter().map(|&path| {
                if let Some(&known) = keys.get(&path) {
                    return Ok(known);
                }
                let super::Source::Skill { id, .. } = &s.board.source else {
                    unreachable!()
                };
                let assignment = Assignment {
                    signal: Some(id.as_str().into()),
                    range: reach(s.range_id.as_deref(), -1.)?,
                    ..data.clone()
                };
                prefabs.add_ability(
                    user,
                    key,
                    (Some(path), None),
                    assignment,
                    &mut combat,
                    templates,
                )
            }))?;
            combat.strike = Some(main);
            let trigger = part
                .trigger
                .as_ref()
                .map(|t| t.set_up(Arc::make_mut(&mut combat.searches)));
            let mut load = |range: std::ops::Range<usize>| {
                every(resolved.buffs[range].iter().cloned().map(|data| {
                    if let Some(name) = templates.buff_template(&data, user) {
                        templates.read(
                            &[(name, Subject { own: true })],
                            &data.join(&board),
                            user,
                        )?;
                    }
                    Ok(data)
                }))
            };
            let mut behaviours = every(part.behaviours.iter().map(|(class, range)| {
                Ok((
                    class.clone(),
                    BehaviourData {
                        buffs: load(range.clone())?,
                        ..BehaviourData::default()
                    },
                ))
            }))?;
            let discard = load(part.discard.clone())?;
            for &(i, ref tiles) in &part.tiles {
                let entry = &mut behaviours[i];
                entry.1.tiles = Some(tiles.set_up(Arc::make_mut(&mut combat.searches)));
                if let Some(key) = entry
                    .0
                    .chant()
                    .and_then(|c| c.shot.as_ref())
                    .and_then(|shot| shot.key.as_deref())
                {
                    templates.projectile(key, &board, user)?;
                }
            }
            for sub in &prefab.sub {
                let Some(row) = parameters.keyed(&sub.key) else {
                    continue;
                };
                let Some(a) = &sub.ability else { continue };
                let (raw, range) = plan.talent(parameters, graph, sub, &sub.key, sub.mode, row);
                let radius = row.board.blackboard.number("range_radius").unwrap_or(-1.);
                let data = Assignment {
                    board: Arc::new(raw),
                    family: Family::Talent,
                    signal: Some(format!("{}.T.{}", m.character, sub.key).into()), // 2BCA014
                    range: reach(range.as_deref(), radius)?,
                };
                let Some((_, own)) = behaviours.iter_mut().find(|(b, _)| b.owns_subtalents())
                else {
                    return Err(log.refuse(file, &path, Data("require SkillSubTalents")));
                };
                own.sub.push(prefabs.add_ability(
                    user,
                    key,
                    (Some(a.path_id), sub.mode),
                    data,
                    &mut combat,
                    templates,
                )?);
            }
            let fields = part.fields.clone();
            let mut ranges = plan.ranges.clone();
            for id in &mut ranges.fallback {
                *id = reach(id.as_deref(), -1.)?.id.map(|v| v.to_string());
            }
            let state = SkillState {
                hide_range: part.hide_range, // CastSkill.AssignData 2A627C8
                maximum: board
                    .int("skill_max_trigger_time")
                    .unwrap_or(fields.maximum),
                minimum: board.int("skill_cost_min_sp").unwrap_or(-1),
                ..Default::default()
            };
            Ok(Skill {
                tree: prefabs.tree(log, AssetKind::Skill, key)?,
                ranges,
                class: part.class.clone(),
                fields,
                kind: s.skill_type,
                duration: s.duration,
                duration_type: s.duration_type,
                config: resolved.recovery,
                board,
                trigger,
                display: part
                    .display
                    .clone()
                    .map(|r| Arc::make_mut(&mut combat.searches).range(r)),
                other_roots,
                extra,
                retrigger,
                behaviours,
                state,
                discard,
            })
        });
        let active = active.and_then(|own| {
            every(own.into_iter().map(|(t, prefab)| {
                let origin = format!("squad[{}].{}", m.card, t.raw.source);
                let user = User {
                    log,
                    file,
                    path: &origin,
                };
                let radius = t.raw.blackboard.number("range_radius").unwrap_or(-1.);
                let range = reach(t.range.as_deref(), radius)?;
                let data = Assignment {
                    family: Family::Talent,
                    signal: Some(format!("{}.T.{}", m.character, t.def.key).into()), // 2BCA014
                    board: Arc::new(t.working.clone()),
                    range,
                };
                Arc::make_mut(&mut combat.searches).module = t.module;
                let ability = t.def.ability.as_ref().map(|a| {
                    let at = (Some(a.path_id), t.mode);
                    prefabs.add_ability(user, &t.asset, at, data.clone(), &mut combat, templates)
                });
                let ability = ability.transpose()?;
                talent(user, t, prefab, data, ability, &mut combat, templates)
            }))
        });
        Arc::make_mut(&mut combat.searches).module =
            parts.trait_ability.as_ref().map(|_| plan.modules.len());
        let own = graph.abilities.iter().find(|a| a.field == "_traitAbility");
        let source = if let Some(part) = &parts.trait_ability {
            if !prefabs.module_part(log, part)?.has_trait {
                return Err(log.refuse(&part.file, &part.path, Data("require a trait")));
            }
            Some((&part.key, None))
        } else {
            own.map(|a| (&m.character, Some(a.ability.path_id)))
        };
        let row = parameters.trait_candidate.as_ref();
        // 2B6C228–2B0: a nonempty prefabKey keeps the talent assignment above.
        if let Some((key, path)) = source.filter(|_| {
            row.and_then(|c| c.prefab_key.as_deref())
                .is_none_or(str::is_empty)
        }) {
            let origin = row.map_or_else(
                || format!("squad[{}].{}._traitAbility", m.card, m.character),
                |c| format!("squad[{}].{}", m.card, c.board.source),
            );
            let user = User {
                log,
                file,
                path: &origin,
            };
            let board = Arc::new(plan.trait_board.clone());
            combat.trait_board = Some(board.clone());
            let data = Assignment {
                family: Family::Attack, // 2B6D820 leaves Options.familyGroup at zero.
                signal: None,           // 2B6D824
                range: match plan.trait_range.as_deref() {
                    Some(id) => reach(Some(id), -1.)?,
                    None => RangeOptions {
                        id: None,
                        radius: -1.,
                    },
                },
                board,
            };
            result.own_trait.push(prefabs.add_ability(
                user,
                key,
                (path, None),
                data,
                &mut combat,
                templates,
            )?);
        } else if own.is_none() {
            // 2B5CE00: the row as it is, without what the talents and the flow make of it for a trait ability.
            combat.trait_board = row.map(|c| Arc::new(c.board.blackboard.clone()));
        }
        result.skill = skill.transpose()?;
        result.active = active?;
        if combat
            .abilities
            .iter()
            .any(|a| a.name == "MultiChargeRangedAttack")
            && !result.own_trait.first().is_some_and(|k| {
                own.is_some_and(|a| a.ability.path_id == combat.abilities[k.0].path)
            })
        {
            return Err(log.refuse(
                file,
                format!("squad[{}].{}._traitAbility", m.card, m.character),
                Data("charge attacks require the original counter component"),
            ));
        }
        // 3150A78 reads both scales from the final trait board, not the board of the heal.
        if let Some(board) = combat.trait_board.as_ref().filter(|_| graph.trait_heal) {
            for key in ["heal_scale", "ep_heal_ratio"] {
                if board
                    .number(key)
                    .is_some_and(|v| !crate::parts::buff::in_range(v))
                {
                    return Err(log.refuse(
                        file,
                        format!("squad[{}].{}.trait.blackboard[{key}]", m.card, m.character),
                        Data("require binary32 within FP range"),
                    ));
                }
            }
        }
        Arc::make_mut(&mut combat.searches).module = None;
        // _PreprocessEquip 2B6C188/198 processes talents before the trait.
        for part in &parts.talents {
            prefabs.module_part(log, part)?;
        }
        for part in plan
            .modules
            .iter()
            .map(|&i| &parts.talents[i])
            .chain(&parts.trait_ability)
        {
            combat
                .modules
                .push(prefabs.tree(log, AssetKind::Module, &part.key)?);
        }
        Ok((result, combat))
    }
}

/// The talent `t` with its `data`, whose `ability` the unit has by now.
pub(super) fn talent(
    user: User<'_>,
    t: &Mounted<'_>,
    prefab: &TalentPrefab,
    data: Assignment,
    ability: Option<ComponentKey>,
    combat: &mut Combat,
    templates: &mut Templates<'_>,
) -> Result<TalentSpec> {
    let trigger = prefab
        .trigger
        .as_ref()
        .map(|t| t.set_up(Arc::make_mut(&mut combat.searches)));
    if let Some(range) = &prefab.range {
        Arc::make_mut(&mut combat.searches).range(range.clone());
    }
    let grants = every(prefab.grants.iter().map(|requests| {
        every(requests.iter().map(|request| {
            let buff = templates.buffs.resolve(user, request)?;
            if let Some(name) = templates.buff_template(&buff, user) {
                templates.read(
                    &[(name, Subject { own: true })],
                    &buff.join(&t.raw.blackboard),
                    user,
                )?;
            }
            Ok(buff)
        }))
    }))?;
    Ok(TalentSpec {
        key: t.def.key.as_str().into(),
        path: combat.searches.path(t.def.path_id),
        trigger,
        grants,
        mode: t.mode,
        dummy: prefab.dummy,
        ability,
        class: prefab.class.clone(),
        raw: Arc::new(t.raw.blackboard.clone()),
        data,
    })
}
