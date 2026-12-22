use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{
    Board, CandidateParameters, EnemyParameters, EnemySkill, MemberParameters, SkillParameters,
    Source, Tables,
};
use super::prefab::{Ability, PrefabData, Talent, UnitAbility, UnitMode};
use super::read::Result;
use super::{GameData, LoadError, Member};
use crate::engine::Fp;
use std::fmt;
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
    Member(MemberParameters),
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
    /// Assigned after `received` if the skill's `_attackBlackboardModeIndex` admits the mode and,
    /// for [Source::SkillDuration], its `_writeDurationToAttackBlackboard` is set. Both lie in the
    /// skill prefab, which `unresolved` names.
    pub undecided: Vec<Parameter>,
}

#[derive(Debug)]
pub struct AssembledMode<'a> {
    pub definition: &'a UnitMode,
    /// `None` is an empty slot.
    pub combat: Option<SlotParameters>,
    pub attack: Option<SlotParameters>,
    /// What each of `definition.general` receives.
    pub general: Vec<SlotParameters>,
    /// The component or resource that keeps a run from executing the mode.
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

/// What leaves an assembly incomplete, by location.
#[derive(Debug)]
pub enum Unresolved {
    /// A missing resource or an unsupported setting.
    Component(LoadError),
    /// The prefab of the selected skill, which `prefab_data` never contains: the skill's class and
    /// ability, and the switches on [SlotParameters::undecided].
    SkillPrefab(LoadError),
}

impl fmt::Display for Unresolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Component(e) | Self::SkillPrefab(e) => e.fmt(f),
        }
    }
}

/// The configuration of one unit. It holds no battle state, so equal units may share it.
#[derive(Debug)]
pub struct Assembly<'a> {
    pub parameters: Parameters,
    /// In `_modes` order; empty without a usable unit prefab.
    pub modes: Vec<AssembledMode<'a>>,
    pub talents: Vec<AssembledTalent<'a>>,
    /// Abilities of the unit outside its modes. While there is one, every mode is unsupported.
    pub abilities: &'a [UnitAbility],
    /// Every resource or setting that leaves the assembly incomplete.
    pub unresolved: Vec<Unresolved>,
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

/// The duration a skill may copy to its attack entries (2A516CC): positive as FP, unless the board
/// has an `attack@duration` in any case.
fn copied_duration(skill: &SkillParameters) -> Option<Board> {
    let board = &skill.board.blackboard;
    let value = match (board.get("duration"), board.get("attack@duration")) {
        (Some(BlackboardValue::Number(n)), None) => Fp::from_float(*n),
        _ => return None,
    };
    let Source::Skill { id, level } = skill.board.source.clone() else {
        return None;
    };
    let mut blackboard = Blackboard::default();
    blackboard.put("duration".into(), BlackboardValue::Number(value.as_float()));
    (value > Fp::from(0)).then_some(Board {
        source: Source::SkillDuration { id, level },
        blackboard,
    })
}

impl MemberParameters {
    /// Character._PreprocessTalents (2B6C2C8): a trait with a prefab key counts as a talent.
    fn keyed(&self, key: &str) -> impl Iterator<Item = &CandidateParameters> {
        let all = self.talents.iter().chain(&self.trait_candidate);
        all.filter(move |c| c.prefab_key.as_deref() == Some(key))
    }
}

impl Parameters {
    /// The board of a talent component, or `None` if the component stays off.
    fn talent(&self, talent: &Talent) -> Option<Board> {
        match self {
            // Character._AssignTalents (2B6D19C).
            Self::Member(p) => {
                let skill = p.skill.as_ref().map_or(-1, |s| s.index);
                let mut candidates = p.keyed(&talent.key);
                let on = talent.skills.is_empty() || talent.skills.contains(&skill);
                candidates.next().filter(|_| on).map(|c| c.board.clone())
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
    pub(super) fn member(prefabs: &'a PrefabData, m: &Member, p: MemberParameters) -> Self {
        let mut offers = Vec::new();
        let mut unresolved = Vec::new();
        if let Some(skill) = &p.skill {
            let prefab = skill.prefab_key.as_deref().unwrap_or("null");
            let field = format!("{} prefab {prefab}", skill.board.source);
            unresolved.push(Unresolved::SkillPrefab(prefabs.reject(
                &m.character,
                &field,
                "require the skill prefab, which holds the skill's component and decides which slots receive its entries",
            )));
            offers.push(attack(&skill.board));
            offers.extend(copied_duration(skill));
        }
        if let Ok(graph) = prefabs.graph(&m.character) {
            for candidate in p.talents.iter().chain(&p.trait_candidate) {
                let Some(key) = &candidate.prefab_key else {
                    continue;
                };
                if !graph.talents.iter().any(|t| t.key == *key) {
                    unresolved.push(Unresolved::Component(prefabs.reject(
                        &m.character,
                        &format!("{} prefabKey {key}", candidate.board.source),
                        "require a talent component with this key",
                    )));
                }
            }
            for talent in &graph.talents {
                let mut fail = |field, rule| {
                    let field = format!("talent [0,{}].{field}", talent.path_id);
                    let error = prefabs.reject(&m.character, &field, rule);
                    unresolved.push(Unresolved::Component(error));
                };
                let keyed = p.keyed(&talent.key).count();
                if keyed > 1 {
                    fail("key", "require one talent or trait per prefab key");
                }
                if let Some(switch) = talent
                    .skill_switch
                    .filter(|_| keyed > 0 && p.skill.is_some())
                {
                    fail(switch, "require 0 beside a skill");
                }
            }
        }
        Self::new(
            prefabs,
            &m.character,
            Parameters::Member(p),
            &offers,
            unresolved,
        )
    }

    fn enemy(prefabs: &'a PrefabData, p: EnemyParameters) -> Self {
        let key = p.prefab_key.clone();
        // EnemySkill.AssignData (27AB648) passes the row's board to the ability of the component
        // with its key.
        let component = |skill: &EnemySkill| {
            let field = format!("skills[{}]", skill.prefab_key);
            let rule = "require its EnemySkill component, which the reader does not resolve";
            Unresolved::Component(prefabs.reject(&key, &field, rule))
        };
        let unresolved = p.skills.iter().map(component).collect();
        Self::new(prefabs, &key, Parameters::Enemy(p), &[], unresolved)
    }

    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        offers: &[Board],
        mut unresolved: Vec<Unresolved>,
    ) -> Self {
        let graph = match prefabs.graph(key) {
            Ok(graph) => graph,
            Err(error) => {
                unresolved.insert(0, Unresolved::Component(error));
                return Self {
                    parameters,
                    modes: Vec::new(),
                    talents: Vec::new(),
                    abilities: &[],
                    unresolved,
                };
            }
        };
        let active: Vec<(&Talent, Board)> = graph
            .talents
            .iter()
            .filter_map(|t| Some((t, parameters.talent(t)?)))
            .collect();
        // A run rejects an enemy that its stage does not admit, whatever the mode.
        let unsupported = |mode| match &parameters {
            Parameters::Member(_) => prefabs.combat(key, mode, true).err(),
            Parameters::Enemy(_) => {
                let combat = prefabs.combat(key, mode, false);
                combat.and_then(|_| prefabs.admit_enemy(key)).err()
            }
        };
        // Character.GetAttackBlackboard (2B676E0), Enemy.GetAttackBlackboard (2B8C164).
        let slot = |ability: &Arc<Ability>, mode: usize| {
            let feeding = active
                .iter()
                .filter(|(t, _)| t.attack_modes.contains(&mode));
            let boards: Vec<Board> = feeding.map(|(_, board)| attack(board)).collect();
            SlotParameters {
                received: receive(&boards, &ability.blackboard_prefix),
                undecided: receive(offers, &ability.blackboard_prefix),
            }
        };
        let modes = graph.modes.iter().enumerate();
        let modes = modes.map(|(i, definition)| AssembledMode {
            definition,
            combat: definition.combat.as_ref().map(|a| slot(a, i)),
            attack: definition.attack.as_ref().map(|a| slot(a, i)),
            general: definition.general.iter().map(|a| slot(a, i)).collect(),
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
            modes,
            talents: talents.collect(),
            abilities: &graph.abilities,
            unresolved,
        }
    }
}

impl GameData {
    /// Joins a unit's parameters with the components of its prefab. An error is an invalid input;
    /// a missing resource leaves the rest readable and is listed in [Assembly::unresolved].
    pub fn assemble<'a>(&self, prefabs: &'a PrefabData, unit: UnitRef<'_>) -> Result<Assembly<'a>> {
        Ok(match unit {
            UnitRef::Member(m) => {
                let tables = Tables::open(self, std::slice::from_ref(m))?;
                Assembly::member(
                    prefabs,
                    m,
                    tables.member(m, &tables.character_file)?.parameters,
                )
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
