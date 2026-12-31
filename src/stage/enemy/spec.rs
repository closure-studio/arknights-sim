//! An enemy in a battle: Enemy._AssignData 2B86780 joins what the data say to what the prefab has.
use super::{EnemyEntry, EnemySkill};
use crate::engine::{Attribute, RangeOptions};
use crate::entity::{Assignment, EnemySkillSpec, Family, Recovery};
use crate::parts::node::User;
use crate::read::Rule::Data;
use crate::read::{Result, every};
use crate::sort::legacy_sort;
use crate::stage::assembly::{attack_boards, enemy_talents};
use crate::stage::prefab::{Beside, EnemySkillPart, Graph};
use crate::stage::squad::{EnemySpec, Loader, executes, mode_radius, panel};
use crate::stage::talent::talent;
use std::collections::HashMap;
use std::sync::Arc;

/// _AssignSkill 2B8B54C: the place of each skill that the data have a row for, with the last such row, in
/// the order of the prefab. What is only in the data does nothing.
pub(super) fn bind<'d>(
    parts: &[EnemySkillPart],
    data: &'d [EnemySkill],
) -> Vec<(usize, &'d EnemySkill)> {
    let rows = data.iter().filter(|row| !row.prefab_key.is_empty());
    let rows: HashMap<_, _> = rows
        .map(|row| (row.prefab_key.to_lowercase(), row))
        .collect();
    let bound = parts.iter().enumerate();
    let bound = bound.filter_map(|(i, part)| Some((i, *rows.get(&part.key.to_lowercase())?)));
    bound.collect()
}

impl Loader<'_> {
    /// `entry` in a battle, with every buff that it can give there.
    pub(in crate::stage) fn enemy(&mut self, entry: &EnemyEntry) -> Result<EnemySpec> {
        let Self {
            log,
            file,
            prefabs,
            ranges,
            ..
        } = *self;
        let (data, prefab, key) = (&*entry.data, &*entry.prefab, &*entry.prefab_key);
        let graph: &Graph = prefabs.graph(log, key)?;
        let own = &data.parameters;
        let place = format!("{} {key}", entry.level_key);
        let reach = |id: Option<&str>, radius| {
            let known = id.is_none_or(|id| ranges.get(id).is_some());
            let options = RangeOptions {
                id: id.map(Arc::from),
                radius,
            };
            let missing = || {
                log.refuse(
                    file,
                    format!("{place}.range_id"),
                    Data("require nonempty grids"),
                )
            };
            known.then_some(options).ok_or_else(missing)
        };
        let radius = data.range_radius;
        let mounted = enemy_talents(graph, key, &own.talent);
        let talents = every(mounted.iter().map(|t| {
            // Two of the same mode or key are two.
            let i = graph
                .talents
                .iter()
                .position(|own| std::ptr::eq(own, t.def));
            let prefab = &prefabs.talents(key)[i.expect("one of its own")];
            let path = format!("{key}.{} ", t.def.key);
            let prefab = prefab
                .as_ref()
                .map_err(|why| log.broken(file, &path, why))?;
            let board = &t.working;
            let range = t.range.as_deref().filter(|id| !id.is_empty());
            let range = reach(range, board.number("range_radius").unwrap_or(radius))?;
            let data = Assignment {
                family: Family::Talent,
                signal: Some(format!("{key}.T.{}", t.def.key).into()), // 2BCA014
                board: Arc::new(board.clone()),
                range,
            };
            Ok((t, prefab, path, data))
        }));
        let skills = every(
            bind(&graph.enemy_skills, &own.skills)
                .into_iter()
                .map(|(i, row)| {
                    let part = &graph.enemy_skills[i];
                    let path = format!("{key}.{} ", part.key);
                    let prefab = &prefabs.enemy_skills(key)[i];
                    let prefab = prefab
                        .as_ref()
                        .map_err(|why| log.broken(file, &path, why))?;
                    let board = row
                        .board
                        .as_ref()
                        .map(|own| own.blackboard.clone())
                        .unwrap_or_default();
                    let family = if prefab.like_attack {
                        Family::Attack
                    } else {
                        Family::Skill
                    };
                    // 27AB784, with EnemyData.key, which is the prefab key. Without the switch it is the name alone.
                    let signal = match prefab.signals {
                        true => format!("{key}.{}", part.key),
                        false => part.key.clone(),
                    };
                    let data = Assignment {
                        family,
                        signal: Some(signal.into()),
                        range: reach(None, board.number("range_radius").unwrap_or(radius))?,
                        board: Arc::new(board),
                    };
                    Ok((part, prefab, row, path, data))
                }),
        );
        let (talents, skills) = (talents?, skills?);
        let mut beside = Vec::new();
        for (part, _, _, path, data) in &skills {
            beside.push(Beside {
                path_id: part.ability.path_id,
                path: path.clone(),
                data: data.clone(),
            });
        }
        for (t, _, path, data) in &talents {
            beside.extend(t.def.ability.as_ref().map(|ability| Beside {
                path_id: ability.path_id,
                path: path.clone(),
                data: data.clone(),
            }));
        }
        let options = |i| {
            // GetAttackBlackboard 2B8C164.
            let mut board = crate::engine::Blackboard::default();
            attack_boards(&mounted, i).for_each(|own| board.assign(&own.blackboard));
            let radius = mode_radius(prefab.class.mode_radius(i, &board, radius), &board);
            (Arc::new(board), RangeOptions { id: None, radius })
        };
        // Those of a class that asks an ability itself (the talents of a TraceTargetEnemy).
        let refers = every(prefab.refers.iter().map(|id| {
            let Some(id) = id else {
                return Ok(None);
            };
            let own = beside.iter().position(|own| own.path_id == *id);
            let rule = Data(
                "require the talent or the skill with the ability that this enemy asks itself",
            );
            let missing = || {
                log.refuse(
                    file,
                    format!("{place}.{}", prefab.class.refers().join(", ")),
                    rule,
                )
            };
            own.map(Some).ok_or_else(missing)
        }))?;
        self.templates.modes.clear();
        self.templates.animation = Some(Default::default());
        let templates = &mut self.templates;
        let mut combat = prefabs.combat(log, key, None, options, Some(templates), beside)?;
        let refers = refers
            .into_iter()
            .map(|own| own.map(|i| combat.assigned[i].0));
        combat.refers = refers.collect();
        // _GetDefaultModeIndex 2B8BF44: the last root talent that names one decides.
        let modes = graph.modes.len();
        let named = mounted.iter().rev().find_map(|t| t.def.default_mode);
        combat.default_mode = named.filter(|&i| i < modes).unwrap_or(0);
        let default = &combat.modes[combat.default_mode].data;
        combat.common_radius =
            prefab
                .class
                .mode_radius(combat.default_mode, &default.board, radius);
        executes(
            log,
            &combat,
            combat.default_mode,
            &format!("{place}.default"),
            file,
        )?;
        let mut assigned = combat.assigned.clone().into_iter().map(|(part, _)| part);
        let skills = every(skills.into_iter().map(|(part, prefab, row, _, data)| {
            let trigger = prefab.trigger.as_ref();
            let limit = (prefab.limit >= 0).then_some(prefab.limit);
            Ok(Arc::new(EnemySkillSpec {
                path: part.path_id,
                class: prefab.class.clone(),
                behaviours: prefab.behaviours.clone(),
                key: part.key.as_str().into(),
                ability: assigned.next().expect("one for each skill"),
                trigger: trigger.map(|own| own.set_up(Arc::make_mut(&mut combat.searches))),
                mode: part.mode,
                ranged: prefab.families & 1 != 0,
                melee: prefab.families & 2 != 0,
                asks_parents: prefab.asks_parents,
                limit,
                resets_main: prefab.resets_main,
                waits_first: prefab.waits_first,
                initial: if prefab.initial >= 0. {
                    prefab.initial
                } else {
                    row.init_cooldown
                },
                ignores_silence: prefab.ignores_silence,
                immune_stun: prefab.immune_stun,
                priority: row.priority,
                cooldown: row.cooldown,
                cost: row.sp_cost,
                board: data.board,
            }))
        }))?;
        // 2B8BAF8, after all of them have their data: the most important first.
        let mut skills = skills;
        legacy_sort(&mut skills, |a, b| b.priority.cmp(&a.priority));
        combat.enemy_skills = skills;
        let talents = every(talents.into_iter().map(|(t, prefab, path, data)| {
            let ability = t.def.ability.as_ref();
            let ability = ability.map(|_| assigned.next().expect("one for each ability"));
            let user = User {
                log,
                file,
                path: &path,
            };
            talent(user, t, prefab, data, ability, &mut combat, templates)
        }))?;
        templates
            .animation
            .take()
            .unwrap()
            .check(log, prefabs, key, None, &combat)?;
        for (place, mode) in std::mem::take(&mut templates.modes) {
            executes(log, &combat, mode, &place, file)?;
        }
        let volume = data.block_volume.filter(|&v| v >= 0);
        // _GenerateSpData 2B86B80, then Entity.Init 27BCC84 uses the time slot for the clock.
        let sp = data
            .sp
            .as_ref()
            .map(|sp| Recovery::from_data(sp, &Default::default(), false));
        let mut panel = panel(data.attributes);
        if let Some(sp) = sp {
            let rate = Attribute::SpRecovery;
            panel.set(rate, rate.clamp(sp.increments[0]));
        }
        Ok(EnemySpec {
            name: prefab.name,
            dynamics: vec![],
            class: Arc::clone(&prefab.class),
            side: prefab.side,
            panel,
            volume: volume.unwrap_or(prefab.volume),
            sp,
            talents,
            combat,
        })
    }
}
