use super::assembly::{Assembly, Parameters};
use super::grant::{Grant, Holder};
use super::parameters::{CandidateParameters, PartPrefab, PartPrefabs};
use super::prefab::{
    ActiveCast, ActivePrefab, Judged, ModulePart, PrefabData, SkillPrefab, Start, TalentPrefab,
    TraitPrefab,
};
use super::skill::Beside;
use super::squad::Loader;
use super::{Member, SkillCast, SkillConfig, no_attack};
use crate::engine::Blackboard;
use crate::entity::{
    AbilityBuff, AbilityData, AbilityGroup, AbilityId, Attack, BuffData, Grouping, HitBuff,
    LifeType, Reach,
};
use crate::parts::buff::check;
use crate::parts::node::{Castable, Comes, Created, Own, Subject, Templates, User, Whose};
use crate::read::Rule::{self, Abilities, Data, Skills};
use crate::read::{Faults, Log, Reported, Result, every};
use std::path::Path;
use std::sync::Arc;

/// What an operator puts on those that its aura reaches.
#[derive(Clone)]
pub(crate) struct Aura {
    pub among: Among,
    pub buffs: Vec<AbilityBuff>,
}

/// Whom an aura reaches.
#[derive(Clone)]
pub(crate) enum Among {
    /// AuraAbility: every other operator in this range.
    Others(Reach),
    /// GlobalAuraAbility: every operator with one of these group tags, its own one too.
    Tagged(Vec<String>),
}

/// What one active talent does in a battle, besides what it attaches to the heals.
#[derive(Clone)]
pub(crate) struct ActiveTalent {
    /// The mode of its operator that it lasts with; `None` lasts as long as the deployment.
    pub mode: Option<usize>,
    /// What it puts on its own operator.
    pub passives: Vec<AbilityBuff>,
    pub aura: Option<Aura>,
}

impl ActiveTalent {
    /// Its aura, if it is a global one, with the tags.
    pub fn global_aura(&self) -> Option<(&Aura, &[String])> {
        let aura = self.aura.as_ref()?;
        match &aura.among {
            Among::Tagged(tags) => Some((aura, tags)),
            Among::Others(_) => None,
        }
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
    /// Every buff of these and of the skill.
    pub grants: Vec<Grant>,
}

/// What gives a member buffs: a row of a table, or abilities of its prefab.
struct Origin<'a> {
    log: &'a Log,
    m: &'a Member,
    file: &'a Path,
    name: String,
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
            name,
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

    /// Reads the nodes of a buff on whoever is `to`, which is `holder`, and adds to `grants` what they can
    /// create.
    fn nodes(
        &self,
        AbilityBuff { data, board }: &AbilityBuff,
        (holder, to): (Holder, Subject),
        templates: &mut Templates<'_>,
        grants: &mut Vec<Grant>,
    ) -> Result<()> {
        let name = data.template.as_deref().expect("one that is read has it");
        let read = templates.read(&[(name, to)], &data.join(board), self.user());
        let created = std::mem::take(&mut templates.created).into_iter();
        grants.extend(created.map(|Created { whose, given }| {
            let holder = match whose {
                Whose::Same => holder,
                Whose::Enemies => Holder::Enemies,
                Whose::Anyone => Holder::Anyone,
            };
            Grant::new(&given, holder, self.name.clone())
        }));
        read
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
        reach: impl Fn(&str) -> Result<Reach>,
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
            keep(talents.skill(&origin, &skill.cast, beside, templates));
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
            keep(talents.talent(&origin, talent, prefabs, attacks, &reach, templates));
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

    /// What the `cast` of its skill gives, with what is `beside` it.
    fn skill(
        &mut self,
        origin: &Origin<'_>,
        cast: &SkillCast,
        Beside {
            board, after, hits, ..
        }: &Beside,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let hits = every(hits.iter().map(|HitBuff { buff, .. }| {
            self.grants.push(Grant::hit(buff, origin.name.clone()));
            let to = Subject {
                comes: Comes::Given,
                whose: Whose::Enemies,
                grouped: !buff.data.alone,
            };
            origin.nodes(buff, (Holder::Enemies, to), templates, &mut self.grants)
        }));
        let first = match cast {
            SkillCast::Buff(cast) => Some(&cast.buff),
            SkillCast::Attack { .. } => None,
        };
        let own = every(first.into_iter().chain(after).map(|data| {
            let given = AbilityBuff {
                data: Arc::clone(data),
                board: Arc::clone(board),
            };
            self.grants.push(Grant::skill(&given, origin.name.clone()));
            let to = (Holder::Own, subject(Comes::Given, true));
            origin.nodes(&given, to, templates, &mut self.grants)
        }));
        hits.and(own).map(|_| ())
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
        let to = (Holder::Own, Comes::Own);
        let commons = prefabs.commons(&origin.m.character);
        let passives = passives(commons, to, origin, templates, &mut self.grants);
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
        reach: &impl Fn(&str) -> Result<Reach>,
        templates: &mut Templates<'_>,
    ) -> Result<()> {
        let range = candidate.range_id.as_deref().filter(|id| !id.is_empty());
        let aura = prefab.aura.as_ref();
        if range.is_some()
            && candidate.attack_range().is_none()
            && aura.is_none_or(|aura| aura.tags.is_some())
        {
            let rule = "require none, or talent_override_rangeid_flag for its mode";
            origin.reject("rangeId", Skills(rule));
        }
        if let Some(active) = &prefab.active {
            return self.castable(origin, prefabs, active, attacks, templates);
        }
        // Those of another mode than the first come while it is on the field.
        let own = match mode {
            Some(mode) if mode != self.default_mode => Comes::Given,
            _ => Comes::Own,
        };
        let mut read = |prefabs: &[Arc<BuffData>], holder, comes| {
            let to = (holder, comes);
            passives(prefabs, to, origin, templates, &mut self.grants)
        };
        let attached = read(&prefab.attached, Holder::Healed, Comes::Foreign);
        let passives = read(&prefab.passives, Holder::Own, own);
        let aura = aura.map(|aura| {
            let missing = || origin.reject("rangeId", Data("require a range key"));
            let (among, holder) = match &aura.tags {
                Some(tags) => (Ok(Among::Tagged(tags.clone())), Holder::Tagged),
                None => {
                    let reach = range.ok_or_else(missing).and_then(reach);
                    (reach.map(Among::Others), Holder::Others)
                }
            };
            let buffs = read(&aura.buffs, holder, Comes::Foreign);
            Ok(Aura {
                among: among?,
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
        let mut read = |prefabs: &[Arc<BuffData>], comes| {
            let to = (Holder::Own, comes);
            passives(prefabs, to, origin, templates, &mut self.grants)
        };
        let passives = read(&own.passives, Comes::Own);
        self.blocking = read(&own.blocking, Comes::Given)?;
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
        let mut read = |buffs: &[Arc<BuffData>]| -> Result<Arc<[AbilityBuff]>> {
            let to = (Holder::Own, Comes::Given);
            Ok(passives(buffs, to, origin, templates, &mut self.grants)?.into())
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
            attack.is_some_and(|attack| matches!(attack.start, Start::Cast { rules: Some(_), .. }))
        }
    }
}

/// The buffs `all` for `holder` from this `origin`. Whatever they can give goes to `grants`.
fn passives(
    all: &[Arc<BuffData>],
    (holder, comes): (Holder, Comes),
    origin: &Origin<'_>,
    templates: &mut Templates<'_>,
    grants: &mut Vec<Grant>,
) -> Result<Vec<AbilityBuff>> {
    let board = Arc::new(origin.board.clone());
    every(all.iter().map(|data| {
        let given = AbilityBuff {
            data: Arc::clone(data),
            board: Arc::clone(&board),
        };
        let checked = origin.judge(|f| {
            let own = data.join(&board);
            // A heal would give that of its own board (268CBD8-FC, 273F790-7BC), and a skill has one.
            let key = data.duration_key();
            if data.life == LifeType::Limited && board.number(key).is_none() {
                let field = format!("blackboard[{key}]");
                return Err(f.reject(&field, Data("require the lifetime of the buff")));
            }
            check(f, data, &own)
        });
        let to = subject(comes, !data.alone);
        origin.nodes(&given, (holder, to), templates, grants)?;
        checked?;
        grants.push(Grant::new(&given, holder, origin.name.clone()));
        Ok(given)
    }))
}

/// A buff on the operator that is being read.
fn subject(comes: Comes, grouped: bool) -> Subject {
    Subject {
        comes,
        whose: Whose::Same,
        grouped,
    }
}

/// The template of a buff that a counter, the end or a hit of a skill, or a common ability creates.
pub(super) const EMPTY: &str = "empty";
/// That of a buff that a skill puts on its operator and that holds a mode.
pub(super) const SWITCH_MODE: &str = "switch_mode";
