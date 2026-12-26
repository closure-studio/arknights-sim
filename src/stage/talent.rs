use super::assembly::{Assembly, Parameters};
use super::parameters::{CandidateParameters, PartPrefab, PartPrefabs};
use super::prefab::{
    ActiveCast, ActivePrefab, Judged, ModulePart, PrefabData, SkillPrefab, Start, TalentPrefab,
    TraitPrefab,
};
use super::skill::Beside;
use super::squad::Loader;
use super::{Member, SkillCast, SkillConfig, no_attack};
use crate::engine::{Blackboard, RangeOptions, Validator};
use crate::entity::{
    AbilityBuff, AbilityData, AbilityGroup, AbilityId, Attack, Grouping, HitBuff, LifeType,
    RangeId, Searches, Targeting,
};
use crate::parts::buff::{Request, check};
use crate::parts::node::{Castable, Own, Subject, Templates, User};
use crate::read::Rule::{self, Abilities, Data, Skills};
use crate::read::{Faults, Log, Reported, Result, every};
use std::path::Path;
use std::sync::Arc;

/// Whether the range table has the range of this ID.
type KnownRange<'a> = &'a dyn Fn(&str) -> Result<()>;

/// What an operator puts on those that its aura reaches.
#[derive(Clone)]
pub(crate) struct Aura {
    pub among: Among,
    /// `_targetValidator`.
    pub validator: Validator,
    pub buffs: Vec<AbilityBuff>,
}

/// Whom an aura reaches.
#[derive(Clone)]
pub(crate) enum Among {
    /// AuraAbility: every other operator in this range, which it resets like this.
    Others(RangeId, Arc<Targeting>),
    /// GlobalAuraAbility: every one, its own operator too.
    Everyone,
}

/// What one active talent does in a battle, besides what it attaches to the heals.
#[derive(Clone)]
pub(crate) struct ActiveTalent {
    /// The mode of its operator that it lasts with; `None` lasts as long as the deployment.
    pub mode: Option<usize>,
    /// See [`TalentPrefab::dummy`].
    pub dummy: bool,
    /// What it puts on its own operator.
    pub passives: Vec<AbilityBuff>,
    pub aura: Option<Aura>,
}

impl ActiveTalent {
    /// Its aura, if it is a global one, with its validator.
    pub fn global_aura(&self) -> Option<(&Aura, &Validator)> {
        let aura = self.aura.as_ref()?;
        matches!(aura.among, Among::Everyone).then_some((aura, &aura.validator))
    }
}

/// What the talents of one member do in a battle. Loading builds it and nothing changes it.
#[derive(Default)]
pub(super) struct Talents {
    /// Character._GetDefaultModeIndex 2B6C990: that of the last unlocked talent that names one.
    pub default_mode: usize,
    /// In the order of the talents, which is that of Character.OnInit 2B6926C.
    pub active: Vec<ActiveTalent>,
    /// What its common abilities put on it at each deployment (Unit.InitCommonAbilities 2BCADEC,
    /// 94-p56c battle 4, seq 2528633-53).
    pub commons: Vec<AbilityBuff>,
    /// What its trait does, after all that hears of its birth (Character.OnBorn 2B69A3C).
    pub own_trait: Vec<AbilityBuff>,
    /// What its trait puts on it while it blocks anyone.
    pub blocking: Vec<AbilityBuff>,
    /// What each of its heals puts on the target, in the order in which the talents attach it.
    pub attached: Vec<HitBuff>,
    /// Those that a node casts: the common ones, then those of the talents.
    pub abilities: Vec<AbilityData>,
}

/// What gives a member buffs: a row of a table, or abilities of its prefab.
struct Origin<'a> {
    log: &'a Log,
    m: &'a Member,
    file: &'a Path,
    /// Its place in the squad.
    path: String,
    board: &'a Blackboard,
}

impl<'a> Origin<'a> {
    fn new(
        log: &'a Log,
        m: &'a Member,
        file: &'a Path,
        name: String,
        board: &'a Blackboard,
    ) -> Self {
        Self {
            log,
            m,
            file,
            path: format!("squad[{}].{name}", m.card),
            board,
        }
    }

    fn user(&self) -> User<'_> {
        User {
            log: self.log,
            file: self.file,
            path: &self.path,
        }
    }

    fn reject(&self, field: &str, rule: Rule) -> Reported {
        let path = format!("{} {field}", self.path);
        self.log.refuse(self.file, path, rule)
    }

    /// Reads the nodes of a buff on whoever is `to`.
    fn nodes(
        &self,
        AbilityBuff { data, board }: &AbilityBuff,
        to: Subject,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let name = data.template.as_deref().expect("one that is read has it");
        templates.read(&[(name, to)], &data.join(board), self.user())
    }

    /// Reads the nodes of what the `cast` of its skill gives, with what is `beside` it.
    fn skill(
        &self,
        cast: &SkillCast,
        Beside {
            board, after, hits, ..
        }: &Beside,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let hits = hits.iter();
        let hits = every(hits.map(|HitBuff { buff, .. }| self.nodes(buff, OTHER, templates)));
        let first = match cast {
            SkillCast::Buff(cast) => Some(&cast.buff),
            SkillCast::Attack { .. } => None,
        };
        let own = every(first.into_iter().chain(after).map(|data| {
            let given = AbilityBuff {
                data: Arc::clone(data),
                board: Arc::clone(board),
            };
            self.nodes(&given, OPERATOR, templates)
        }));
        hits.and(own).map(|_| ())
    }

    /// Reports what `check` finds in it.
    fn judge<T>(&self, check: impl FnOnce(&Faults<'_>) -> Result<T>) -> Result<T> {
        let path = format!("{} ", self.path);
        let report = |broken: Vec<_>| self.log.broken(self.file, &path, &broken);
        Faults::read(check).map_err(report)
    }
}

impl Talents {
    /// The active talents of `unit`, which is `m`. The templates of the hits `beside` its skill are read
    /// here, and its module has `parts` with a prefab. Its abilities are to follow the
    /// `attacks` that it has already.
    pub fn read(
        loader: &mut Loader<'_>,
        m: &Member,
        (unit, beside, parts): (&Assembly<'_>, &Beside, &PartPrefabs),
        attacks: usize,
        (searches, known_range): (&mut Searches, KnownRange<'_>),
    ) -> Result<Self> {
        let Parameters::Member(parameters) = &unit.parameters else {
            unreachable!("only a member has a squad entry")
        };
        let Loader {
            log,
            file,
            prefabs,
            ref mut templates,
            ..
        } = *loader;
        let mut talents = Self::default();
        let known = prefabs.graph(log, &m.character)?.talents.iter();
        let own = prefabs.talents(&m.character).iter().map(Judged::as_ref);
        let added = prefabs.module_talent(log, parts.talent.as_ref())?;
        let added = added.map(|(definition, prefab)| (definition, Ok(prefab)));
        let known: Vec<_> = added.into_iter().chain(known.zip(own)).collect();
        for (definition, _) in &known {
            if parameters.keyed(&definition.key).next().is_some() {
                talents.default_mode = definition.default_mode.unwrap_or(talents.default_mode);
            }
        }
        let known = known.into_iter().filter_map(|(definition, prefab)| {
            let candidate = parameters.keyed(&definition.key).next()?;
            let mut active = unit.talents.iter();
            let talent = active.find(|t| t.definition.path_id == definition.path_id)?;
            let path = format!("squad[{}].{} ", m.card, candidate.board.source);
            let prefab = prefab.map_err(|broken| log.broken(file, &path, broken));
            Some((talent, prefab, candidate))
        });
        let known: Vec<_> = known.collect();
        templates.own = Own {
            abilities: castables(log, prefabs, m, known.iter().map(|known| known.1)),
            enters_state: unit
                .skill
                .as_ref()
                .is_some_and(|s| enters_state(prefabs, s)),
        };
        // Each of these goes on without the others.
        let mut whole = Ok(());
        let mut keep = |read: Result<()>| whole = whole.and(read);
        if let (Some(row), Some(skill)) = (&parameters.skill, &unit.skill) {
            let name = format!("{}.{}", m.character, row.board.source);
            let origin = Origin::new(log, m, file, name, &row.board.blackboard);
            keep(origin.skill(&skill.cast, beside, templates));
        }
        let empty = Blackboard::default();
        let name = format!("{}._commonAbilities", m.character);
        let origin = Origin::new(log, m, file, name, &empty);
        keep(talents.commons(&origin, prefabs, attacks, templates));
        for (talent, prefab, candidate) in known {
            let Ok(prefab) = prefab else {
                keep(prefab.map(|_| ()));
                continue;
            };
            let received = talent.received.iter();
            let board = received.map(|entry| (entry.key.clone(), entry.value.clone()));
            let board = board.collect();
            let origin = Origin::new(log, m, file, candidate.board.source.to_string(), &board);
            let talent = (talent.definition.mode, prefab, candidate);
            keep(talents.talent(
                &origin,
                talent,
                prefabs,
                attacks,
                (searches, known_range),
                templates,
            ));
        }
        let own_trait = own_trait(log, prefabs, m, parts.trait_ability.as_ref());
        keep(own_trait.and_then(|own| {
            let Some(own) = own.filter(|own| own.buffs().next().is_some()) else {
                return Ok(());
            };
            // Without data the board is empty (2B6D664-A4).
            let candidate = parameters.trait_candidate.as_ref();
            let row = candidate.map(|c| (c.board.source.to_string(), &c.board.blackboard));
            let (name, board) = row.unwrap_or((format!("{}.trait", m.character), &empty));
            let origin = Origin::new(log, m, file, name, board);
            talents.trait_ability(&origin, own, candidate, templates)
        }));
        whole.map(|()| talents)
    }

    /// Its common abilities: those that give it buffs, then those that a node casts.
    fn commons(
        &mut self,
        origin: &Origin<'_>,
        prefabs: &PrefabData,
        attacks: usize,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        prefabs.check_unit(origin.log, &origin.m.character)?;
        let commons = prefabs.commons(&origin.m.character);
        let passives = passives(commons, OPERATOR, origin, templates);
        let actives = prefabs.actives(&origin.m.character).iter();
        let actives =
            actives.map(|active| self.castable(origin, prefabs, active, attacks, templates));
        every(actives)?;
        self.commons = passives?;
        Ok(())
    }

    /// A talent of this `mode`, which `candidate` configures.
    fn talent(
        &mut self,
        origin: &Origin<'_>,
        (mode, prefab, candidate): (Option<usize>, &TalentPrefab, &CandidateParameters),
        prefabs: &PrefabData,
        attacks: usize,
        (searches, known_range): (&mut Searches, KnownRange<'_>),
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let range = candidate.range_id.as_deref().filter(|id| !id.is_empty());
        let aura = prefab.aura.as_ref();
        if range.is_some()
            && candidate.attack_range().is_none()
            && aura.is_none_or(|aura| aura.range.is_none())
        {
            let rule = "require none, or talent_override_rangeid_flag for its mode";
            origin.reject("rangeId", Skills(rule));
        }
        if let Some(active) = &prefab.active {
            return self.castable(origin, prefabs, active, attacks, templates);
        }
        let mut read = |requests: &[Request], to| passives(requests, to, origin, templates);
        let attached = read(&prefab.attached, OTHER);
        for AbilityBuff { data, .. } in attached.iter().flatten() {
            let key = data.duration_key();
            if data.life == LifeType::Limited && origin.board.number(key).is_none() {
                // The heal has it on its own board, which comes first there (268CBD8-FC, 273F790-7BC).
                let rule = Abilities("require the lifetime of the buff");
                origin.reject(&format!("blackboard[{key}]"), rule);
            }
        }
        let passives = read(&prefab.passives, OPERATOR);
        let aura = aura.map(|aura| {
            let missing = || origin.reject("rangeId", Data("require a range key"));
            let among = match &aura.range {
                None => Ok(Among::Everyone),
                Some(own) => range.ok_or_else(missing).and_then(|id| {
                    known_range(id)?;
                    // Talent 2A7819C. An operator has no radius of its own.
                    let targeting = Targeting {
                        board: Arc::new(origin.board.clone()),
                        purpose: 0,
                        range: RangeOptions {
                            id: Some(id.into()),
                            radius: origin.board.number("range_radius").unwrap_or(-1.),
                        },
                    };
                    let range = searches.range(own.clone());
                    Ok(Among::Others(range, Arc::new(targeting)))
                }),
            };
            let buffs = read(&aura.buffs, OTHER);
            Ok(Aura {
                among: among?,
                validator: aura.validator.clone(),
                buffs: buffs?,
            })
        });
        let aura = aura.transpose()?;
        let mut auras = self.active.iter().filter(|other| other.aura.is_some());
        if aura.is_some() && auras.any(|other| other.mode == mode) {
            origin.reject("AuraAbility", Skills("require one aura per mode"));
        }
        let attached = attached?.into_iter().map(|buff| HitBuff {
            buff,
            attached: true,
        });
        self.attached.extend(attached);
        self.active.push(ActiveTalent {
            mode,
            dummy: prefab.dummy,
            passives: passives?,
            aura,
        });
        Ok(())
    }

    /// The ability that is its trait, with the data of `candidate`.
    fn trait_ability(
        &mut self,
        origin: &Origin<'_>,
        own: &TraitPrefab,
        candidate: Option<&CandidateParameters>,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        // With a key it is a talent, and the ability gets no data (2B6D620-58).
        for (field, value) in [
            ("prefabKey", candidate.and_then(|c| c.prefab_key.as_deref())),
            ("rangeId", candidate.and_then(|c| c.range_id.as_deref())),
        ] {
            if value.is_some_and(|value| !value.is_empty()) {
                let rule = Skills("require none for a trait with an ability");
                origin.reject(field, rule);
            }
        }
        // The BlockedToggleChecker takes it for one of its bounds (309C5C4).
        if !own.blocking.is_empty() && origin.board.has("cnt") {
            origin.reject("blackboard[cnt]", Abilities("require no such entry"));
        }
        let mut read = |requests: &_| passives(requests, OPERATOR, origin, templates);
        let passives = read(&own.passives);
        self.blocking = read(&own.blocking)?;
        self.own_trait = passives?;
        Ok(())
    }

    /// Adds the ability of `active`. The [`ActivePrefab`] of the operator follow its `attacks`.
    fn castable(
        &mut self,
        origin: &Origin<'_>,
        prefabs: &PrefabData,
        active: &ActivePrefab,
        attacks: usize,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let mut read = |buffs: &[Request]| -> Result<Arc<[AbilityBuff]>> {
            Ok(passives(buffs, OPERATOR, origin, templates)?.into())
        };
        let character = &origin.m.character;
        let after = read(&active.after);
        let attack = match &active.cast {
            ActiveCast::Buffs(buffs) => Attack::Buffs {
                buffs: read(buffs)?,
                lasts: false,
            },
            ActiveCast::Action {
                animation,
                cap,
                instant,
                buffs,
            } => {
                let buffs = read(buffs)?;
                prefabs.action(origin.log, character, (animation, *cap, *instant), buffs)?
            }
            // Its children come after it.
            &ActiveCast::Sequence {
                ref children,
                always_next,
            } => Attack::Group(AbilityGroup {
                children: children.iter().map(|i| AbilityId(attacks + i)).collect(),
                kind: Grouping::Sequence { always_next },
            }),
        };
        self.abilities.push(AbilityData {
            name: active.name.clone(),
            ..no_attack(attack, after?)
        });
        Ok(())
    }
}

/// The ability that is the trait of `m`: that of its module, else its own.
fn own_trait<'a>(
    log: &Log,
    prefabs: &'a PrefabData,
    m: &Member,
    part: Option<&PartPrefab>,
) -> Result<Option<&'a TraitPrefab>> {
    let Some(part) = part else {
        return Ok(prefabs.own_trait(&m.character));
    };
    match prefabs.module_part(log, part)? {
        ModulePart::Trait(own) => Ok(Some(own)),
        ModulePart::Talent(..) => Err(log.refuse(&part.file, &part.path, Data("require a trait"))),
    }
}

/// The abilities of `m` that a node can cast: the common ones, then those of its active `talents`.
fn castables<'a>(
    log: &Log,
    prefabs: &'a PrefabData,
    m: &Member,
    talents: impl Iterator<Item = Result<&'a TalentPrefab>>,
) -> Result<Vec<Castable>> {
    prefabs.check_unit(log, &m.character)?;
    let talents = every(talents)?;
    let commons = prefabs.actives(&m.character).iter();
    let all = commons.chain(talents.into_iter().flat_map(|talent| &talent.active));
    let castable = all.map(|active| Castable {
        name: active.name.clone(),
        buffs: matches!(active.cast, ActiveCast::Buffs(_)),
    });
    Ok(castable.collect())
}

/// Whether `skill` takes its operator into SKILL.
fn enters_state(prefabs: &PrefabData, skill: &SkillConfig) -> bool {
    match &skill.cast {
        SkillCast::Buff(cast) => cast.enters_state,
        SkillCast::Attack { prefab, .. } => {
            let attack = prefabs.skill(prefab).and_then(SkillPrefab::attack);
            attack.is_some_and(|attack| matches!(attack.start, Start::Cast { enters: true, .. }))
        }
    }
}

/// The buffs `all` from this `origin`, each on whoever is `to`.
fn passives(
    all: &[Request],
    to: Subject,
    origin: &Origin<'_>,
    templates: &mut Templates<'_>,
) -> Result<Vec<AbilityBuff>> {
    let board = Arc::new(origin.board.clone());
    every(all.iter().map(|request| {
        let data = templates.buffs.resolve(origin.user(), request)?;
        let checked = origin.judge(|f| check(f, &data, &data.join(&board)));
        let given = AbilityBuff {
            data,
            board: Arc::clone(&board),
        };
        origin.nodes(&given, to, templates)?;
        checked?;
        Ok(given)
    }))
}

/// On the operator that is being read.
const OPERATOR: Subject = Subject { own: true };
/// On an enemy or another operator.
const OTHER: Subject = Subject { own: false };
