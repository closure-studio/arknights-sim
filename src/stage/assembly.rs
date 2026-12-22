use super::blackboard::{Blackboard, BlackboardValue};
use super::parameters::{
    Board, CandidateParameters, EnemyParameters, MemberParameters, Source, Tables,
};
use super::prefab::{Ability, PrefabData, Talent, UnitMode};
use super::read::Result;
use super::{GameData, LoadError, Member};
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
    /// Assigned after `received` if the skill's `_attackBlackboardModeIndex` admits the mode.
    /// That gate lies in the skill prefab, which `unresolved` names.
    /// A duration that `_writeDurationToAttackBlackboard` (2A516CC) would copy is not listed.
    pub undecided: Vec<Parameter>,
}

#[derive(Debug)]
pub struct AssembledMode<'a> {
    pub definition: &'a UnitMode,
    /// `None` is an empty slot.
    pub combat: Option<SlotParameters>,
    pub attack: Option<SlotParameters>,
    /// The component or resource that keeps a run from executing the mode.
    pub unsupported: Option<LoadError>,
}

/// A talent component the unit's parameters switch on, with the board of its key.
#[derive(Debug)]
pub struct AssembledTalent<'a> {
    pub definition: &'a Talent,
    pub received: Vec<Parameter>,
}

/// The configuration of one unit. It holds no battle state, so equal units may share it.
#[derive(Debug)]
pub struct Assembly<'a> {
    pub parameters: Parameters,
    /// In `_modes` order; empty without a usable unit prefab.
    pub modes: Vec<AssembledMode<'a>>,
    pub talents: Vec<AssembledTalent<'a>>,
    /// Every resource or setting that leaves the assembly incomplete, by location.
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
        let offer = p.skill.as_ref().map(|s| attack(&s.board));
        let offer = offer.filter(|b| !b.blackboard.entries().is_empty());
        let mut unresolved = Vec::new();
        if let (Some(skill), Some(board)) = (&p.skill, &offer) {
            let prefab = skill.prefab_key.as_deref().unwrap_or("null");
            unresolved.push(prefabs.reject(
                &m.character,
                &format!("{} prefab {prefab}", board.source),
                "require the skill prefab, whose mode index decides which slots receive the skill's attack entries",
            ));
        }
        if let Ok(graph) = prefabs.graph(&m.character) {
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
            offer,
            unresolved,
        )
    }

    fn enemy(prefabs: &'a PrefabData, p: EnemyParameters) -> Self {
        let key = p.prefab_key.clone();
        Self::new(prefabs, &key, Parameters::Enemy(p), None, Vec::new())
    }

    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        offer: Option<Board>,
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
                    unresolved,
                };
            }
        };
        let active: Vec<(&Talent, Board)> = graph
            .talents
            .iter()
            .filter_map(|t| Some((t, parameters.talent(t)?)))
            .collect();
        // Character.GetAttackBlackboard (2B676E0), Enemy.GetAttackBlackboard (2B8C164).
        let slot = |ability: &Arc<Ability>, mode: usize| {
            let feeding = active
                .iter()
                .filter(|(t, _)| t.attack_modes.contains(&mode));
            let boards: Vec<Board> = feeding.map(|(_, board)| attack(board)).collect();
            SlotParameters {
                received: receive(&boards, &ability.blackboard_prefix),
                undecided: receive(offer.as_slice(), &ability.blackboard_prefix),
            }
        };
        let modes = graph.modes.iter().enumerate();
        let modes = modes.map(|(i, definition)| AssembledMode {
            definition,
            combat: definition.combat.as_ref().map(|a| slot(a, i)),
            attack: definition.attack.as_ref().map(|a| slot(a, i)),
            unsupported: prefabs.slots(key, i).err(),
        });
        let modes = modes.collect();
        let talents = active.iter().map(|(definition, board)| AssembledTalent {
            definition,
            received: receive(std::slice::from_ref(board), ""),
        });
        Self {
            parameters,
            modes,
            talents: talents.collect(),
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
                Assembly::member(prefabs, m, tables.member(m, &tables.character_file)?)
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
