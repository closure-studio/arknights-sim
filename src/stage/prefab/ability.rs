//! Ability components of a prefab. References below are hierarchy indices, not array positions or names.
use super::projectile::Launcher;
use super::{
    Checked, Component, Faults, Field, Fields, Hierarchy, Raw, Slot, Unused, Value, every, talent,
};
use crate::engine::Blackboard;
use crate::engine::ability::{
    AbilityClass, Animated, BehaviourClass, BuffList, Clock, EasyToStart, Face, ResetAt,
};
use crate::engine::action::ActionList;
use crate::engine::{Fp, Validator};
use crate::entity::{
    AbilityEvent, AbilitySpec, Clips, ComponentKey, DamageType, ELEMENTS, Metadata, MountKind,
    ProjectileData, RangeId, Searches, TargetSource, TargetTiming, TriggerId,
};
use crate::parts::ability::hit::BasicAttack;
use crate::parts::ability::ranged::{self, Destination, Lost, MountGroup, Ranged, Shooting};
use crate::parts::ability::{
    action, attack, aura, buff, group, heal, passive, projectile_aura, tile, toggle,
};
use crate::parts::behaviour::{animation, buff as hook, counter, scale};
use crate::parts::buff::Request;
use crate::parts::checker::{Blocked, Checker};
use crate::parts::node::{Subject, Templates, User};
use crate::parts::{VALIDATORS, find};
use crate::read::Rule::{Abilities, Data, Projectiles};
use std::collections::{BTreeMap, BTreeSet};

use std::sync::Arc;

type Class = Arc<dyn AbilityClass>;
type Behaviour = Arc<dyn BehaviourClass>;
#[cfg(test)]
mod tests;

type AbilityReader = fn(&mut Row<'_, '_, '_>) -> Checked<Class>;
type BehaviourReader = fn(&mut Row<'_, '_, '_>) -> Checked<Behaviour>;
type CheckerReader = fn(&mut Row<'_, '_, '_>) -> Checked<Arc<dyn Checker>>;

// Registry keys are exact, including the namespace. Unknown neighbours are not presumed cosmetic.
const ABILITIES: &[(&str, AbilityReader)] = &[
    ("EmptyAbility", |_| Ok(Arc::new(action::EmptyAbility))),
    ("EmptyAnimatedAbility", |r| Ok(Arc::new(r.animated()?))),
    ("MeleeAttack", melee),
    ("RangedAttack", ranged),
    ("MultiMeleeAttack", |r| multi(r, melee, false)),
    ("MultiRangedAttack", |r| multi(r, several, true)),
    ("Heal", |r| Ok(Arc::new(r.heal(false)?))),
    ("RangedHeal", |r| {
        Ok(Arc::new(heal::RangedHeal {
            base: r.heal(true)?,
            shot: r.shot()?,
            mount: r.mount()?,
        }))
    }),
    ("AnimatedActionCastOnTileAbility", tile_actions),
    ("ProjectileToTileAbility", tile_projectile),
    ("SpawnTokenOnTileByIDAbility", tile_token),
    ("AnimatedActionToOwnerAbility", |r| {
        Ok(Arc::new(action::ToOwner {
            base: r.animated()?,
            actions: r.actions()?,
        }))
    }),
    ("AnimatedActionToTargetAbility", |r| {
        Ok(Arc::new(action::ToTarget {
            base: r.animated()?,
            actions: r.actions()?,
            attack: r.attack_type()?,
            dynamic: r.flag("_useDynamicAttackType")?,
        }))
    }),
    ("ActiveBuffAbility", active),
    ("PassiveBuffAbility", passive),
    ("ToggleablePassiveBuffAbility", toggle),
    ("PassiveAttachmentAbility", attachment),
    ("TriggerWhenTakenDamageAbility", |r| {
        Ok(Arc::new(passive::TakenDamage {
            actions: r.actions()?,
            buffs: r.buffs("_buffs")?,
            include_self: r.flag("_alwaysIncludeSelf")?,
        }))
    }),
    ("AuraAbility", |r| contact(r, false)),
    ("AuraAbilityRealCheck", |r| contact(r, true)),
    ("GlobalAuraAbility", global),
    ("AbilitySequenceGroup", sequence),
    ("AbilityParallelGroup", parallel),
    ("AbilityFirstSucceedGroup", first_succeed),
    ("AbilitySelectableGroup", selectable),
    ("AbilityRandomGroup", random),
    ("EliminateProjectileAbility", |r| {
        Ok(Arc::new(projectile_aura::Eliminate(r.animated()?)))
    }),
    ("ProjectileAuraAbility", projectiles),
];
const BEHAVIOURS: &[(&str, BehaviourReader)] = &[
    ("ProjectileMoveScaleBehaviour", |r| {
        Ok(Arc::new(projectile_aura::MoveScale(r.real("_moveScale")?)))
    }),
    ("ProjectileProbElimateBehaviour", |r| {
        let shown = ["_effectOnEliminatePos", "_audioSignalWhenEliminate"];
        r.c.data.ignore(Unused::Battle, &shown);
        let on_enter = r.flag("_eliminateOnEnter")?;
        Ok(Arc::new(projectile_aura::ProbEliminate { on_enter }))
    }),
    ("NoPreOneshotAnimation", |r| {
        let cap = r.real("_maxAnimScale")?;
        r.f.check(
            cap.is_finite() && cap > 0.,
            "_maxAnimScale",
            Data("require finite positive scale"),
        );
        Ok(Arc::new(animation::NoPre {
            first: r.text("_animWithPre")?.into(),
            next: r.text("_animNoPre")?.into(),
            end: r.text("_endAnim")?.into(),
            cap,
        }))
    }),
    ("BuffAfterAffecting", |r| {
        Ok(Arc::new(hook::AfterAffecting {
            buffs: r.buffs("_buffs")?,
            stop_only: r.flag("_onlyCheckOnStopAffect")?,
        }))
    }),
    ("BuffToOwner", owner_buffs),
    ("BuffToOwnerDuringAbility", |r| {
        Ok(Arc::new(hook::During {
            start: r.event("_startEvent")?,
            end: r.event("_endEvent")?,
            buffs: r.buffs("_buffs")?,
            force: r.flag("_forceFinishBuffOnCastEnd")?,
        }))
    }),
    ("AbilityEventCounter", counter),
    ("ThreePartChannelingAnimation", channeling),
    ("SetAtkScaleAsHostBasedFixed", |_| {
        Ok(Arc::new(scale::HostAttack))
    }),
    ("UpdateAtkScaleByTraitData", |r| {
        Ok(Arc::new(scale::TraitAttack {
            default: r.real("_defaultValue")?,
            overwrite: r.flag("_overwrite")?,
        }))
    }),
];
const CHECKERS: &[(&str, CheckerReader)] = &[("BlockedToggleChecker", |r| {
    Ok(Arc::new(Blocked {
        min: r.int("_blockMinCnt")?,
        max: r.int("_blockMaxCnt")?,
        use_min: r.flag("_useBlockAsMin")?,
        buffs: r.buffs("_buffsToBlockee")?,
    }))
})];

/// The same references as the trigger reader. A collider is looked up by GameObject, like GetComponent.
pub(super) struct Sources<'a, 't> {
    pub hierarchy: &'a Hierarchy<'a>,
    pub character: bool,
    pub searches: &'a mut Searches,
    pub prefabs: &'a super::PrefabData,
    pub board: &'a Blackboard,
    pub user: User<'a>,
    pub templates: Option<&'a mut Templates<'t>>,
    pub clips: Option<&'a Clips>,
}
#[derive(Default)]
pub(super) struct Components {
    pub specs: Vec<AbilitySpec>,
    pub keys: BTreeMap<usize, ComponentKey>,
    visiting: BTreeSet<usize>,
}
struct Row<'r, 'a, 't> {
    f: &'r Faults<'r>,
    c: &'r Component<'a>,
    sources: &'r mut Sources<'a, 't>,
    graph: &'r mut Components,
    children: Vec<(ComponentKey, Option<TriggerId>)>,
    passive: BuffList,
    range: Option<RangeId>,
}
pub(in crate::stage) fn registered(name: &str) -> bool {
    let Some(name) = name.strip_prefix("Torappu.Battle.Abilities.") else {
        return name == "Torappu.Battle.EmptyAbility";
    };
    find(ABILITIES, name).is_some()
        || find(BEHAVIOURS, name).is_some()
        || find(CHECKERS, name).is_some()
}
fn class<'a>(c: &Component<'a>) -> Option<&'a str> {
    match c.name {
        "Torappu.Battle.EmptyAbility" => Some("EmptyAbility"),
        name => name.strip_prefix("Torappu.Battle.Abilities."),
    }
}
fn missing(c: &Component<'_>, user: User<'_>) -> crate::read::Reported {
    Field {
        log: user.log,
        file: c.data.field.file,
        value: c.data.field.value,
        path: c.data.field.path.to_string(),
    }
    .unregistered(c.name)
}
fn read_validator(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    v: &Component<'_>,
    user: User<'_>,
    path: &mut Vec<i64>,
) -> Checked<Validator> {
    if path.contains(&v.id) {
        return Err(f.reject("_validators", Data("require acyclic validator references")));
    }
    let read = find(VALIDATORS, super::common::short(v.name)).ok_or_else(|| missing(v, user))?;
    let mut validator = read(&mut Raw(f, &v.data))?;
    if validator.class.combine().is_some() {
        path.push(v.id);
        for (key, inverted) in [("_validators", false), ("_invertedValidators", true)] {
            let missing = || f.reject(key, Data("require local target validators"));
            for slot in v
                .data
                .get(key)
                .map_err(|_| missing())?
                .elements()
                .map_err(|_| missing())?
            {
                let child = slot
                    .target(&h.ids)
                    .ok()
                    .flatten()
                    .and_then(|k| h.components.get(&k))
                    .ok_or_else(missing)?;
                validator
                    .children
                    .push((inverted, read_validator(f, h, child, user, path)?));
            }
        }
        path.pop();
    }
    v.data.close(f);
    Ok(validator)
}

pub(super) fn reference(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    d: &Slot<'_, '_>,
    key: &'static str,
) -> Checked<Option<usize>> {
    d.get(key)
        .and_then(|s| s.target(&h.ids))
        .map_err(|_| f.reject(key, Data("require a local component reference or null")))
}
/// The buffs that the list `field` asks for, with what their templates do.
pub(super) fn resolved(
    f: &Faults<'_>,
    field: &'static str,
    requests: &[Request],
    board: &Blackboard,
    user: User<'_>,
    templates: Option<&mut Templates<'_>>,
    own: bool,
) -> Checked<BuffList> {
    let Some(t) = templates else {
        if !requests.is_empty() {
            let rule = Abilities("require a buff table for these effects");
            return Err(f.reject(field, rule));
        }
        return Ok(Arc::default());
    };
    let data = every(requests.iter().map(|request| {
        let data = t.buffs.resolve(user, request)?;
        crate::parts::buff::check(f, &data, &data.join(board))?;
        if let Some(name) = data.template.as_deref() {
            t.read(&[(name, Subject { own })], &data.join(board), user)?;
        }
        Ok(data)
    }))?;
    Ok(data.into())
}
/// The nodes of the `_actions` of a component.
pub(super) fn actions(
    f: &Faults<'_>,
    data: &Slot<'_, '_>,
    board: &Blackboard,
    user: User<'_>,
    templates: Option<&mut Templates<'_>>,
) -> Checked<ActionList> {
    let missing = |_| f.reject("_actions", Data("require an ActionArray"));
    let d = data.get("_actions").map_err(missing)?;
    d.unset(f, Abilities, &["SerializedObjectReferences"]);
    let state = d.get("SerializedState");
    let state = state
        .and_then(|s| s.field.string())
        .map_err(|_| f.reject("_actions.SerializedState", Data("require serialized JSON")))?;
    let value: Value = serde_json::from_str(state).map_err(|_| {
        let rule = Data("require a JSON list or null");
        f.reject("_actions.SerializedState", rule)
    })?;
    let field = Field {
        file: d.field.file,
        log: user.log,
        path: format!("{}.SerializedState", d.field.path),
        value: &value,
    };
    let missing = || f.reject("_actions", Abilities("require action templates"));
    templates
        .ok_or_else(missing)?
        .ability_actions(field, board, user)
}
/// The validator that the field `key` refers to.
pub(super) fn validator(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    data: &Slot<'_, '_>,
    key: &'static str,
    user: User<'_>,
) -> Checked<Option<Validator>> {
    let Some(k) = reference(f, h, data, key)? else {
        return Ok(None);
    };
    let missed = || f.reject(key, Data("require a target validator"));
    let v = h.components.get(&k).ok_or_else(missed)?;
    let own = f.below(&format!("{key}."));
    read_validator(&own, h, v, user, &mut Vec::new()).map(Some)
}
pub(super) fn mount(f: &Faults<'_>, number: i32) -> Checked<MountKind> {
    let kind = u8::try_from(number).ok().filter(|kind| *kind < 30);
    let missing = || f.reject("_mountPointType", Data("require a MountPointType"));
    kind.map(MountKind).ok_or_else(missing)
}
impl Components {
    pub(super) fn from_specs(specs: Vec<AbilitySpec>) -> Self {
        Self {
            specs,
            ..Self::default()
        }
    }
    /// A shared PPtr has a single component and a single board even across different parents.
    pub(super) fn read(
        &mut self,
        f: &Faults<'_>,
        s: &mut Sources<'_, '_>,
        index: usize,
    ) -> Checked<ComponentKey> {
        if let Some(key) = self.keys.get(&index) {
            return Ok(*key);
        }
        if !self.visiting.insert(index) {
            return Err(f.reject("_abilities", Data("require acyclic ability references")));
        }
        let result = self.component(f, s, index);
        self.visiting.remove(&index);
        let spec = result?;
        let key = ComponentKey(self.specs.len());
        self.specs.push(spec);
        self.keys.insert(index, key);
        Ok(key)
    }
    fn component(
        &mut self,
        f: &Faults<'_>,
        s: &mut Sources<'_, '_>,
        index: usize,
    ) -> Checked<AbilitySpec> {
        let h = s.hierarchy;
        let c = h
            .components
            .get(&index)
            .ok_or_else(|| f.reject("ability", Data("require a component, not a GameObject")))?;
        let read = class(c)
            .and_then(|key| find(ABILITIES, key))
            .ok_or_else(|| missing(c, s.user))?;
        super::combat::awakes(f, h, c.owner);
        let mut row = Row {
            c,
            f,
            sources: s,
            graph: self,
            children: Vec::new(),
            passive: Arc::default(),
            range: None,
        };
        let built = read(&mut row);
        let meta = row.metadata(h.nodes[c.owner].name);
        let selector = reference(f, h, &c.data, "_selector").and_then(|v| {
            v.map(|k| {
                let component = h
                    .components
                    .get(&k)
                    .ok_or_else(|| f.reject("_selector", Data("require a selector component")))?;
                let selector = super::search::selector(
                    &f.below("_selector."),
                    h,
                    Some(component.id),
                    row.sources.character,
                    built.as_ref().is_ok_and(|part| part.targets_tiles()),
                )?;
                Ok(selector.set_up(row.sources.searches))
            })
            .transpose()
        });
        let mut behaviours = Vec::new();
        let mut errors = None;
        for (&key, part) in &h.components {
            if key == index || part.owner != c.owner || !part.mono {
                continue;
            }
            let Some(name) = class(part) else {
                continue;
            };
            if matches!(
                name,
                "UberEffectEmitter" | "SimpleEffectEmitter" | "SoundEmitter"
            ) {
                continue;
            }
            if find(CHECKERS, name).is_some() || find(ABILITIES, name).is_some() {
                continue;
            }
            let Some(read) = find(BEHAVIOURS, name) else {
                errors = Some(missing(part, row.sources.user));
                continue;
            };
            let path = f.below(&format!("{name}[{}].", part.id));
            let mut neighbour = Row {
                c: part,
                f: &path,
                sources: row.sources,
                graph: row.graph,
                children: Vec::new(),
                passive: Arc::default(),
                range: None,
            };
            match read(&mut neighbour) {
                Ok(v) => {
                    part.data.close(&path);
                    behaviours.push(v);
                }
                Err(e) => errors = Some(e),
            }
        }
        // A failed reader may have stopped before valid fields. They are not unknown fields.
        if built.is_ok() && meta.is_ok() {
            c.data.close(f);
        }
        if let Some(e) = errors {
            return Err(e);
        }
        Ok(AbilitySpec {
            class: built?,
            meta: Arc::new(meta?),
            selector: selector?,
            range: row.range,
            behaviours,
            children: row.children,
            active: h.chain(c.owner).all(|n| h.nodes[n].active),
        })
    }
}
impl Row<'_, '_, '_> {
    fn metadata(&self, object: &str) -> Checked<Metadata> {
        let d = self
            .c
            .data
            .get("_metadata")
            .map_err(|_| self.f.reject("_metadata", Data("require ability metadata")))?;
        let mut meta = Raw(self.f, &d);
        Ok(Metadata {
            name: meta
                .word("namedAsAlias")?
                .as_deref()
                .unwrap_or(object)
                .into(),
            object_name: object.into(),
            prefix: meta.word("blackboardPrefix")?.unwrap_or_default().into(),
            signal: Raw(self.f, &self.c.data)
                .word("_overrideSignalId")?
                .map(Arc::from),
            interrupt_on_detach: self.flag("_interruptAbilityOnDetach")?,
            passive_on_dummy: self.flag("_attachPassiveBuffsOnDummy")?,
            ignore_dead: self.flag("_ignoreIfOwnerDead")?,
            force_harm: self.flag("_forceAsDmgOrHealAbility")?,
            passive: self.passive.clone(),
        })
    }
    fn flag(&self, key: &'static str) -> Checked<bool> {
        Raw(self.f, &self.c.data).truth(key)
    }
    fn int(&self, key: &'static str) -> Checked<i32> {
        Raw(self.f, &self.c.data).whole(key)
    }
    fn real(&self, key: &'static str) -> Checked<f32> {
        Raw(self.f, &self.c.data).real(key)
    }
    fn text(&self, key: &'static str) -> Checked<String> {
        Ok(Raw(self.f, &self.c.data).word(key)?.unwrap_or_default())
    }
    fn event(&self, key: &'static str) -> Checked<AbilityEvent> {
        AbilityEvent::ALL
            .get(self.int(key)? as usize)
            .copied()
            .ok_or_else(|| {
                self.f
                    .reject(key, Data("require an AbilityStandard event from 0 to 8"))
            })
    }
    fn buffs(&mut self, key: &'static str) -> Checked<BuffList> {
        let buffs = talent::buffs(self.f, self.c, key, talent::anywhere)?;
        let own = class(self.c) == Some("AnimatedActionToOwnerAbility")
            || matches!(
                key,
                "_passiveBuffs" | "_unmanagedBuffsWhenToggleOn" | "_buffsWhenToggleOff"
            )
            || key == "_buffs"
                && !matches!(
                    class(self.c),
                    Some("AuraAbility" | "GlobalAuraAbility" | "AuraAbilityRealCheck")
                );
        let Sources {
            board,
            user,
            ref mut templates,
            ..
        } = *self.sources;
        resolved(
            self.f,
            key,
            &buffs,
            board,
            user,
            templates.as_deref_mut(),
            own,
        )
    }
    fn actions(&mut self) -> Checked<ActionList> {
        let Sources {
            board,
            user,
            ref mut templates,
            ..
        } = *self.sources;
        actions(self.f, &self.c.data, board, user, templates.as_deref_mut())
    }
    fn validator(&self) -> Checked<Option<Validator>> {
        let h = self.sources.hierarchy;
        validator(
            self.f,
            h,
            &self.c.data,
            "_targetValidator",
            self.sources.user,
        )
    }
    fn shot(&mut self) -> Checked<Arc<ProjectileData>> {
        let key = self.text("_projectileKey")?;
        self.projectile("_projectileKey", &key)
    }
    fn projectile(&mut self, field: &'static str, key: &str) -> Checked<Arc<ProjectileData>> {
        let by = Launcher {
            board: self.sources.board,
            user: self.sources.user,
            templates: self.sources.templates.as_deref_mut(),
        };
        let prefabs = self.sources.prefabs;
        prefabs.projectile(&self.f.below(&format!("{field} ")), key, by)
    }
    fn mount(&self) -> Checked<MountKind> {
        mount(self.f, self.int("_mountPointType")?)
    }
    fn easy(&self) -> Checked<EasyToStart> {
        let reset = match self.int("_resetCdStrategy")? {
            0 => ResetAt::Never,
            1 => ResetAt::Half,
            2 => ResetAt::Frame,
            3 => ResetAt::Epsilon,
            _ => {
                return Err(self.f.reject(
                    "_resetCdStrategy",
                    Data("require a reset strategy from 0 to 3"),
                ));
            }
        };
        Ok(EasyToStart {
            event: self.flag("_waitForAttackEvent")?,
            break_on_death: self.flag("_interuptIfTargetDead")?,
            reset,
        })
    }
    fn animated(&mut self) -> Checked<Animated> {
        let base = self.easy()?;
        let source = match self.int("_selectTargetSource")? {
            0 => TargetSource::None,
            1 => TargetSource::Owner,
            2 => TargetSource::Input,
            3 => TargetSource::Point,
            4 => TargetSource::Grid,
            _ => {
                return Err(self
                    .f
                    .reject("_selectTargetSource", Data("require a source from 0 to 4")));
            }
        };
        let timing = match self.int("_selectTargetTiming")? {
            0 => TargetTiming::Start,
            1 => TargetTiming::Each,
            2 => TargetTiming::Lost,
            3 => TargetTiming::First,
            _ => {
                return Err(self
                    .f
                    .reject("_selectTargetTiming", Data("require a timing from 0 to 3")));
            }
        };
        let key = self.text("_cooldownKey")?;
        let clock = match self.int("_timeMode")? {
            0 => Clock::Attack,
            1 => Clock::Animation,
            2 => Clock::Specified,
            3 => Clock::Board(key.into()),
            _ => {
                return Err(self
                    .f
                    .reject("_timeMode", Data("require a clock from 0 to 3")));
            }
        };
        let face = match (
            self.flag("_faceToTarget")?,
            self.flag("_faceToDefault")?,
            self.flag("_faceToFront")?,
            self.flag("_faceToFirstCastTarget")?,
        ) {
            (true, ..) => Face::Target,
            (_, true, ..) => Face::Default,
            (_, _, true, _) => Face::Front,
            (_, _, _, true) => Face::First,
            _ => Face::Keep,
        };
        let keys: [Arc<str>; 3] = [
            self.text("_animKey")?.into(),
            self.text("_downAnimKey")?.into(),
            self.text("_upAnimKey")?.into(),
        ];
        if base.event || matches!(clock, Clock::Animation) {
            for (key, field) in keys.iter().zip(["_animKey", "_downAnimKey", "_upAnimKey"]) {
                self.f.check(
                    key.is_empty()
                        || self
                            .sources
                            .clips
                            .is_none_or(|clips| clips.0.contains_key(key)),
                    field,
                    Abilities("require a clip of the unit's own skeleton for timing"),
                );
            }
        }
        Ok(Animated {
            force_face: self.flag("_forceFaceToDirection")?,
            first_down: self.flag("_checkFaceToFirstCastTargetDownAttack")?,
            base,
            source,
            timing,
            clock,
            face,
            keys,
            ends: [
                self.text("_endAnimKey")?.into(),
                self.text("_downEndAnimKey")?.into(),
                self.text("_upEndAnimKey")?.into(),
            ],
            period: self.real("_cooldown")?,
            delay: self.real("_preDelay")?,
            escape: self.c.data.seconds(self.f, "_escapeTime")?,
            cap: self.real("_maxAnimScale")?,
            include: self.flag("_alwaysIncludeTarget")?,
            empty: self.flag("_allowNoTarget")?,
            only_last: self.flag("_onlyPlayEndAnimWhenIsLastAbility")?,
            slow: self.flag("_affectedBySlowDown")?,
            ignore_palsy: self.flag("_ignorePalsyInterrupt")?,
            buffs: self.buffs("_activeBuffs")?,
        })
    }
    fn damage(&self, key: &'static str) -> Checked<Option<DamageType>> {
        match self.int(key)? {
            0 => Ok(None),
            1 => Ok(Some(DamageType::Physical)),
            2 => Ok(Some(DamageType::Arts)),
            3 => Ok(Some(DamageType::Pure)),
            _ => Err(self.f.reject(
                key,
                Abilities("require none, physical, magical or pure damage"),
            )),
        }
    }
    fn attack_type(&self) -> Checked<u8> {
        match self.int("_attackType")? {
            n @ (0 | 1 | 2 | 4) => Ok(n as u8),
            8 => Ok(crate::entity::ADDITION),
            _ => Err(self
                .f
                .reject("_attackType", Data("require a SourceAttackType"))),
        }
    }
    fn basic(&mut self) -> Checked<BasicAttack> {
        self.attack(false)
    }
    fn attack(&mut self, tiles: bool) -> Checked<BasicAttack> {
        let element = match self.int("_elementDamageType")? {
            0 => None,
            n => Some(
                ELEMENTS
                    .iter()
                    .copied()
                    .find(|&e| e as i32 == n)
                    .ok_or_else(|| {
                        self.f
                            .reject("_elementDamageType", Data("require an ElementType"))
                    })?,
            ),
        };
        let kind = self.damage("_damageType")?.ok_or_else(|| {
            self.f
                .reject("_damageType", Abilities("require a main damage type"))
        })?;
        Ok(BasicAttack {
            base: self.animated()?,
            kind,
            extra: if tiles {
                None
            } else {
                self.damage("_extraDamageType")?
            },
            scale: Fp::from_float(self.real("_atkScale")?),
            key: self.text("_atkScaleKey")?,
            attack: self.attack_type()?,
            dynamic: self.flag("_useDynamicAttackType")?,
            deliver: !tiles && self.flag("_deliveryParaWhenReplaceActionNode")?,
            element,
            ratio: self.real("_epDamageRatio")?,
        })
    }
    fn heal(&mut self, ranged: bool) -> Checked<heal::Heal> {
        Ok(heal::Heal {
            base: self.animated()?,
            hp_ratio: self.flag("_isHpRatio")?,
            continuous: self.flag("_isCont")?,
            ignore_free: self.flag("_ignoreHealFree")?,
            no_node: self.flag("_hasNoActionNode")?,
            ep: self.flag("_applyEPHeal")?,
            scale_ep: self.flag("_applyHealScaleToEPHealScale")?,
            force_cached: ranged && self.flag("_useCachedAtkOnly")?,
        })
    }
}
fn tiles<T: AbilityClass + 'static>(r: &Row<'_, '_, '_>, base: T) -> Checked<Class> {
    r.c.data.ignore(
        Unused::Battle,
        &[
            "_startEffect",
            "_extraStartEffects",
            "_tileEffect",
            "_tileHoldEffect",
            "_finishStartEffectsOnCastOnTile",
            "_castTileEffectsOnCastStart",
            "_finishTileEffectsOnCastOnTile",
            "_finishTileEffectsOnCastEnd",
            "_finishTileStartEffectWhenCast",
            "_finishStartEffectsOnDetached",
            "_finishTileEffectsOnDetached",
        ],
    );
    Ok(Arc::new(tile::Tiles {
        base,
        face: r.flag("_faceToTile")?,
        include: r.flag("_alwaysIncludeInputTargetRootTile")?,
        root: r.flag("_useOwnerRootTileAsTargetSource")?,
    }))
}
fn tile_actions(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    // 3046CCC: no damage node on a plain tile action.
    r.c.data.ignore(Unused::Native, &["_useDynamicAttackType"]);
    let action = tile::Action {
        base: r.animated()?,
        actions: r.actions()?,
    };
    tiles(r, action)
}
fn tile_projectile(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    let attack = r.attack(true);
    let own = Shooting {
        shot: r.shot()?,
        mount: r.mount()?,
        group: None,
        to: Destination::TargetTile,
        lost: Lost::Nowhere,
        cached: r
            .flag("_useCachedAtkOnly")?
            .then_some(r.flag("_transferSource")?),
        waits: r.flag("_waitForProjectileInvalid")?,
        keeps: true,
        tells_end: r.flag("_fireAttackFinishWhenProjectileInvalid")?,
        anim_end: Some(r.real("_minPostDelayWhenProjectileInvalid")?),
        tells_start: false,
    };
    let base = Ranged {
        base: attack?,
        own,
        kind: ranged::Plain,
    };
    tiles(
        r,
        tile::Projectile {
            base,
            keep: r.flag("_notClearProjectileOnCastStart")?,
            clear: r.flag("_finishProjectileWhenCastStart")?,
        },
    )
}
fn tile_token(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.c.data.ignore(Unused::Native, &["_useDynamicAttackType"]);
    let base = tile::Action {
        base: r.animated()?,
        actions: r.actions()?,
    };
    let overlay = if r.flag("_addBuffsIfOverlay")? {
        Some(r.buffs("_buffsToExistToken")?)
    } else {
        r.c.data.ignore(Unused::Native, &["_buffsToExistToken"]);
        None
    };
    let spawned = if r.flag("_addBuffsToSpawnedToken")? {
        r.buffs("_buffsToToken")?
    } else {
        r.c.data.ignore(Unused::Native, &["_buffsToToken"]);
        Arc::default()
    };
    let key = r.text("_tokenId")?;
    if key.is_empty() {
        return Err(r.f.reject("_tokenId", Data("require a linked token id")));
    }
    let way = u8::try_from(r.int("_applyWay")?)
        .map_err(|_| r.f.reject("_applyWay", Data("require an ApplyWay")))?;
    tiles(
        r,
        tile::ById {
            base,
            key,
            overlay,
            spawned,
            way,
            via_host: r.flag("_useOwnerHost")?,
            direction: r.flag("_useOwnerDirection")?,
            max: r.flag("_checkTokenMaxDeployCnt")?,
            force: r.flag("_forceSpawn")?,
            refresh: r.flag("_refreshTokenCardCooldown")?,
        },
    )
}
fn melee(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    Ok(Arc::new(attack::MeleeAttack {
        base: r.basic()?,
        input_first: r.flag("_alwaysPutIncludeTargetFirst")?,
    }))
}
fn ranged(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    shooting(r, Ok(ranged::Plain))
}
fn several(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    let kind = r.several();
    shooting(r, kind)
}
fn shooting<K: ranged::RangedKind>(r: &mut Row<'_, '_, '_>, kind: Checked<K>) -> Checked<Class> {
    // Only the preloading asks for them (303185C).
    r.c.data.ignore(Unused::Battle, &["_extraProjectileKeys"]);
    let to = match r.int("_projectileDestination")? {
        0 => Destination::Target,
        1 => Destination::Input,
        2 => Destination::TargetPlace,
        3 => Destination::TargetTile,
        4 => Destination::OverTile,
        _ => {
            let rule = Data("require a ProjectileDestinationType");
            return Err(r.f.reject("_projectileDestination", rule));
        }
    };
    let (point, tile) = (
        r.flag("_emitToInputPosWhenTargetIsInvalid")?,
        r.flag("_emitToInputRootTileWhenTargetIsInvalid")?,
    );
    // 302DF04 asks for the tile first.
    let lost = match (tile, point) {
        (true, _) => Lost::Tile,
        (_, true) => Lost::Point,
        _ => Lost::Nowhere,
    };
    let (cached, transfers) = (r.flag("_useCachedAtkOnly")?, r.flag("_transferSource")?);
    let (at_end, least) = (
        r.flag("_waitForAnimEndWhenProjectileInvalid")?,
        r.real("_minPostDelayWhenProjectileInvalid")?,
    );
    // A missing projectile does not hide what else is refused.
    let (base, shot) = (r.basic(), r.shot());
    let own = Shooting {
        shot: shot?,
        mount: r.mount()?,
        group: r.mount_group()?,
        to,
        lost,
        cached: cached.then_some(transfers),
        waits: r.flag("_waitForProjectileInvalid")?,
        keeps: r.flag("_notClearProjectileWhenCastEnd")?,
        tells_end: r.flag("_fireAttackFinishWhenProjectileInvalid")?,
        anim_end: at_end.then_some(least),
        tells_start: r.flag("_fireCreateProjectileEvent")?,
    };
    Ok(Arc::new(Ranged {
        base: base?,
        own,
        kind: kind?,
    }))
}
fn multi(r: &mut Row<'_, '_, '_>, read: AbilityReader, ranged: bool) -> Checked<Class> {
    r.c.data.flags(r.f, Abilities, &[("_splitDamage", 0)]);
    let mut refresh_target = None;
    if ranged {
        let first = "_castToFirstRoundTargetLocationsAtProjectileBirth";
        r.c.data.flags(r.f, Projectiles, &[(first, 0)]);
    } else {
        let h = r.sources.hierarchy;
        let key = "_refreshInputTargetTrigger";
        let pointer = reference(r.f, h, &r.c.data, key)?;
        if r.flag("_refreshInputTargetOnCheckSpell")? {
            refresh_target = Some(match pointer {
                None => attack::Refresh::Current,
                Some(k) => {
                    let component = h
                        .components
                        .get(&k)
                        .ok_or_else(|| r.f.reject(key, Data("require a trigger component")))?;
                    let trigger =
                        super::search::any_trigger(r.f, h, component.id, r.sources.character)?;
                    attack::Refresh::Trigger(trigger.set_up(r.sources.searches))
                }
            });
        }
    }
    Ok(Arc::new(attack::MultiAttack {
        base: read(r)?,
        additional: r.int("_additionalTimes")?,
        delta: r.real("_triggerDelta")?,
        events: r.flag("_waitAttackEventForAllAttacks")?,
        first_actions: ranged && r.flag("_onlyFeedActionsToFirstOne")?,
        first_buffs: r.flag("_onlyFeedActiveBuffToFirstOne")?,
        last_buffs: r.flag("_onlyFeedActiveBuffToLastOne")?,
        single_after_first: ranged && r.flag("_limitToOneTargetAfterFirstRound")?,
        refresh_times: r.flag("_refreshTimesOnCastStart")?,
        refresh_check: !ranged && r.flag("_refreshTimesOnCheckAnotherSpell")?,
        wait_attack: r.flag("_waitForAttackEvent")?,
        refresh_target,
        min_post: if ranged {
            Fp::from(0)
        } else {
            Fp::from_float(r.real("_minPostDelay")?)
        },
    }))
}

fn active(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.passive = r.buffs("_passiveBuffs")?;
    Ok(Arc::new(buff::ActiveBuff {
        base: r.easy()?,
        buffs: r.buffs("_buffs")?,
        casting: r.flag("_waitForCasting")?,
        update_on_spell: r.flag("_updateLifetimeWhenSpellStart")?,
        early: r.flag("_checkBuffEarlyFinish")?,
        ignore_infinite: r.flag("_ignoreInfiniteBuffCooldown")?,
        duration: r.flag("_enableUpdateCooldown")?,
        pre: Fp::from_float(r.real("_preDelay")?),
        escape: Fp::from_float(r.real("_escapeTime")?),
    }))
}
fn passive(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.passive = r.buffs("_buffs")?;
    Ok(Arc::new(passive::Passive))
}
fn attachment(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.passive = r.buffs("_buffs")?;
    let families = r.int("_targetFamilyMask")? as u32;
    if families & !31 != 0 {
        return Err(r.f.reject(
            "_targetFamilyMask",
            Data("require only ability family bits"),
        ));
    }
    Ok(Arc::new(passive::PassiveAttachment {
        families,
        buffs: r.buffs("_additiveActiveBuffs")?,
        key: r.text("_probKey")?,
        check: r.validator()?,
    }))
}
fn toggle(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.passive = r.buffs("_buffs")?;
    let h = r.sources.hierarchy;
    let c = reference(r.f, h, &r.c.data, "_checker")?
        .and_then(|k| h.components.get(&k))
        .ok_or_else(|| r.f.reject("_checker", Data("require a toggle checker")))?;
    let read = class(c)
        .and_then(|key| find(CHECKERS, key))
        .ok_or_else(|| missing(c, r.sources.user))?;
    let f = r.f.below("_checker.");
    let checker = read(&mut Row {
        c,
        f: &f,
        sources: r.sources,
        graph: r.graph,
        children: Vec::new(),
        passive: Arc::default(),
        range: None,
    });
    c.data.close(&f);
    Ok(Arc::new(toggle::Toggle {
        checker: checker?,
        inverse: r.flag("_isInverseToggle")?,
        off_on_detach: r.flag("_setToggleFalseOnDetached")?,
        unmanaged: r.buffs("_unmanagedBuffsWhenToggleOn")?,
        off: r.buffs("_buffsWhenToggleOff")?,
    }))
}
fn grants(r: &mut Row<'_, '_, '_>) -> Checked<aura::Grants> {
    r.passive = r.buffs("_passiveBuffs")?;
    let own = match r.int("_selfOption")? {
        0 => aura::SelfOption::Default,
        1 => aura::SelfOption::Include,
        2 => aura::SelfOption::Exclude,
        _ => {
            return Err(r
                .f
                .reject("_selfOption", Data("require default, include or exclude")));
        }
    };
    let check = r.validator()?.ok_or_else(|| {
        r.f.reject("_targetValidator", Data("require the aura validator"))
    })?;
    Ok(aura::Grants {
        own,
        check,
        buffs: r.buffs("_buffs")?,
        remove: r.flag("_removeBuffWhenAbilityDetached")?,
    })
}
fn contact(r: &mut Row<'_, '_, '_>, real_check: bool) -> Checked<Class> {
    let range = super::search::range(r.f, r.sources.hierarchy, r.c.owner)?;
    r.range = Some(r.sources.searches.range(range));
    Ok(Arc::new(aura::Aura {
        grants: grants(r)?,
        real_check,
        leave: r.flag("_removeBuffWhenTargetLeave")?,
        once: r.flag("_onlyAddBuffOnceForEachTarget")?,
        fake_death: r.flag("_ignoreOwnerFakeDeath")?,
    }))
}
fn projectiles(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    let h = r.sources.hierarchy;
    let range = super::search::range(r.f, h, r.c.owner)?;
    r.range = Some(r.sources.searches.range(range));
    r.c.data.ignore(Unused::Battle, &["_effects"]);
    let key = "_projectileValidator";
    let check = reference(r.f, h, &r.c.data, key)?;
    let missing = || r.f.reject(key, Data("require a ProjectileValidator"));
    let check = check
        .map(|index| &h.components[&index].data)
        .ok_or_else(missing)?;
    let f = &r.f.below(&format!("{key}."));
    let mut own = Raw(f, check);
    let (checks, kind) = (
        own.truth("_verifyProjectileType")?,
        own.whole("_projectileType")?,
    );
    let aura = projectile_aura::ProjectileAura(projectile_aura::Check {
        graphic_exclude: own.truth("_graphicExclude")?,
        side: own.whole("_targetSide")? as u8,
        kind: checks.then_some(kind as u8),
        keys: own.words("_projectileKeys")?,
        own_only: own.truth("_onlySourceIsMe")?,
    });
    check.close(f);
    Ok(Arc::new(aura))
}
fn global(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    let seconds = r.real("_interval")?;
    let interval = if r.flag("_forceTick")? {
        let period = Fp::from_float(seconds);
        if period <= Fp::from(0) {
            return Err(r
                .f
                .reject("_interval", Data("require a positive refresh period")));
        }
        Some(period)
    } else {
        None
    };
    r.c.data
        .ignore(Unused::Battle, &["_onlyDetectCurrentMapLayer"]);
    Ok(Arc::new(aura::GlobalAura {
        grants: grants(r)?,
        interval,
        only_initial: r.flag("_onlyDetactTargetWhenStarted")?,
        listen_reborn: r.flag("_listenUnitRebornEvent")?,
        remove_first: r.flag("_tryRemoveBuffFirstWhenReborn")?,
        durable: r.flag("_useDurableRallyPointLikeSwitch")?,
        disappear: r.flag("_clearBuffsWhenDisappear")?,
        by_key: r.flag("_forceRemoveAllBuffsByKey")?,
        include_reborn: r.flag("_removeBuffIncludeReborning")?,
        exclude_reborn: r.flag("_excludeReborningEntity")?,
    }))
}

impl Row<'_, '_, '_> {
    /// What only a MultiRangedAttack says of its projectiles.
    fn several(&mut self) -> Checked<attack::Several> {
        let field = "_additionalProjectiles";
        let missing = |_| self.f.reject(field, Data("require projectile names"));
        let names = self.c.data.get(field).map_err(missing)?;
        let names = names.elements().map_err(missing)?;
        let names = every(names.map(|name| {
            let name = name.field.string().map_err(missing)?;
            Ok(name.to_owned())
        }));
        let (many, one) = (
            self.flag("_useMultiAdditionalProjectiles")?,
            self.text("_additionalProjectile")?,
        );
        let (field, names) = match names? {
            names if many && !names.is_empty() => (field, names),
            _ if one.is_empty() => (field, Vec::new()),
            _ => ("_additionalProjectile", vec![one]),
        };
        let mut later = Vec::new();
        for name in &names {
            later.push(self.projectile(field, name)?);
        }
        let field = "_hookTheLastProjectile";
        let last = self.text(field)?;
        let last = (!last.is_empty()).then(|| self.projectile(field, &last));
        let (used, field) = (self.flag("_enableMountPointGroup")?, "_mountPointGroup");
        let missing = |_| {
            self.f
                .reject(field, Data("require a list of MountPointType"))
        };
        let points = self.c.data.get(field).map_err(missing)?;
        let points = points.elements().map_err(missing)?;
        let points = every(points.map(|p| mount(self.f, p.field.int().map_err(missing)?)))?;
        Ok(attack::Several {
            later,
            last: last.transpose()?,
            mounts: if used { points } else { Vec::new() },
        })
    }
    fn mount_group(&self) -> Checked<Option<MountGroup>> {
        let used = self.flag("_useMountGroup")?;
        let (field, path) = ("_mountGroup", self.f.below("_mountGroup."));
        let missing = |_| self.f.reject(field, Data("require a MountPointGroup"));
        let group = self.c.data.get(field).map_err(missing)?;
        let random = Raw(&path, &group).whole("loopType")? == 0;
        let points = group.get("mountPoints").map_err(missing)?;
        let points = points.elements().map_err(missing)?;
        let points = every(points.map(|point| mount(&path, point.field.int().map_err(missing)?)));
        Ok(Some(MountGroup {
            random,
            points: points?,
        })
        .filter(|_| used))
    }
    fn index(&self, field: &'static str, n: i32) -> Checked<usize> {
        let i = n as usize;
        (i < self.children.len()).then_some(i).ok_or_else(|| {
            self.f
                .reject(field, Data("require an index of a child ability"))
        })
    }
    fn array(&self, field: &'static str) -> Checked<Slot<'_, '_>> {
        self.c
            .data
            .get(field)
            .map_err(|_| self.f.reject(field, Data("require an array")))
    }
    fn add_children(&mut self, field: &'static str) -> Checked<Vec<group::Selection>> {
        let h = self.sources.hierarchy;
        let array = self
            .c
            .data
            .get(field)
            .map_err(|_| self.f.reject(field, Data("require an array of abilities")))?;
        let entries = array
            .elements()
            .map_err(|_| self.f.reject(field, Data("require an array of abilities")))?;
        let mut selections = Vec::new();
        for (i, entry) in entries.enumerate() {
            let path = self.f.below(&format!("{field}[{i}]."));
            let (index, trigger) = if field == "_abilityConfigs" {
                let mut raw = Raw(&path, &entry);
                entry.flags(&path, Abilities, &[("_checkInputTargetInTrigger", 0)]);
                selections.push(group::Selection {
                    input: raw.truth("_useInputTarget")?,
                    trigger_direct: raw.truth("_alwaysUseTrigger")?,
                });
                let t = reference(&path, h, &entry, "_trigger")?
                    .map(|k| {
                        let component = h.components.get(&k).ok_or_else(|| {
                            path.reject("_trigger", Data("require a trigger component"))
                        })?;
                        let trigger = super::search::any_trigger(
                            &path,
                            h,
                            component.id,
                            self.sources.character,
                        )?;
                        Ok(trigger.set_up(self.sources.searches))
                    })
                    .transpose()?;
                (reference(&path, h, &entry, "_ability")?, t)
            } else {
                (
                    entry
                        .target(&h.ids)
                        .map_err(|_| path.reject("", Data("require a local child reference")))?,
                    None,
                )
            };
            let key = self.graph.read(
                &path,
                self.sources,
                index.ok_or_else(|| path.reject("", Data("require a child ability")))?,
            )?;
            self.children.push((key, trigger));
        }
        if self.children.is_empty() {
            return Err(self
                .f
                .reject(field, Abilities("require at least one child ability")));
        }
        Ok(selections)
    }
    fn group<G: group::Plan>(
        &self,
        plan: G,
        clear: bool,
        interrupt: bool,
        escape: bool,
    ) -> Checked<Class> {
        let speed = match self.int("_timeMode")? {
            0 => true,
            1..=3 => false,
            _ => {
                return Err(self
                    .f
                    .reject("_timeMode", Data("require a clock from 0 to 3")));
            }
        };
        Ok(Arc::new(group::Group {
            plan: Arc::new(plan),
            speed,
            after_attach: self.flag("_updateCooldownAfterSubAbilitiesAttached")?,
            clear,
            interrupt,
            escape,
        }))
    }
    fn group_period(&self) -> Checked<usize> {
        self.c.data.flags(self.f, Abilities, &[("_category", 4)]);
        self.index("_coolDownAbilityIndex", self.int("_coolDownAbilityIndex")?)
    }
}
fn parallel(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.add_children("_abilities")?;
    let main = reference(r.f, r.sources.hierarchy, &r.c.data, "_mainAbility")?
        .map(|key| {
            r.children
                .iter()
                .position(|(c, _)| r.graph.keys.get(&key) == Some(c))
                .ok_or_else(|| {
                    r.f.reject("_mainAbility", Data("require a child of this group"))
                })
        })
        .transpose()?;
    r.group(
        group::Parallel {
            check_children: r.flag("_alsoCheckChildrenAffecting")?,
            finish_all: r.flag("_finishAllAbilitiesIfOneFinish")?,
            main,
        },
        true,
        r.flag("_alsoInterruptSubAbilities")?,
        r.flag("_useEscaptime")?,
    )
}
fn sequence(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.add_children("_abilities")?;
    let mut interruptible = Vec::new();
    let indices = r.array("_interruptableSubAbilityIndice")?;
    for v in indices.elements().map_err(|_| {
        r.f.reject(
            "_interruptableSubAbilityIndice",
            Data("require an array of indices"),
        )
    })? {
        let n = v.field.int().map_err(|_| {
            r.f.reject(
                "_interruptableSubAbilityIndice",
                Data("require child indices"),
            )
        })?;
        interruptible.push(r.index("_interruptableSubAbilityIndice", n)?);
    }
    let mut loops = Vec::new();
    let enabled = r.flag("_enableLoop")?;
    let settings = r.array("_abilityLoopSettings")?;
    for row in settings.elements().map_err(|_| {
        r.f.reject(
            "_abilityLoopSettings",
            Data("require an array of loop settings"),
        )
    })? {
        if !enabled {
            row.ignore(Unused::Native, &["loopIndex", "validator"]);
            continue;
        }
        let index = r.index("loopIndex", Raw(r.f, &row).whole("loopIndex")?)?;
        let h = r.sources.hierarchy;
        let v = reference(r.f, h, &row, "validator")?
            .and_then(|k| h.components.get(&k))
            .ok_or_else(|| r.f.reject("validator", Data("require a loop validator")))?;
        loops.push((
            index,
            read_validator(r.f, r.sources.hierarchy, v, r.sources.user, &mut Vec::new())?,
        ));
    }
    r.group(
        group::Sequence {
            skip_repeated_data: r.flag("_setDataExceptRedundance")?,
            stop_if_idle: r.flag("_stopMoveNextWhenNotCasting")?,
            longest: r.flag("_useLongestAbilityCooldown")?,
            always_next: r.flag("_alwaysNext")?,
            skip_failed: r.flag("_forceNextIfCastFail")?,
            check: r.flag("_checkCanUseSubAbility")?,
            fire: r.flag("_fireCastStartEventWhenCast")?,
            stop: r.flag("_alsoStopSubAbilityAffect")?,
            reset: r.flag("_alsoResetSubAbilityCooldown")?,
            interruptible,
            stop_on_death: r.flag("_interruptIfTargetDead")?,
            at_point: r.flag("_castToInputPosIfTargetInvalid")?,
            loops,
        },
        true,
        r.flag("_alsoInterruptCurrentSubAbility")?,
        false,
    )
}
fn first_succeed(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.add_children("_abilities")?;
    r.group(
        group::FirstSucceed {
            index: r.group_period()?,
            follow: r.flag("_fixAffectingAbilityParam")?,
        },
        r.flag("_clearInternalCooldownWhenFinish")?,
        r.flag("_alsoInterruptCurrentSubAbility")?,
        r.flag("_useEscaptime")?,
    )
}
fn selectable(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    let slots = r.add_children("_abilityConfigs")?;
    let escape = r.flag("_useSubAbilityEscapeTime")?;
    let index = r.int("_escapeTimeAbilityIndex")?;
    let escape_index = if !escape || index == -1 {
        None
    } else {
        Some(r.index("_escapeTimeAbilityIndex", index)?)
    };
    r.group(
        group::Selectable {
            slots,
            index: r.group_period()?,
            sequential: r.flag("_selectAbilitySequentially")?,
            first_changed: r.flag("_firstAttackIfAbilityChanged")?,
            follow: r.flag("_updateCooldownBySubAbilityCooldownDuringCasting")?,
            reset: r.flag("_resetSubAbilities")?,
            reset_cd: r.flag("_resetSubAbilityCooldown")?,
            extend: r.flag("_updateSubAbilitiesWhenExtendUpdated")?,
            check_always: r.flag("_checkIAlwaysTriggerBySubAbility")?,
            sub_precast: r.flag("_useCurAbCheckAtPreCastPhase")?,
            current_only: r.flag("_finishByCbOnlyFromSubAbility")?,
            escape_index,
        },
        r.flag("_clearInternalCooldownWhenFinish")?,
        true,
        escape,
    )
}
fn random(r: &mut Row<'_, '_, '_>) -> Checked<Class> {
    r.add_children("_abilities")?;
    let weighted = r.flag("_isConfigurableProb")?;
    let all = r.flag("_selectAllAtLeastOnce")?;
    let different = r.flag("_diffFromLastOneIfNotFirst")?;
    let keys = Raw(r.f, &r.c.data).words("_probKeyList")?;
    let draw = match r.int("_selectMethod")? {
        1 => group::Draw::Loop,
        0 if weighted => {
            if keys.len() != r.children.len() {
                return Err(r
                    .f
                    .reject("_probKeyList", Data("require one weight key per child")));
            }
            group::Draw::Weighted(keys)
        }
        0 if all => group::Draw::All,
        0 if different => group::Draw::Different,
        0 => group::Draw::Uniform,
        _ => return Err(r.f.reject("_selectMethod", Data("require random or loop"))),
    };
    r.group(
        group::Random {
            index: r.group_period()?,
            draw,
        },
        r.flag("_clearInternalCooldownWhenFinish")?,
        r.flag("_alsoInterruptCurrentSubAbility")?,
        false,
    )
}

fn owner_buffs(r: &mut Row<'_, '_, '_>) -> Checked<Behaviour> {
    let maximum = r.int("_maxTarget")?;
    let load = r.flag("_loadMaxTargetFromBlackboard")?;
    let condition = match r.int("_extraCondition")? {
        0 => hook::Condition::Always,
        1 => hook::Condition::Fewer { maximum, load },
        2 => hook::Condition::Absent,
        _ => {
            return Err(r.f.reject(
                "_extraCondition",
                Data("require none, fewer targets or no override"),
            ));
        }
    };
    Ok(Arc::new(hook::BuffToOwner {
        condition,
        when: r.event("_extraConditionTiming")?,
        event: r.event("_runActionOnEvent")?,
        once: r.flag("_onlyRunOnce")?,
        buffs: r.buffs("_buffs")?,
    }))
}
fn counter(r: &mut Row<'_, '_, '_>) -> Checked<Behaviour> {
    r.c.data.flags(
        r.f,
        Abilities,
        &[("_persistRemainingCountToSharedBlackboard", 0)],
    );
    r.c.data
        .ignore(Unused::Native, &["_remainingCountSharedBBKey"]);
    Ok(Arc::new(counter::EventCounter {
        event: r.event("_countEvent")?,
        alternate: r.flag("_useAnotherBBKey")?,
        maximum: r.int("_triggerTimeCount")?,
        cost: r.int("_expendPerTrigger")?,
        repeat: r.flag("_ignoreTriggerOnce")?,
        after_end: r.flag("_resetAfterEnd")?,
        immediate: r.flag("_resetImmediatelyWhenProgressEnd")?,
        attack_finish: r.flag("_resetWhenAttackFinished")?,
        wait_period: r.flag("_forceAbilityWaitForPeriodWhenFinalCastEnd")?,
        recover_limit: r
            .flag("_overrideRecoverCountLimit")?
            .then_some(r.int("_recoverCountLimit")?),
    }))
}
fn channeling(r: &mut Row<'_, '_, '_>) -> Checked<Behaviour> {
    let bundle = |key| -> Checked<[Arc<str>; 3]> {
        let d =
            r.c.data
                .get(key)
                .map_err(|_| r.f.reject(key, Data("require an animation bundle")))?;
        let mut raw = Raw(r.f, &d);
        let mut name = |field| {
            raw.word(field)
                .map(|name| Arc::<str>::from(name.unwrap_or_default()))
        };
        Ok([name("beginAnim")?, name("loopAnim")?, name("endAnim")?])
    };
    r.c.data
        .flags(r.f, Abilities, &[("_earlyFinishEndIdleAnimation", 0)]);
    Ok(Arc::new(animation::Channeling {
        default: bundle("_default")?,
        down: r
            .flag("_overrideDownAnimation")?
            .then_some(bundle("_down")?),
        up: r.flag("_overrideUpAnimation")?.then_some(bundle("_up")?),
        front: r.flag("_faceToFront")?,
        face_default: r.flag("_faceToDefault")?,
        wait_finish: r.flag("_waitForAttachFinishEvent")?,
        attack_finish: r.flag("_fireAttackFinishEvent")?,
        finish_delay: r
            .flag("_delayToFireAttackSkillEvent")?
            .then_some(r.real("_delaySecond")?),
        anim_end: r.flag("_fireAnimEndEvent")?,
        skip_on_recovery: r.flag("_dontPlayBeginAnimFromInterrupted")?,
        first_only: r.flag("_onlyPlayBeginAnimWhenFirstAttack")?,
        end_delay: r
            .flag("_delayToAnimateEndAnimation")?
            .then_some(r.real("_delayToAnimateEndAnimationTime")?),
        idle: r.flag("_playIdleAnimInTheEnd")?,
    }))
}
