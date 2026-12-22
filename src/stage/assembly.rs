use super::blackboard::{Blackboard, BlackboardValue, addressed};
use super::parameters::{
    Board, CandidateParameters, EnemyParameters, EnemySkill, MemberParameters, SkillParameters,
    Source,
};
use super::prefab::{Ability, PrefabData, Talent, UnitAbility, UnitMode};
use super::read::Result;
use super::{GameData, LoadError, Member};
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
    /// The first component or resource that keeps a run with a squad from executing the mode.
    /// `Run::load` admits the same modes but checks in another order, so it may name another one.
    /// It covers only the prefab: `Run::load` judges the unit's own settings, such as a member's
    /// potential, unlocked talents and slot boards, or an enemy's attack time and motion.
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
    /// In `_modes` order; empty without a usable unit prefab.
    pub modes: Vec<AssembledMode<'a>>,
    pub talents: Vec<AssembledTalent<'a>>,
    /// Abilities of the unit outside its modes. While there is one, every mode is unsupported.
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

impl SkillParameters {
    /// `prefab_data` contains no skill prefab: the skill's class and ability, and the switches on
    /// [SlotParameters::undecided].
    pub(super) fn missing_prefab(&self, prefabs: &PrefabData, character: &str) -> LoadError {
        let prefab = self.prefab_key.as_deref().unwrap_or("null");
        let field = format!(
            "{} type {:?} prefab {prefab}",
            self.board.source, self.skill_type
        );
        prefabs.reject(
            character,
            &field,
            "require the skill prefab; only a Manual skill without attack entries runs without it",
        )
    }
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
    /// Leaves the skill prefab to the caller, since a run accepts some skills without it.
    pub(super) fn member(prefabs: &'a PrefabData, m: &Member, p: MemberParameters) -> Self {
        let mut offers = Vec::new();
        let mut unresolved = Vec::new();
        if let Some(skill) = &p.skill {
            offers.push(attack(&skill.board));
            offers.extend(copied_duration(skill));
        }
        if let Ok(graph) = prefabs.graph(&m.character) {
            for candidate in p.talents.iter().chain(&p.trait_candidate) {
                let Some(key) = &candidate.prefab_key else {
                    continue;
                };
                if !graph.talents.iter().any(|t| t.key == *key) {
                    unresolved.push(prefabs.reject(
                        &m.character,
                        &format!("{} prefabKey {key}", candidate.board.source),
                        "require a talent component with this key",
                    ));
                }
            }
            for talent in &graph.talents {
                let mut fail = |field, rule| {
                    let field = format!("talent [0,{}].{field}", talent.path_id);
                    unresolved.push(prefabs.reject(&m.character, &field, rule));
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
        Self::new(prefabs, &key, Parameters::Enemy(p), &[], unresolved)
    }

    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        offers: &[Board],
        mut unresolved: Vec<LoadError>,
    ) -> Self {
        let graph = match prefabs.graph(key) {
            Ok(graph) => graph,
            Err(error) => {
                unresolved.insert(0, error);
                return Self {
                    parameters,
                    modes: Vec::new(),
                    talents: Vec::new(),
                    abilities: &[],
                    unresolved,
                };
            }
        };
        unresolved.extend(prefabs.missing_animation(key));
        let active: Vec<(&Talent, Board)> = graph
            .talents
            .iter()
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
                let row = self.members.member(m, &self.members.character_file)?;
                let p = row.parameters;
                let skill = p.skill.as_ref();
                let gap = skill.map(|s| s.missing_prefab(prefabs, &m.character));
                let mut unit = Assembly::member(prefabs, m, p);
                unit.unresolved.extend(gap);
                unit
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
