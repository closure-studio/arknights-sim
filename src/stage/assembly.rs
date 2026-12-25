use super::parameters::{
    Board, CandidateParameters, EnemyParameters, EnemySkill, MemberParameters, PartPrefab,
    SkillParameters, Source,
};
use super::prefab::{Ability, PrefabData, SkillPrefab, Talent, UnitAbility, UnitMode};
use super::skill::Beside;
use super::{GameData, Member, SkillConfig};
use crate::engine::blackboard::addressed;
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::parts::buff::BuffTable;
use crate::parts::node::User;
use crate::read::Rule::{Enemies, Skills};
use crate::read::{Failure, Faults, LoadError, Log};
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
    /// The components and resources that keep a run with a squad from executing the mode. It covers
    /// only the prefab: `Run::load` also judges the unit's own settings, such as a member's active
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
    pub unresolved: Vec<Failure>,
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
        let board = last.find(|b| b.blackboard.has(&full));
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
    let missing = prefab.writes_duration && !own.has("attack@duration");
    if let Some(n) = own.number("duration").filter(|_| missing) {
        let value = Fp::from_float(n);
        if value > Fp::from(0) {
            let value = BlackboardValue::Number(value.as_float());
            board.blackboard.put("duration", value);
        }
    }
    board
}

impl CandidateParameters {
    /// Its `rangeId`, if the mode above the talent takes it for its own (2A78B54).
    pub(super) fn attack_range(&self) -> Option<&str> {
        let flag = self.board.blackboard.number("talent_override_rangeid_flag");
        let set = flag.is_some_and(|n| n > 0.);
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
                let scale = skill.and_then(|s| s.board.blackboard.number("talent_scale"));
                if let Some(scale) = scale {
                    board.blackboard = board.blackboard.scaled(scale);
                }
                Some(board)
            }
            // Enemy._AssignTalent (2B8BB24): a talent without entries is still on.
            Self::Enemy(p) => {
                let blackboard = p.talent.blackboard.talent(&talent.key);
                let source = p.talent.source.clone();
                let disabled = blackboard.truth(DISABLED) == Some(true);
                (!disabled).then_some(Board { source, blackboard })
            }
        }
    }
}

impl<'a> Assembly<'a> {
    /// With `part`, that of the module which adds a talent.
    pub(super) fn member(
        prefabs: &'a PrefabData,
        buffs: &BuffTable,
        m: &Member,
        p: MemberParameters,
        part: Option<&PartPrefab>,
    ) -> (Self, Beside) {
        let log = Log::default();
        let added = prefabs.module_talent(&log, part).ok().flatten();
        let added = added.map(|(talent, _)| talent);
        if let Ok(graph) = prefabs.graph(&log, &m.character) {
            if let (Some(talent), Some(part)) = (added, part) {
                let fail = |field: &str, rule| {
                    let field = format!("{} {} {field}", part.path, part.key);
                    log.refuse(&part.file, field, Skills(rule));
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
                    let field = format!("{} prefabKey {key}", candidate.board.source);
                    let rule = Skills("require a talent component with this key");
                    prefabs.reject(&log, &m.character, &field, rule);
                }
            }
            for talent in added.into_iter().chain(&graph.talents) {
                let fail = |field, rule| {
                    let field = format!("talent [0,{}].{field}", talent.path_id);
                    prefabs.reject(&log, &m.character, &field, Skills(rule));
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
                let delta = skill.and_then(|s| s.board.blackboard.number("scale_delta_to_one"));
                if talent.scaled && delta.is_some() {
                    fail(
                        "_applyTalentScale",
                        "require a skill without scale_delta_to_one",
                    );
                }
            }
        }
        let config = p.skill.as_ref();
        let config = config.and_then(|s| {
            let path = format!("{} ", s.board.source);
            let user = User {
                log: &log,
                file: prefabs.manifest(),
                path: &format!("{}.{}", m.character, s.board.source),
            };
            let resolve = |request: &_| buffs.resolve(user, request);
            let config = Faults::read(|f| SkillConfig::read(f, prefabs, s, &resolve));
            let report = |broken: Vec<_>| prefabs.broken(&log, &m.character, &path, &broken);
            config.map_err(report).ok()
        });
        let (skill, beside) = config.unzip();
        let parameters = Parameters::Member(Box::new(p));
        let unit = Self {
            skill,
            ..Self::new(prefabs, &m.character, parameters, added, log)
        };
        (unit, beside.unwrap_or_default())
    }

    fn enemy(prefabs: &'a PrefabData, p: EnemyParameters) -> Self {
        let key = p.prefab_key.clone();
        let log = Log::default();
        // EnemySkill.AssignData (27AB648) passes the row's board to the ability of the component
        // with its key.
        for EnemySkill { prefab_key, .. } in &p.skills {
            let field = format!("skills[{prefab_key}]");
            let rule = "require its EnemySkill component, which the reader does not resolve";
            prefabs.reject(&log, &key, &field, Enemies(rule));
        }
        if let Ok(graph) = prefabs.graph(&log, &key) {
            for (entry, _) in p.talent.blackboard.entries() {
                if !graph
                    .talents
                    .iter()
                    .any(|t| addressed(entry, &t.key).is_some())
                {
                    let field = format!("{} key {entry}", p.talent.source);
                    let rule = Enemies("require a talent component that receives this entry");
                    prefabs.reject(&log, &key, &field, rule);
                }
            }
        }
        Self::new(prefabs, &key, Parameters::Enemy(p), None, log)
    }

    /// With the talent that a module has `added`, and what the `log` has so far.
    fn new(
        prefabs: &'a PrefabData,
        key: &str,
        parameters: Parameters,
        added: Option<&'a Talent>,
        log: Log,
    ) -> Self {
        let Ok(graph) = prefabs.graph(&log, key) else {
            return Self {
                parameters,
                skill: None,
                modes: Vec::new(),
                talents: Vec::new(),
                abilities: &[],
                unresolved: log.failures(),
            };
        };
        prefabs.missing_animation(&log, key);
        // That of the module comes first (94-p56c #1050651-58).
        let active: Vec<(&Talent, Board)> = added
            .into_iter()
            .chain(&graph.talents)
            .filter_map(|t| Some((t, parameters.talent(t)?)))
            .collect();
        // A run rejects an enemy that its stage does not admit, whatever the mode.
        let character = matches!(parameters, Parameters::Member(_));
        let unsupported = |mode| prefabs.check_mode(key, mode, character).err();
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
            unresolved: log.failures(),
        }
    }
}

impl GameData {
    /// Joins a unit's parameters with the components of its prefab. An error is an invalid input or
    /// a rank or module entry that no run supports; a missing resource leaves the rest readable and
    /// is listed in [Assembly::unresolved].
    pub fn assemble<'a>(
        &self,
        prefabs: &'a PrefabData,
        unit: UnitRef<'_>,
    ) -> Result<Assembly<'a>, LoadError> {
        Log::load(|log| {
            Ok(match unit {
                UnitRef::Member(m) => {
                    let row = self.members.member(log, m, &self.members.character_file)?;
                    Assembly::member(
                        prefabs,
                        &self.buffs,
                        m,
                        row.parameters,
                        row.prefabs.talent.as_ref(),
                    )
                    .0
                }
                UnitRef::Enemy { key, level } => {
                    Assembly::enemy(prefabs, self.enemy_parameters(log, key, level)?)
                }
                UnitRef::StageEnemy { stage_id, key } => {
                    Assembly::enemy(prefabs, self.stage_enemy_parameters(log, stage_id, key)?)
                }
            })
        })
    }
}
