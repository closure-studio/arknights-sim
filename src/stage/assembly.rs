//! A preview and a deployment traverse the same ordered components and use the same assignments.
use super::enemy::EnemyParameters;
use super::parameters::{Board, CandidateParameters, MemberParameters, PartPrefab, Source};
use super::prefab::{Ability, EnemySkillPart, Graph, PrefabData, Talent, UnitAbility, UnitMode};
use super::{GameData, Member, SkillConfig};
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::parts::buff::BuffTable;
use crate::parts::node::User;
use crate::read::Rule::Enemies;
use crate::read::{Failure, Faults, LoadError, Log};
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub enum UnitRef<'a> {
    Member(&'a Member),
    Enemy { key: &'a str, level: i32 },
    StageEnemy { stage_id: &'a str, key: &'a str },
}
#[derive(Clone, Debug, PartialEq)]
pub enum Parameters {
    Member(Box<MemberParameters>),
    Enemy(EnemyParameters),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    pub key: String,
    pub value: BlackboardValue,
    pub source: Source,
}
#[derive(Debug, PartialEq)]
pub struct SlotParameters {
    pub received: Vec<Parameter>,
}
#[derive(Debug)]
pub struct AssembledMode<'a> {
    pub definition: &'a UnitMode,
    pub combat: Option<SlotParameters>,
    pub attack: Option<SlotParameters>,
    pub general: Vec<SlotParameters>,
    pub range_id: Option<String>,
    pub unsupported: Option<LoadError>,
}
#[derive(Debug)]
pub struct AssembledTalent<'a> {
    pub definition: &'a Talent,
    pub received: Vec<Parameter>,
}
#[derive(Debug)]
pub struct Assembly<'a> {
    pub parameters: Parameters,
    pub skill: Option<SkillConfig>,
    pub modes: Vec<AssembledMode<'a>>,
    pub talents: Vec<AssembledTalent<'a>>,
    pub abilities: &'a [UnitAbility],
    pub unresolved: Vec<Failure>,
}

pub(super) struct Mounted<'a> {
    pub def: &'a Talent,
    pub module: Option<usize>,
    pub asset: String,
    pub mode: Option<usize>,
    pub raw: Board,
    pub working: Blackboard,
    pub range: Option<String>,
}
#[derive(Default)]
pub(super) struct AssignmentPlan<'a> {
    pub skin: Option<Box<super::prefab::FighterData>>,
    /// Part indices in allocation order, before talent filtering and hierarchy sorting.
    pub modules: Vec<usize>,
    pub talents: Vec<Mounted<'a>>,
    pub skill: Blackboard,
    pub selected: Option<super::skill::ResolvedSkill<'a>>,
    pub skill_range: Option<String>,
    pub radius: f32,
    pub default_mode: usize,
    pub default_range: Option<String>,
    pub trait_board: Blackboard,
    pub trait_range: Option<String>,
    pub ranges: crate::entity::ModeRanges,
    pub mode_boards: Vec<Arc<Blackboard>>,
}

/// 2B6C584–5B0: the trait writes last. Selection by rank happened before this lookup.
impl MemberParameters {
    pub(super) fn keyed(&self, key: &str) -> Option<&CandidateParameters> {
        self.talents
            .iter()
            .chain(&self.trait_candidate)
            .rev()
            .find(|c| c.prefab_key.as_deref() == Some(key))
    }
}

struct Mount<'a> {
    def: &'a Talent,
    module: Option<usize>,
    asset: String,
    mode: Option<usize>,
    key: String,
    order: Vec<usize>,
}

/// Enemy._AssignTalent 2B8BB24: every talent that its board does not switch off, whether that names it or not.
pub(super) fn enemy_talents<'a>(graph: &'a Graph, key: &str, board: &Board) -> Vec<Mounted<'a>> {
    let talents = graph.talents.iter().filter_map(|def| {
        let working = board.blackboard.talent(&def.key);
        if working.truth("enemy_talent_disabled") == Some(true) {
            return None;
        }
        let raw = Board {
            blackboard: working.clone(),
            source: board.source.clone(),
        };
        Some(Mounted {
            def,
            module: None,
            asset: key.to_owned(),
            mode: def.mode,
            raw,
            range: working.text("range_id").map(str::to_owned),
            working,
        })
    });
    talents.collect()
}

/// What the talents give to the attack of the mode `i` (2A87044): the data row, never the copy scaled for the
/// ability of the talent.
pub(super) fn attack_boards<'t>(
    talents: &'t [Mounted<'_>],
    i: usize,
) -> impl Iterator<Item = Board> + 't {
    let feeds = move |t: &&Mounted<'_>| {
        t.mode.is_none_or(|j| j == i) && t.def.attack_index.as_ref().is_some_and(|m| m.feeds(i))
    };
    talents.iter().filter(feeds).map(|t| Board {
        source: t.raw.source.clone(),
        blackboard: t.raw.blackboard.attack(),
    })
}

/// 2FDB1E4–710: the per-mode name scan has no validModeIndices gate. Only after a miss
/// do we choose a new parent. Children appended to the same parent retain part order.
fn mounts<'a>(
    prefabs: &'a PrefabData,
    graph: &'a Graph,
    log: &Log,
    key: &str,
    parts: &[PartPrefab],
    modules: &mut Vec<usize>,
) -> Vec<Mount<'a>> {
    let mut list: Vec<_> = graph
        .talents
        .iter()
        .map(|t| Mount {
            def: t,
            module: None,
            asset: key.into(),
            mode: t.mode,
            key: t.key.clone(),
            order: t.order.clone(),
        })
        .collect();
    let mut children = std::collections::BTreeSet::new();
    for (part, p) in parts.iter().enumerate() {
        let Ok(Some((def, _))) = prefabs.module_talent(log, Some(p)) else {
            continue;
        };
        let valid = |mode: Option<usize>| {
            p.modes.is_empty() || p.modes.contains(&mode.map_or(-1, |i| i as i32))
        };
        let mut parents = Vec::new();
        for local in [false, true] {
            for t in &graph.talents {
                if t.object == p.original
                    && (if local {
                        t.mode.is_some()
                    } else {
                        valid(t.mode)
                    })
                {
                    parents.push((t.parent.clone(), t.mode));
                }
            }
        }
        let new_name = format!(
            "e{}",
            p.original.strip_suffix("_root").unwrap_or(&p.original)
        );
        if parents.is_empty() {
            if p.original.ends_with("_root") {
                parents.push((graph.direction.clone(), None));
            } else {
                for (i, parent) in graph.bodies.iter().enumerate() {
                    if valid(Some(i))
                        && !graph
                            .talents
                            .iter()
                            .any(|t| t.mode == Some(i) && t.object == new_name)
                    {
                        parents.push((parent.clone(), Some(i)));
                    }
                }
            }
        }
        for (mut parent, mode) in parents {
            if !children.insert((parent.clone(), new_name.clone()))
                || graph
                    .talents
                    .iter()
                    .any(|t| t.parent == parent && t.object == new_name)
            {
                continue;
            }
            parent.push(usize::MAX);
            let key = if def.explicit_key {
                def.key.clone()
            } else {
                new_name.clone()
            };
            // 2FDBE6C/2FDBF7C instantiate once per successful replacement or addition.
            let module = modules.len();
            modules.push(part);
            list.push(Mount {
                def,
                module: Some(module),
                asset: p.key.clone(),
                mode,
                key,
                order: parent,
            });
        }
    }
    list.sort_by(|a, b| a.order.cmp(&b.order));
    list
}

fn receive(boards: &[Board], prefix: &str) -> Vec<Parameter> {
    let mut merged = Blackboard::default();
    for b in boards {
        merged.assign(&b.blackboard);
    }
    if !prefix.is_empty() {
        merged = merged.project(prefix);
    }
    merged
        .entries()
        .iter()
        .map(|(key, value)| {
            let full = format!("{prefix}{key}");
            let board = boards
                .iter()
                .rev()
                .find(|b| b.blackboard.has(&full))
                .expect("the key came from a board");
            Parameter {
                key: key.clone(),
                value: value.clone(),
                source: board.source.clone(),
            }
        })
        .collect()
}

impl<'a> AssignmentPlan<'a> {
    fn member(
        &mut self,
        p: &MemberParameters,
        prefabs: &'a PrefabData,
        graph: &'a Graph,
        log: &Log,
        m: &Member,
        parts: &[PartPrefab],
    ) {
        let all = mounts(prefabs, graph, log, &m.character, parts, &mut self.modules);
        // 2B6D318 looks up each mounted component; unused candidate keys have no consumer.
        let row = p.skill.as_ref();
        let skill = row.and_then(|s| prefabs.skill(log, s.prefab_key.as_deref()?));
        let mut external = Blackboard::default();
        for t in &all {
            let Some(c) = p.keyed(&t.key) else { continue };
            let d = t.def;
            if t.mode.is_none() {
                if let Some(i) = d.default_mode.filter(|&i| i < graph.modes.len()) {
                    self.default_mode = i;
                }
                if d.influence && d.raw
                    || prefabs
                        .talent_class(&t.asset, d)
                        .is_some_and(|class| class.use_incoming())
                {
                    external.import(&c.board.blackboard, "skill@", true, true);
                }
            }
            if let Some(s) = c.range_id.as_ref().filter(|s| {
                d.override_default && (t.mode.is_none() || d.cross_mode) && !s.is_empty()
            }) {
                self.default_range = Some(s.clone());
            }
        }
        if let Some(i) = skill
            .and_then(|s| s.default_mode)
            .filter(|&i| i < graph.modes.len())
        {
            self.default_mode = i;
        }
        if let Some(row) = row {
            self.skill = row.board.blackboard.clone();
            self.skill.assign(&external);
            self.radius = self.skill.number("ability_range_radius").unwrap_or(-1.);
            let mut range = None;
            for f in &graph.flow {
                f.apply(p, 1, "", &row.board.blackboard, &mut self.skill, &mut range);
            }
            self.skill_range = range
                .filter(|s| !s.is_empty())
                .or_else(|| row.range_id.clone());
            if let Some(n) = self.skill.number("duration").filter(|&n| {
                skill.is_some_and(|s| s.writes_duration)
                    && !self.skill.has("attack@duration")
                    && Fp::from_float(n) > Fp::from(0)
            }) {
                self.skill
                    .put("attack@duration", BlackboardValue::Number(n));
            }
        }
        if let (Some(row), Some(skill)) = (row, skill) {
            self.ranges.index = skill.range.index;
            self.ranges.extra.clone_from(&skill.range.extra);
            self.ranges.usage = skill.usage;
            self.ranges.skill.clone_from(&row.range_id);
        }
        for mode in 0..graph.modes.len() {
            let range = all.iter().filter(|t| t.mode == Some(mode)).find_map(|t| {
                let c = p.keyed(&t.key)?;
                if !t.def.skills.is_empty() && !t.def.skills.contains(&m.skill) {
                    return None;
                }
                let overrides = c
                    .board
                    .blackboard
                    .number("talent_override_rangeid_flag")
                    .map_or(t.def.override_parent, |v| v > 0.);
                c.range_id.clone().filter(|id| overrides && !id.is_empty())
            });
            self.ranges
                .fallback
                .push(range.or_else(|| self.default_range.clone()));
        }
        for t in all {
            let d = t.def;
            let Some(c) = p.keyed(&t.key) else { continue };
            if !d.skills.is_empty() && !d.skills.contains(&m.skill) {
                continue;
            }
            let (working, range) = self.talent(p, graph, d, &t.key, t.mode, c);
            self.talents.push(Mounted {
                def: d,
                module: t.module,
                asset: t.asset,
                mode: t.mode,
                raw: c.board.clone(),
                working,
                range,
            });
        }
        let raw = p
            .trait_candidate
            .as_ref()
            .map(|c| c.board.blackboard.clone())
            .unwrap_or_default();
        self.trait_board = raw.clone();
        for t in self.talents.iter().filter(|t| t.mode.is_none()) {
            if let Some(class) = prefabs.talent_class(&t.asset, t.def) {
                class.process_trait(&t.raw.blackboard, &mut self.trait_board);
            }
        }
        let mut range = None;
        for f in &graph.flow {
            f.apply(p, 2, "", &raw, &mut self.trait_board, &mut range);
        }
        self.trait_range = range.filter(|s| !s.is_empty());
    }
    pub(super) fn talent(
        &self,
        p: &MemberParameters,
        graph: &Graph,
        d: &Talent,
        key: &str,
        mode: Option<usize>,
        c: &CandidateParameters,
    ) -> (Blackboard, Option<String>) {
        let raw = &c.board.blackboard;
        let mut working = raw.clone();
        if p.skill.is_some()
            && d.scaled
            && mode.is_none_or(|i| d.scale_modes.is_empty() || d.scale_modes.contains(&(i as i32)))
        {
            working.scale_talent(&self.skill, d.scale_keys.as_deref());
        }
        working.import(&self.skill, "talent@", d.numbers, d.strings);
        let borrow = d.borrow_range
            && self
                .skill
                .number("talent_range_flag")
                .is_some_and(|v| v > 0.);
        let range = self
            .ranges
            .skill
            .as_deref()
            .filter(|id| borrow && !id.is_empty())
            .or_else(|| c.range_id.as_deref().filter(|id| !id.is_empty()))
            .or_else(|| mode.and_then(|m| self.ranges.get(m, 1)))
            .or(self.default_range.as_deref());
        if let Some(id) = range.filter(|_| d.write_range) {
            working.put("projectile_range", BlackboardValue::String(id.into()));
        }
        let mut delta = None;
        for f in &graph.flow {
            f.apply(p, 0, key, raw, &mut working, &mut delta);
        }
        (
            working,
            delta
                .filter(|id| !id.is_empty())
                .or_else(|| range.map(str::to_owned)),
        )
    }
}

impl<'a> Assembly<'a> {
    pub(super) fn member(
        prefabs: &'a PrefabData,
        buffs: &BuffTable,
        m: &Member,
        p: MemberParameters,
        parts: &[PartPrefab],
        skin: Option<&str>,
    ) -> (Self, AssignmentPlan<'a>) {
        let log = Log::default();
        let mut plan = AssignmentPlan::default();
        if let Ok(graph) = prefabs.graph(&log, &m.character) {
            plan.skin = skin.and_then(|id| prefabs.dressed(&log, &m.character, id).ok());
            plan.member(&p, prefabs, graph, &log, m, parts);
        }
        let skill = p.skill.as_ref().and_then(|s| {
            let path = format!("{} ", s.board.source);
            let user = User {
                log: &log,
                file: prefabs.manifest(),
                path: &format!("{}.{}", m.character, s.board.source),
            };
            let resolve = |request: &_| buffs.resolve(user, request);
            let (resolved, preview) =
                Faults::read(|f| super::skill::ResolvedSkill::read(f, &log, prefabs, s, &resolve))
                    .map_err(|why| prefabs.broken(&log, &m.character, &path, &why))
                    .ok()??;
            plan.selected = Some(resolved);
            Some(preview)
        });
        let mut unit = Self::new(
            prefabs,
            &m.character,
            Parameters::Member(Box::new(p)),
            &mut plan,
            log,
        );
        unit.skill = skill;
        (unit, plan)
    }

    fn enemy(prefabs: &'a PrefabData, p: EnemyParameters) -> Self {
        let key = p.prefab_key.clone();
        let log = Log::default();
        let mut plan = AssignmentPlan::default();
        if let Ok(graph) = prefabs.graph(&log, &key) {
            for s in &p.skills {
                let same = |own: &EnemySkillPart| own.key.eq_ignore_ascii_case(&s.prefab_key);
                if !graph.enemy_skills.iter().any(same) {
                    prefabs.reject(
                        &log,
                        &key,
                        &format!("skills[{}]", s.prefab_key),
                        Enemies("require its EnemySkill component"),
                    );
                }
            }
            plan.talents = enemy_talents(graph, &key, &p.talent);
        }
        Self::new(prefabs, &key, Parameters::Enemy(p), &mut plan, log)
    }

    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        plan: &mut AssignmentPlan<'a>,
        log: Log,
    ) -> Self {
        let mut modes = Vec::new();
        let mut talents = Vec::new();
        let mut abilities: &[UnitAbility] = &[];
        if let Ok(graph) = prefabs.graph(&log, key) {
            if plan.skin.is_none() {
                prefabs.missing_animation(&log, key);
            }
            abilities = &graph.abilities;
            let member = match &parameters {
                Parameters::Member(p) => Some(p),
                _ => None,
            };
            let skill = member
                .and_then(|p| p.skill.as_ref())
                .zip(plan.selected.as_ref().map(|s| s.prefab));
            let checked = prefabs.check_modes(key, graph, plan.skin.as_deref());
            for (i, (definition, unsupported)) in graph.modes.iter().zip(checked).enumerate() {
                let mut boards: Vec<_> = attack_boards(&plan.talents, i).collect();
                if let Some((s, _)) = skill.filter(|(_, d)| d.feeds(i)) {
                    boards.push(Board {
                        source: s.board.source.clone(),
                        blackboard: plan.skill.attack(),
                    });
                }
                let mut board = Blackboard::default();
                for b in &boards {
                    board.assign(&b.blackboard);
                }
                plan.mode_boards.push(Arc::new(board));
                let slot = |a: &Arc<Ability>| SlotParameters {
                    received: receive(&boards, &a.blackboard_prefix),
                };
                let range_id = plan.ranges.get(i, 2).map(str::to_owned);
                modes.push(AssembledMode {
                    definition,
                    combat: definition.combat.as_ref().map(slot),
                    attack: definition.attack.as_ref().map(slot),
                    general: definition.general.iter().map(slot).collect(),
                    range_id,
                    unsupported,
                });
            }
            for t in &plan.talents {
                let prefix = t.def.ability.as_ref().map_or("", |a| &a.blackboard_prefix);
                let board = Board {
                    source: t.raw.source.clone(),
                    blackboard: t.working.clone(),
                };
                talents.push(AssembledTalent {
                    definition: t.def,
                    received: receive(&[board], prefix),
                });
            }
        }
        Self {
            parameters,
            skill: None,
            modes,
            talents,
            abilities,
            unresolved: log.failures(),
        }
    }
}

impl GameData {
    pub fn assemble<'a>(
        &self,
        prefabs: &'a PrefabData,
        unit: UnitRef<'_>,
    ) -> Result<Assembly<'a>, LoadError> {
        Log::load(|log| {
            Ok(match unit {
                UnitRef::Member(m) => {
                    let row = self.members.convert(
                        log,
                        m,
                        &self.members.character_file,
                        Default::default(),
                    )?;
                    Assembly::member(
                        prefabs,
                        &self.buffs,
                        m,
                        row.parameters,
                        &row.prefabs.talents,
                        row.skin.as_deref(),
                    )
                    .0
                }
                UnitRef::Enemy { key, level } => {
                    let own = self.enemy_parameters(log, key, level)?;
                    Assembly::enemy(prefabs, own.parameters)
                }
                UnitRef::StageEnemy { stage_id, key } => {
                    let own = self.stage_enemy_parameters(log, stage_id, key)?;
                    Assembly::enemy(prefabs, own.parameters)
                }
            })
        })
    }
}
