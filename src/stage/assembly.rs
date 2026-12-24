use super::blackboard::{Blackboard, BlackboardValue, addressed};
use super::parameters::{
    Board, CandidateParameters, EnemyParameters, EnemySkill, MemberParameters, PartPrefab,
    SkillParameters, Source,
};
use super::prefab::{Ability, PrefabData, SkillPrefab, Talent, UnitAbility, UnitMode};
use super::read::{Result, unsupported};
use super::skill::Beside;
use super::{GameData, LoadError, Member, SkillConfig};
use crate::engine::Fp;
use std::sync::Arc;

/// A true value removes an enemy talent (2B8BB24).
const DISABLED: &str = "enemy_talent_disabled";

#[derive(Clone, Copy, Debug)]
pub enum UnitRef<'a> {
    Member(&'a Member),
    /// An enemy database entry at one level.
    Enemy {
        key: &'a str,
        level: i32,
    },
    /// An enemy as `enemyDbRefs[]` of a stage configures it.
    StageEnemy {
        stage_id: &'a str,
        key: &'a str,
    },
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

/// What Ability.SetData gives a slot (2BCA558), after the ability's own prefix (2689814).
#[derive(Debug, PartialEq)]
pub struct SlotParameters {
    pub received: Vec<Parameter>,
}

#[derive(Debug)]
pub struct AssembledMode<'a> {
    pub definition: &'a UnitMode,
    /// `None` is an empty slot.
    pub combat: Option<SlotParameters>,
    pub attack: Option<SlotParameters>,
    /// What each of `definition.general` receives.
    pub general: Vec<SlotParameters>,
    /// The range that the selected skill gives the mode, whether it is active or not, else that of a
    /// talent below it (2B61D00); `None` leaves it the unit's own.
    pub range_id: Option<String>,
    /// The first component or resource that keeps a run with a squad from executing the mode.
    /// It covers only the prefab. `Run::load` applies the same rules in another order, so it may name
    /// another one, and also judges the unit's own settings, such as a member's active
    /// talents and slot boards, or an enemy's attack time.
    pub unsupported: Option<LoadError>,
}

/// A talent component the unit's parameters switch on.
#[derive(Debug)]
pub struct AssembledTalent<'a> {
    pub definition: &'a Talent,
    /// The board of its key as `definition.ability` receives it, after that ability's own prefix
    /// (2689814); without an ability, as the component itself does.
    pub received: Vec<Parameter>,
}

/// The configuration of one unit. It holds no battle state, so equal units may share it.
#[derive(Debug)]
pub struct Assembly<'a> {
    pub parameters: Parameters,
    /// The selected skill, unless `unresolved` names what a battle cannot cast.
    pub skill: Option<SkillConfig>,
    /// In `_modes` order; empty without a usable unit prefab.
    pub modes: Vec<AssembledMode<'a>>,
    pub talents: Vec<AssembledTalent<'a>>,
    /// Abilities of the unit outside its modes. Each keeps every mode unsupported, unless it is the
    /// `_traitAbility` or a common ability of an operator that a run executes.
    pub abilities: &'a [UnitAbility],
    /// Every missing resource, unsupported setting and parameter without a receiver, by location.
    pub unresolved: Vec<LoadError>,
}

/// Merges boards in order. Each entry keeps the source that assigned it last.
fn receive(boards: &[Board], prefix: &str) -> Vec<Parameter> {
    let mut merged = Blackboard::default();
    for board in boards {
        merged.assign(&board.blackboard);
    }
    if !prefix.is_empty() {
        merged = merged.project(prefix);
    }
    let parameter = |(key, value): &(String, BlackboardValue)| {
        let full = format!("{prefix}{key}");
        let mut last = boards.iter().rev();
        let board = last.find(|b| b.blackboard.get(&full).is_some());
        Parameter {
            key: key.clone(),
            value: value.clone(),
            source: board.expect("a merged key has a board").source.clone(),
        }
    };
    merged.entries().iter().map(parameter).collect()
}

fn attack(board: &Board) -> Board {
    Board {
        source: board.source.clone(),
        blackboard: board.blackboard.attack(),
    }
}

/// The attack entries of a skill, with the duration that it may write to them (2A51934-A30):
/// positive as FP, unless the board has an `attack@duration` in any case.
fn skill_attack(skill: &SkillParameters, prefab: &SkillPrefab) -> Board {
    let own = &skill.board.blackboard;
    let mut board = attack(&skill.board);
    if let (true, Some(BlackboardValue::Number(n)), None) = (
        prefab.writes_duration,
        own.get("duration"),
        own.get("attack@duration"),
    ) {
        let value = Fp::from_float(*n);
        if value > Fp::from(0) {
            let value = BlackboardValue::Number(value.as_float());
            board.blackboard.put("duration".into(), value);
        }
    }
    board
}

impl CandidateParameters {
    /// Its `rangeId`, if the mode above the talent takes it for its own (2A78B54).
    pub(super) fn attack_range(&self) -> Option<&str> {
        let flag = self.board.blackboard.get("talent_override_rangeid_flag");
        let set = matches!(flag, Some(BlackboardValue::Number(n)) if *n > 0.);
        self.range_id.as_deref().filter(|id| set && !id.is_empty())
    }
}

impl MemberParameters {
    /// Character._PreprocessTalents (2B6C2C8): a trait with a prefab key counts as a talent.
    pub(super) fn keyed(&self, key: &str) -> impl Iterator<Item = &CandidateParameters> {
        let all = self.talents.iter().chain(&self.trait_candidate);
        all.filter(move |c| c.prefab_key.as_deref() == Some(key))
    }
}

impl Parameters {
    /// What the tables have for a talent component; those of an enemy have no candidates.
    fn candidate(&self, talent: &Talent) -> Option<&CandidateParameters> {
        match self {
            Self::Member(p) => p.keyed(&talent.key).next(),
            Self::Enemy(_) => None,
        }
    }

    /// The board of a talent component, or `None` if the component stays off.
    fn talent(&self, talent: &Talent) -> Option<Board> {
        match self {
            // Character._AssignTalents (2B6D19C).
            Self::Member(p) => {
                let skill = p.skill.as_ref().map_or(-1, |s| s.index);
                let mut candidates = p.keyed(&talent.key);
                let on = talent.skills.is_empty() || talent.skills.contains(&skill);
                let mut board = candidates.next().filter(|_| on)?.board.clone();
                // BasicTalent._CreateBlackboard (2A77F20, 2A78C5C); without the key it is 1.
                let skill = p.skill.as_ref().filter(|_| talent.scaled);
                let scale = skill.and_then(|s| s.board.blackboard.get("talent_scale"));
                if let Some(BlackboardValue::Number(scale)) = scale {
                    board.blackboard = board.blackboard.scaled(*scale);
                }
                Some(board)
            }
            // Enemy._AssignTalent (2B8BB24): a talent without entries is still on.
            Self::Enemy(p) => {
                let blackboard = p.talent.blackboard.talent(&talent.key);
                let source = p.talent.source.clone();
                match blackboard.get(DISABLED) {
                    Some(BlackboardValue::Number(n)) if *n != 0. => None,
                    _ => Some(Board { source, blackboard }),
                }
            }
        }
    }
}

impl<'a> Assembly<'a> {
    /// With `part`, that of the module which adds a talent.
    pub(super) fn member(
        prefabs: &'a PrefabData,
        m: &Member,
        p: MemberParameters,
        part: Option<&PartPrefab>,
    ) -> (Self, Beside) {
        let mut unresolved = Vec::new();
        let added = prefabs.module_talent(part);
        let added = added.map_err(|error| unresolved.push(error)).ok().flatten();
        let added = added.map(|(talent, _)| talent);
        if let Ok(graph) = prefabs.graph(&m.character) {
            if let (Some(talent), Some(part)) = (added, part) {
                let mut fail = |field: &str, rule| {
                    let field = format!("{} {} {field}", part.path, part.key);
                    unresolved.push(unsupported(&part.file, &field, rule));
                };
                let mut own = p.keyed(&talent.key);
                // With the key of another one the part would take its place (2FDBE6C).
                if graph.talents.iter().any(|t| t.key == talent.key) {
                    fail("key", "require a key that no talent of the operator has");
                }
                match own.next() {
                    None => fail("key", "require the prefab key of its candidate"),
                    Some(own) if !attack(&own.board).blackboard.entries().is_empty() => {
                        fail("blackboard", "require no entry for the attack");
                    }
                    Some(_) => {}
                }
            }
            for candidate in p.talents.iter().chain(&p.trait_candidate) {
                let Some(key) = &candidate.prefab_key else {
                    continue;
                };
                if !added
                    .into_iter()
                    .chain(&graph.talents)
                    .any(|t| t.key == *key)
                {
                    unresolved.push(prefabs.reject(
                        &m.character,
                        &format!("{} prefabKey {key}", candidate.board.source),
                        "require a talent component with this key",
                    ));
                }
            }
            for talent in added.into_iter().chain(&graph.talents) {
                let mut fail = |field, rule| {
                    let field = format!("talent [0,{}].{field}", talent.path_id);
                    unresolved.push(prefabs.reject(&m.character, &field, rule));
                };
                let keyed = p.keyed(&talent.key).count();
                let skill = p.skill.as_ref().filter(|_| keyed > 0);
                if keyed > 1 {
                    fail("key", "require one talent or trait per prefab key");
                }
                if let Some(switch) = talent.skill_switch.filter(|_| skill.is_some()) {
                    fail(switch, "require 0 beside a skill");
                }
                // The key that 2A78C5C prefers scales the distance to one.
                let delta = skill.and_then(|s| s.board.blackboard.get("scale_delta_to_one"));
                if talent.scaled && delta.is_some() {
                    fail(
                        "_applyTalentScale",
                        "require a skill without scale_delta_to_one",
                    );
                }
            }
        }
        let config = p.skill.as_ref();
        let config = config.map(|s| {
            SkillConfig::read(prefabs, s).map_err(|(field, rule)| {
                let field = format!("{} {field}", s.board.source);
                prefabs.reject(&m.character, &field, rule)
            })
        });
        let config = config.transpose().map_err(|e| unresolved.push(e));
        let config = config.unwrap_or(None);
        let (skill, beside) = config.unzip();
        let parameters = Parameters::Member(Box::new(p));
        let unit = Self {
            skill,
            ..Self::new(prefabs, &m.character, parameters, added, unresolved)
        };
        (unit, beside.unwrap_or_default())
    }

    fn enemy(prefabs: &'a PrefabData, p: EnemyParameters) -> Self {
        let key = p.prefab_key.clone();
        // EnemySkill.AssignData (27AB648) passes the row's board to the ability of the component
        // with its key.
        let component = |skill: &EnemySkill| {
            let field = format!("skills[{}]", skill.prefab_key);
            let rule = "require its EnemySkill component, which the reader does not resolve";
            prefabs.reject(&key, &field, rule)
        };
        let mut unresolved: Vec<_> = p.skills.iter().map(component).collect();
        if let Ok(graph) = prefabs.graph(&key) {
            for (entry, _) in p.talent.blackboard.entries() {
                if !graph
                    .talents
                    .iter()
                    .any(|t| addressed(entry, &t.key).is_some())
                {
                    unresolved.push(prefabs.reject(
                        &key,
                        &format!("{} key {entry}", p.talent.source),
                        "require a talent component that receives this entry",
                    ));
                }
            }
        }
        Self::new(prefabs, &key, Parameters::Enemy(p), None, unresolved)
    }

    /// With the talent that a module has `added`.
    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        added: Option<&'a Talent>,
        mut unresolved: Vec<LoadError>,
    ) -> Self {
        let graph = match prefabs.graph(key) {
            Ok(graph) => graph,
            Err(error) => {
                unresolved.insert(0, error);
                return Self {
                    parameters,
                    skill: None,
                    modes: Vec::new(),
                    talents: Vec::new(),
                    abilities: &[],
                    unresolved,
                };
            }
        };
        unresolved.extend(prefabs.missing_animation(key));
        // That of the module comes first (94-p56c #1050651-58).
        let active: Vec<(&Talent, Board)> = added
            .into_iter()
            .chain(&graph.talents)
            .filter_map(|t| Some((t, parameters.talent(t)?)))
            .collect();
        // A run rejects an enemy that its stage does not admit, whatever the mode.
        let unsupported = |mode| match &parameters {
            Parameters::Member(_) => prefabs.check_mode(key, mode, true).err(),
            Parameters::Enemy(_) => {
                let combat = prefabs.check_mode(key, mode, false);
                combat.and_then(|()| prefabs.admit_enemy(key)).err()
            }
        };
        let skill = match &parameters {
            Parameters::Member(p) => p.skill.as_ref(),
            Parameters::Enemy(_) => None,
        };
        let skill = skill.and_then(|s| Some((s, prefabs.skill(s.prefab_key.as_deref()?)?)));
        // Character.GetAttackBlackboard (2B676E0), Enemy.GetAttackBlackboard (2B8C164).
        let slot = |ability: &Arc<Ability>, mode: usize| {
            let feeding = active
                .iter()
                .filter(|(t, _)| t.attack_modes.contains(&mode));
            let mut boards: Vec<Board> = feeding.map(|(_, board)| attack(board)).collect();
            if let Some((skill, prefab)) = skill.filter(|(_, prefab)| prefab.feeds(mode)) {
                boards.push(skill_attack(skill, prefab));
            }
            SlotParameters {
                received: receive(&boards, &ability.blackboard_prefix),
            }
        };
        let range_id = |mode| {
            let skill = skill.filter(|(_, prefab)| prefab.ranges(mode));
            let own = skill.and_then(|(skill, _)| skill.range_id.as_deref());
            let below = active.iter().filter(|(t, _)| t.mode == Some(mode));
            let given = own.filter(|range| !range.is_empty()).or_else(|| {
                let mut ranges = below.filter_map(|(t, _)| parameters.candidate(t)?.attack_range());
                ranges.next()
            });
            given.map(str::to_owned)
        };
        let modes = graph.modes.iter().enumerate();
        let modes = modes.map(|(i, definition)| AssembledMode {
            definition,
            combat: definition.combat.as_ref().map(|a| slot(a, i)),
            attack: definition.attack.as_ref().map(|a| slot(a, i)),
            general: definition.general.iter().map(|a| slot(a, i)).collect(),
            range_id: range_id(i),
            unsupported: unsupported(i),
        });
        let modes = modes.collect();
        let talents = active.iter().map(|(definition, board)| {
            let ability = definition.ability.as_ref();
            let prefix = ability.map_or("", |a| &a.blackboard_prefix);
            AssembledTalent {
                definition,
                received: receive(std::slice::from_ref(board), prefix),
            }
        });
        Self {
            parameters,
            skill: None,
            modes,
            talents: talents.collect(),
            abilities: &graph.abilities,
            unresolved,
        }
    }
}

impl GameData {
    /// Joins a unit's parameters with the components of its prefab. An error is an invalid input or
    /// a rank or module entry that no run supports; a missing resource leaves the rest readable and
    /// is listed in [Assembly::unresolved].
    pub fn assemble<'a>(&self, prefabs: &'a PrefabData, unit: UnitRef<'_>) -> Result<Assembly<'a>> {
        Ok(match unit {
            UnitRef::Member(m) => {
                let row = self.members.member(m, &self.members.character_file)?;
                Assembly::member(prefabs, m, row.parameters, row.prefabs.talent.as_ref()).0
            }
            UnitRef::Enemy { key, level } => {
                Assembly::enemy(prefabs, self.enemy_parameters(key, level)?)
            }
            UnitRef::StageEnemy { stage_id, key } => {
                Assembly::enemy(prefabs, self.stage_enemy_parameters(stage_id, key)?)
            }
        })
    }
}
