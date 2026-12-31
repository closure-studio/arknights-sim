//! Ability components of a prefab. References below are hierarchy indices, not array positions or names.
use super::projectile::Launcher;
use super::*;
use crate::engine::ability::BuffList;
use crate::engine::action::ActionList;
use crate::engine::{Blackboard, Fp, Validator};
use crate::entity::{
    AbilitySpec, AnimationHook, BuffData, Clips, ComponentKey, Metadata, ProjectileData, Searches,
    SelectorId, TriggerId,
};
use crate::parts::ability::group;
use crate::parts::ability::listener::gift::GIVERS;
use crate::parts::ability::listener::{LISTENERS, Part};
use crate::parts::ability::read::Entry::{Buff, Plain, Scaled};
use crate::parts::ability::read::{AbilityRow, ItemReader, Unfired};
use crate::parts::checker::Checker;
use crate::parts::node::{Preprocess, Subject, Templates, User};
use crate::parts::{ABILITIES, BEHAVIOURS, CHECKERS, VALIDATORS, find};
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

impl PrefabData {
    /// A manager uses SetData on this component without attaching a mode to a unit.
    pub(crate) fn environment_ability(
        &self,
        key: &str,
        user: User<'_>,
        board: &Blackboard,
        o: &mut read::Object<'_>,
        field: &'static str,
    ) -> Checked<(usize, AbilitySpec)> {
        let mut reference = o.get(field)?.object()?;
        let local = reference.int("m_FileID")? == 0;
        let path = reference.get("m_PathID")?.i64()?;
        reference.close();
        let missing = || o.reject(field, Data("require a local standalone projectile ability"));
        let value = self
            .value(user.log, AssetKind::EnvSystem, &key.to_lowercase())?
            .ok_or_else(missing)?;
        self.with_hierarchy(user.log, value, |h| {
            let index = *h.ids.get(&path).filter(|_| local).ok_or_else(missing)?;
            let script = h
                .components
                .iter()
                .filter(|(_, c)| c.name != "Transform")
                .position(|(&i, _)| i == index)
                .ok_or_else(missing)?;
            let mut sources = Sources {
                hierarchy: h,
                searches: &mut Searches::default(),
                prefabs: self,
                board,
                user,
                templates: None,
                clips: None,
                hooks: &[],
                skill: None,
            };
            let mut graph = Components::default();
            o.judge(|f| graph.read(&f.below(&format!("{field}.")), &mut sources, index))?;
            let spec = graph.specs.pop().ok_or_else(missing)?;
            if !graph.specs.is_empty() || spec.selector.is_some() || spec.range.is_some() {
                return Err(missing());
            }
            Ok((script, spec))
        })
    }
}

/// The same references as the trigger reader. A collider is looked up by GameObject, like GetComponent.
pub(super) struct Sources<'a, 't> {
    pub hierarchy: &'a Hierarchy<'a>,
    pub searches: &'a mut Searches,
    pub prefabs: &'a super::PrefabData,
    pub board: &'a Blackboard,
    pub user: User<'a>,
    pub templates: Option<&'a mut Templates<'t>>,
    pub clips: Option<&'a Clips>,
    /// Those of the mode in which its abilities attach, if that is known.
    pub hooks: &'a [AnimationHook],
    pub skill: Option<&'a skill::SkillPart>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ClipTiming {
    Untimed,
    Playback,
    Required,
}

#[derive(Default)]
pub(super) struct Components {
    pub specs: Vec<AbilitySpec>,
    pub keys: BTreeMap<usize, ComponentKey>,
    pub animations: BTreeMap<i64, Vec<(Arc<str>, ClipTiming)>>,
    pub in_mode: bool,
    pub played: BTreeSet<String>,
    common_keys: BTreeMap<i64, Arc<str>>,
    selector_holders: BTreeSet<i64>,
    never_attacks: BTreeSet<i64>,
    visiting: BTreeSet<usize>,
}
struct Row<'r, 'a, 't> {
    f: &'r Faults<'r>,
    c: &'r Component<'a>,
    sources: &'r mut Sources<'a, 't>,
    graph: &'r mut Components,
    ability: i64,
    children: Vec<(ComponentKey, Option<TriggerId>)>,
    group_slots: Option<usize>,
    passive: BuffList,
    touches: bool,
}
#[cfg(test)]
pub(in crate::stage) fn registered(name: &str) -> bool {
    let Some(name) = name.strip_prefix("Torappu.Battle.Abilities.") else {
        return matches!(
            name,
            "Torappu.Battle.EmptyAbility"
                | "Torappu.Battle.EmptyActiveAbility"
                | "Torappu.Battle.DummyRangeAbility"
        );
    };
    find(ABILITIES, name).is_some()
        || find(BEHAVIOURS, name).is_some()
        || find(CHECKERS, name).is_some()
        || listens(name)
}
fn listens(name: &str) -> bool {
    find(LISTENERS, name).is_some() || find(GIVERS, name).is_some()
}
fn class<'a>(c: &Component<'a>) -> Option<&'a str> {
    match c.name {
        "Torappu.Battle.EmptyAbility" => Some("EmptyAbility"),
        "Torappu.Battle.EmptyActiveAbility" => Some("EmptyActiveAbility"),
        "Torappu.Battle.DummyRangeAbility" => Some("DummyRangeAbility"),
        "Torappu.Battle.AbilityBehaviourEventLink" => Some("AbilityBehaviourEventLink"),
        name => name.strip_prefix("Torappu.Battle.Abilities."),
    }
}
pub(super) fn preview(c: &Component<'_>) -> (bool, Option<&'static str>) {
    match class(c).and_then(|key| find(ABILITIES, key)) {
        Some(Buff(_)) => (true, None),
        Some(Scaled(_, key)) => (false, Some(key)),
        _ => (false, None),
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
pub(super) fn read_validator(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    v: &Component<'_>,
    user: Option<User<'_>>,
    path: &mut Vec<i64>,
) -> Checked<Validator> {
    if path.contains(&v.id) {
        return Err(f.reject("_validators", Data("require acyclic validator references")));
    }
    let read = find(VALIDATORS, super::common::short(v.name)).ok_or_else(|| match user {
        Some(user) => missing(v, user),
        None => f.reject(v.name, Rule::Skills("no registered skill validator")),
    })?;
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
        if let Some(name) = t.buff_template(&data, user) {
            t.read(&[(name, Subject { own })], &data.join(board), user)?;
        }
        Ok(data)
    }))?;
    Ok(data.into())
}
/// The nodes of the ActionArray `name` of a component.
pub(super) fn actions(
    f: &Faults<'_>,
    data: &Slot<'_, '_>,
    name: &'static str,
    board: &Blackboard,
    user: User<'_>,
    templates: Option<&mut Templates<'_>>,
) -> Checked<ActionList> {
    component_actions(f, data, name, board, user, templates, Preprocess::None)
}

pub(super) fn component_actions(
    f: &Faults<'_>,
    data: &Slot<'_, '_>,
    name: &'static str,
    board: &Blackboard,
    user: User<'_>,
    templates: Option<&mut Templates<'_>>,
    preprocess: Preprocess,
) -> Checked<ActionList> {
    let missing = |_| f.reject(name, Data("require an ActionArray"));
    let d = data.get(name).map_err(missing)?;
    d.unset(f, Abilities, &["SerializedObjectReferences"]);
    let serialized = format!("{name}.SerializedState");
    let state = d.get("SerializedState");
    let state = state
        .and_then(|s| s.field.string())
        .map_err(|_| f.reject(&serialized, Data("require serialized JSON")))?;
    let value: Value = serde_json::from_str(state).map_err(|_| {
        let rule = Data("require a JSON list or null");
        f.reject(&serialized, rule)
    })?;
    let field = Field {
        file: d.field.file,
        log: user.log,
        path: format!("{}.SerializedState", d.field.path),
        value: &value,
    };
    let missing = || f.reject(name, Abilities("require action templates"));
    templates
        .ok_or_else(missing)?
        .component_actions(field, board, user, preprocess)
}
/// The validator that the field `key` refers to.
pub(super) fn validator<'a>(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    data: &Slot<'_, '_>,
    key: &'static str,
    user: impl Into<Option<User<'a>>>,
) -> Checked<Option<Validator>> {
    let Some(k) = reference(f, h, data, key)? else {
        return Ok(None);
    };
    let missed = || f.reject(key, Data("require a target validator"));
    let v = h.components.get(&k).ok_or_else(missed)?;
    let own = f.below(&format!("{key}."));
    read_validator(&own, h, v, user.into(), &mut Vec::new()).map(Some)
}
impl Slot<'_, '_> {
    // 3137BC8, 312C538: the groups contain the same options as the base emitter.
    fn effect_options(&self, user: User<'_>, t: &mut Templates<'_>) {
        // Inspecting a visual subtree must not turn it into a partially read gameplay record.
        let seen = Seen::default();
        let options = Slot {
            seen: &seen,
            ..self.clone()
        };
        options.visual_keys(user, t, &["_effects", "_hookEffectAfterFirstAttack"]);
        for field in [
            "_hitEffects",
            "_castEffects",
            "_attachEffects",
            "_inputTargetEffects",
            "_castTargetEffects",
            "_hitGroups",
            "_castGroups",
            "_timesBasedHitEffects",
            "_chargeEffectGroups",
            "_chargeCastGroups",
            "_mergedChargeEffectGroups",
            "_mergedChargeCastGroups",
            "effects",
            "castEffects",
            "_replaceGroup",
            "effectOptions",
            "hitEffectOptions",
        ] {
            let Ok(group) = options.get(field) else {
                continue;
            };
            if let Ok(items) = group.elements() {
                for item in items {
                    item.effect_options(user, t);
                }
            }
        }
    }

    pub(super) fn visual_keys(
        &self,
        user: User<'_>,
        t: &mut Templates<'_>,
        fields: &[&'static str],
    ) {
        self.each_effect(fields, |field, key| t.skipped_effect(user, field, key));
    }

    pub(super) fn each_effect(&self, fields: &[&'static str], mut add: impl FnMut(&str, &str)) {
        for &field in fields {
            let Ok(slot) = self.get(field) else { continue };
            let mut visit = |key: &str| {
                if !key.is_empty() {
                    add(&slot.field.path.to_string(), key);
                }
            };
            match slot.field.value {
                Value::String(key) => visit(key),
                Value::Array(keys) => keys.iter().filter_map(Value::as_str).for_each(visit),
                _ => {}
            }
        }
    }
}

impl Components {
    // 2BCADEC: a common ability and its children can play before any mode switch.
    pub(super) fn unit(h: &Hierarchy<'_>, graph: &Graph) -> Self {
        let mut parts = Self::default();
        // 2BD5DFC/2BCAE60 attach these separately from the combat and attack channels.
        let general = graph.modes.iter().flat_map(|m| &m.general);
        let common = graph
            .abilities
            .iter()
            .filter(|a| a.field.starts_with("_commonAbilities"))
            .map(|a| &a.ability);
        for a in general.chain(common) {
            let c = &h.components[&h.ids[&a.path_id]];
            if class(c) == Some("RangedAttack")
                && c.data.value("_projectileKey").is_some_and(|v| v == "")
            {
                parts.selector_holders.insert(c.id);
            }
        }
        // 2B9E378: the enemy picks its main attack only after its trigger has hit (2B49374 never does).
        if super::combat::root_enemy(h) {
            let held = |m: &&modes::UnitMode| {
                m.trigger
                    .as_ref()
                    .is_some_and(|t| t.class == "Torappu.Battle.NeverTrigger")
            };
            for a in graph
                .modes
                .iter()
                .filter(held)
                .filter_map(|m| m.attack.as_ref())
            {
                let c = &h.components[&h.ids[&a.path_id]];
                if class(c) == Some("RangedAttack")
                    && c.data.value("_projectileKey").is_some_and(|v| v == "")
                {
                    parts.never_attacks.insert(c.id);
                }
            }
        }
        let roots: BTreeSet<_> = graph
            .abilities
            .iter()
            .filter(|a| a.field.starts_with("_commonAbilities"))
            .map(|a| h.components[&h.ids[&a.ability.path_id]].owner)
            .collect();
        if !roots.is_empty() {
            for c in h.components.values().filter(|c| modes::is_ability(c)) {
                if h.chain(c.owner).any(|p| roots.contains(&p)) {
                    if let Some(key) = c.data.value("_animKey").and_then(Value::as_str) {
                        if !key.is_empty() {
                            parts.played.insert(key.to_owned());
                        }
                        parts.common_keys.insert(c.id, key.into());
                    }
                }
            }
        }
        parts
    }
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
        let (name, Plain(read) | Buff(read) | Scaled(read, _)) = class(c)
            .and_then(|key| crate::parts::registry::named(ABILITIES, key))
            .ok_or_else(|| missing(c, s.user))?;
        super::combat::awakes(f, h, c.owner);
        if let Some(t) = s.templates.as_deref_mut() {
            c.data.visual_keys(
                s.user,
                t,
                &[
                    "_effects",
                    "_startEffect",
                    "_extraStartEffects",
                    "_tileEffect",
                    "_tileHoldEffect",
                    "_summonTileEffect",
                    "_lineEffect",
                    "_tileEffectKey",
                    "_immuneEffectKey",
                ],
            );
        }
        let mut row = Row {
            c,
            f,
            sources: s,
            graph: self,
            ability: c.id,
            children: Vec::new(),
            group_slots: None,
            passive: Arc::default(),
            touches: false,
        };
        let built = read(&mut row);
        let meta = row.metadata(h.nodes[c.owner].name);
        let binding = reference(f, h, &c.data, "_selector").and_then(|v| {
            let selector = v
                .map(|k| {
                    let component = h.components.get(&k).ok_or_else(|| {
                        f.reject("_selector", Data("require a selector component"))
                    })?;
                    // 2B1ADD8/304859C: SelfSelector returns no tiles; the cast adds the input root separately.
                    let tiles = match name {
                        "EmptyAbility" => component.name.ends_with("TileSelector"), // 336E1F4
                        "ProjectileToTileAbility"
                            if component.name == "Torappu.Battle.SelfSelector" =>
                        {
                            false
                        }
                        _ => built.as_ref().is_ok_and(|class| class.targets_tiles()),
                    };
                    super::search::selector(&f.below("_selector."), h, Some(component.id), tiles)
                })
                .transpose()?;
            let range = if row.touches {
                let own = super::search::touched(f, h, c, selector.as_ref())?;
                Some(row.sources.searches.range(own))
            } else {
                None
            };
            Ok((selector.map(|s| s.set_up(row.sources.searches)), range))
        });
        let mut behaviours = Vec::new();
        let mut errors = None;
        for (&key, part) in &h.components {
            if key == index || part.owner != c.owner || !part.mono {
                continue;
            }
            // 26972FC / 26998EC start Unity coroutines, not battle coroutines. These behaviours
            // are outside the Abilities namespace and would otherwise be silently skipped.
            let wait = match part.name {
                "Torappu.Battle.Headb2AttackHighlandAOE" => {
                    let key = Raw(f, &part.data).word("_atkScaleKey")?.unwrap_or_default();
                    let board = row.sources.board;
                    // 2696D54: only SetData can unlock the attack.
                    let unlocked = match &meta {
                        Ok(m) if !m.prefix.is_empty() => board.project(&m.prefix).number(&key),
                        _ => board.number(&key),
                    };
                    unlocked.map(|_| "_intervalTime")
                }
                "Torappu.Battle.Headb2S3HighlandAOE" => Some("_firstIntervalTime"),
                _ => None,
            };
            if let Some(field) = wait {
                let rule = Abilities("requires Unity FixedUpdate coroutine scheduling");
                let path = format!("{}[{}].{field}", super::common::short(part.name), part.id);
                errors = Some(f.reject(&path, rule));
                continue;
            }
            let Some(name) = class(part) else {
                continue;
            };
            if let Some(t) = row.sources.templates.as_deref_mut() {
                let user = row.sources.user;
                match name {
                    "UberEffectEmitter"
                    | "MultiHitUberEffectEmitter"
                    | "MultiChargeUberEffectEmitter"
                    | "MultiExChargeUberEffectEmitter"
                    | "MergeableChargeUberEffectEmitter"
                    | "UberAnimationEffectEmitter" => part.data.effect_options(user, t),
                    "ChannelingEffectEmitter" => {
                        part.data.visual_keys(user, t, &["_effect", "_hitEffect"])
                    }
                    "FunnelEffectEmitter" => part.data.visual_keys(
                        user,
                        t,
                        &[
                            "_idleEffect",
                            "_idleBackEffect",
                            "_disappearEffect",
                            "_appearEffect",
                            "_overloadIdleEffect",
                        ],
                    ),
                    "ProjectileProbElimateBehaviour" => {
                        part.data.visual_keys(user, t, &["_effectOnEliminatePos"])
                    }
                    "SimpleEffectEmitter" | "ExtraAbilityPreloads" => {
                        part.data.visual_keys(user, t, &["_effects"])
                    }
                    "UberEffectEmitterInCertainMode" if row.sources.prefabs.effects.is_none() => {
                        part.data.effect_options(user, t)
                    }
                    "RangeEffectEmitter" if row.sources.prefabs.effects.is_none() => {
                        part.data.visual_keys(user, t, &["_castEffects"])
                    }
                    "ChannelingEffectGroupEmitter" if row.sources.prefabs.effects.is_none() => {
                        part.data.visual_keys(user, t, &["_effect", "_hitEffect"]);
                        if let Ok(group) = part.data.get("_extraEventGroup") {
                            if let Ok(items) = group.elements() {
                                for item in items {
                                    item.visual_keys(user, t, &["effect"]);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            // 3128270/84A4/8DA8/9B78: the charge emitter only reads the counter and manages effects.
            // 3142598/3142724: ExtraAbilityPreloads only preloads effects and projectiles.
            if matches!(
                name,
                "UberEffectEmitter"
                    | "MultiChargeUberEffectEmitter"
                    | "MultiExChargeUberEffectEmitter" // 313392C / 3133B3C / 3133D84
                    | "MergeableChargeUberEffectEmitter" // 3127BB8-3129DC4
                    | "SimpleEffectEmitter"
                    | "SoundEmitter"
                    | "ExtraAbilityPreloads"
            ) {
                continue;
            }
            if find(CHECKERS, name).is_some() || find(ABILITIES, name).is_some() || listens(name) {
                continue;
            }
            let Some(read) = find(BEHAVIOURS, name) else {
                errors = Some(missing(part, row.sources.user));
                continue;
            };
            // HP scaling dereferences the heal node (303DEAC); neither form creates it (303D880, 303F438).
            if name == "UpdateHealScaleByTraitData" && part.data.is("_usedToEPHeal", 0) {
                c.data.flags(f, Abilities, &[("_hasNoActionNode", 0)]);
                if c.data.declares("_useCachedAtkOnly") {
                    c.data.flags(f, Abilities, &[("_useCachedAtkOnly", 0)]);
                }
            }
            let path = f.below(&format!("{name}[{}].", part.id));
            if name == "AddBuffViaProjectileAuraBehaviour" {
                path.check(
                    class(c) == Some("ProjectileAuraAbility"),
                    "m_GameObject",
                    Abilities("require a ProjectileAuraAbility on the same object"),
                );
            }
            let mut neighbour = Row {
                c: part,
                f: &path,
                sources: row.sources,
                graph: row.graph,
                ability: c.id,
                children: Vec::new(),
                group_slots: None,
                passive: Arc::default(),
                touches: false,
            };
            let read = read(&mut neighbour);
            let children = neighbour.children;
            match read {
                Ok(v) => {
                    part.data.close(&path);
                    behaviours.push(v);
                    // 314239C: only ExtraAbilities owns the trailing links, not a second behaviour.
                    let separate =
                        name == "ExtraAbilities" && row.group_slots == Some(row.children.len());
                    let rule = Abilities("require an ability without children of its own");
                    path.check(
                        children.is_empty() || row.children.is_empty() || separate,
                        "_abilities",
                        rule,
                    );
                    row.children.extend(children);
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
        let (selector, range) = binding?;
        Ok(AbilitySpec {
            name: super::common::short(name),
            path: c.id,
            class: built?,
            meta: Arc::new(meta?),
            selector,
            range,
            behaviours,
            children: row.children,
            active: h.chain(c.owner).all(|n| h.nodes[n].active),
        })
    }
}
impl Row<'_, '_, '_> {
    fn resolved(&mut self, name: &'static str, from: &[Request], own: bool) -> Checked<BuffList> {
        let (f, templates) = (self.f, self.sources.templates.as_deref_mut());
        let (board, user) = (self.sources.board, self.sources.user);
        resolved(f, name, from, board, user, templates, own)
    }
    fn raw(&self) -> Raw<'_> {
        Raw(self.f, &self.c.data)
    }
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
            signal: self.raw().word("_overrideSignalId")?.map(Arc::from),
            interrupt_on_detach: self.raw().truth("_interruptAbilityOnDetach")?,
            passive_on_dummy: self.raw().truth("_attachPassiveBuffsOnDummy")?,
            standard: self.c.data.declares("_ignoreIfOwnerDead"),
            ignore_dead: self.raw().truth("_ignoreIfOwnerDead")?,
            force_harm: self.raw().truth("_forceAsDmgOrHealAbility")?,
            passive: self.passive.clone(),
        })
    }
}

raw_fields!(Row<'_, '_, '_>);
impl AbilityRow for Row<'_, '_, '_> {
    fn trap_owner(&self) -> Option<&crate::stage::Member> {
        let owner = self.sources.templates.as_ref()?.instance_owner.as_ref()?;
        let fighter = self.sources.prefabs.fighter(&owner.character);
        let (_, class) = fighter.class.as_ref()?;
        class.token_data()?.trap.then_some(owner)
    }
    fn instance(&mut self, member: &crate::stage::Member) {
        if let Some(t) = &mut self.sources.templates {
            t.instances
                .push((member.clone(), self.c.data.field.file.into()));
        }
    }
    fn element_break(&mut self, element: crate::entity::Element, ratio: f32) -> Checked<()> {
        // 3018F84, 30192C8: only a positive assigned ratio appends the element hit.
        let prefix = self.metadata("")?.prefix;
        let board = self.sources.board;
        let projected;
        let board = if prefix.is_empty() {
            board
        } else {
            projected = board.project(&prefix);
            &projected
        };
        let ratio = crate::parts::buff::number(self.f, board, "ep_damage_ratio", ratio)?;
        if ratio <= Fp::from(0) {
            return Ok(());
        }
        if let Some(t) = &mut self.sources.templates {
            t.read_break(element, self.sources.user)?;
        }
        Ok(())
    }
    fn pull_forces(&self) -> Checked<crate::engine::Forces> {
        let rule = Abilities("require the constants of the battle");
        let missing = || self.f.reject("pullForces", rule);
        let templates = self.sources.templates.as_ref().ok_or_else(missing)?;
        templates.forces(self.sources.user.log, "pullForces", "pullForceZeroIndex")
    }
    fn check(&self, holds: bool, name: &'static str, rule: Rule) {
        self.f.check(holds, name, rule);
    }
    fn flags(&self, topic: Topic, wants: &[(&'static str, i32)]) {
        self.c.data.flags(self.f, topic, wants);
    }
    fn serialized_fp(&self, name: &'static str) -> Checked<Fp> {
        self.raw().take(name, |slot| {
            slot.get("_serializedValue")?
                .typed("SInt64")?
                .i64()
                .map(Fp::from_raw)
        })
    }
    fn reals(&self, name: &'static str) -> Checked<Vec<f32>> {
        self.raw().take(name, |slot| {
            let bits = slot.elements()?.map(|item| item.typed("float")?.bits());
            bits.map(|bits| bits.map(f32::from_bits)).collect()
        })
    }
    fn seconds(&self, name: &'static str) -> Checked<Fp> {
        self.c.data.seconds(self.f, name)
    }
    fn check_fp_override_if(&self, key: &str, used: fn(f32) -> bool) -> Checked<()> {
        let mut board = self.sources.board;
        if board.entries().is_empty() {
            return Ok(());
        }
        // Checkers and behaviours see their host ability's projected board.
        let h = self.sources.hierarchy;
        let ability = &h.components[&h.ids[&self.ability]];
        let meta = ability
            .data
            .get("_metadata")
            .map_err(|_| self.f.reject("_metadata", Data("require ability metadata")))?;
        let projected;
        if let Some(prefix) = Raw(self.f, &meta)
            .word("blackboardPrefix")?
            .filter(|s| !s.is_empty())
        {
            projected = board.project(&prefix);
            board = &projected;
        }
        if board.number(key).is_some_and(used) {
            crate::parts::buff::number(self.f, board, key, 0.)?;
        }
        Ok(())
    }
    fn unfired(&self) -> Checked<Option<Unfired>> {
        let why = if self.graph.never_attacks.contains(&self.c.id) {
            Unfired::NeverTriggered
        } else if self.graph.selector_holders.contains(&self.c.id) {
            Unfired::SelectorOnly
        } else {
            return Ok(None);
        };
        let h = self.sources.hierarchy;
        if why == Unfired::SelectorOnly
            && reference(self.f, h, &self.c.data, "_selector")?.is_none()
        {
            return Ok(None);
        }
        // A second serialized use can cast the same PPtr (including through an ability group).
        fn links(v: &Value, id: i64) -> usize {
            match v.as_array() {
                Some(pair) if pair.len() == 2 && pair[0] == 0 && pair[1] == id => 1,
                Some(items) => items.iter().map(|v| links(v, id)).sum(),
                None => 0,
            }
        }
        let uses: usize = h
            .components
            .values()
            .map(|c| links(c.data.field.value, self.c.id))
            .sum();
        let meta = self.metadata(h.nodes[self.c.owner].name)?;
        let kept = self.sources.templates.as_ref().is_none_or(|t| match why {
            Unfired::SelectorOnly => t.selector_only(&meta.name),
            Unfired::NeverTriggered => !t.casts(&meta.name),
        });
        Ok((uses == 1 && kept).then_some(why))
    }
    fn animation_key(&self) -> Checked<Arc<str>> {
        if let Some(key) = self.graph.common_keys.get(&self.c.id) {
            return Ok(key.clone());
        }
        Ok(self.raw().word("_animKey")?.unwrap_or_default().into())
    }
    fn animation_keys(
        &mut self,
        keys: &[(&'static str, &Arc<str>)],
        ends: &[Arc<str>],
        timed: bool,
    ) {
        let timing = |field: &str| match field {
            _ if !timed => ClipTiming::Untimed,
            "_animKey" | "anim" | "toAnimKey" => ClipTiming::Playback,
            // 3116D4C: a missing one-shot still yields a tick, unlike an empty key.
            _ => ClipTiming::Required,
        };
        let names = keys
            .iter()
            .map(|(field, key)| (*key, timing(field)))
            .chain(ends.iter().map(|key| (key, ClipTiming::Untimed)))
            .filter(|(key, _)| !key.is_empty());
        if let Some(plan) = self
            .sources
            .templates
            .as_deref_mut()
            .and_then(|t| t.animation.as_mut())
        {
            let h = self.sources.hierarchy;
            let host = &h.components[&h.ids[&self.ability]];
            let mounts = super::combat::shot_mounts(&host.data);
            let emit = class(self.c) == Some("AnimationEmitBehaviour");
            for (key, usage) in names.clone() {
                plan.mounts.entry(key.clone()).or_default().extend(&mounts);
                if usage == ClipTiming::Required {
                    plan.required.insert(key.clone());
                }
                if emit {
                    plan.emitted.insert(key.clone());
                }
            }
        }
        let Some(clips) = self.sources.clips else {
            return;
        };
        if self.graph.in_mode {
            let names = names.map(|(key, usage)| (key.clone(), usage));
            // An emitter's replacement does not remove the ability's original timing or shot mounts.
            self.graph
                .animations
                .entry(self.ability)
                .or_default()
                .extend(names);
        } else if timed {
            let there = |key: &str| {
                // MeshAnimator 26AB84C/26AB908 returns zero for an absent key. A listed
                // clip with no exported timing is still unknown.
                clips.0.contains_key(key)
                    || clips
                        .mesh()
                        .is_some_and(|m| m.clips.get(key).is_none_or(|clip| clip.timing.is_some()))
            };
            let hooks = self.sources.hooks;
            let plain = hooks.iter().find(|hook| hook.when.is_none());
            for (field, key) in keys {
                // 306B258 asks once, as the ability attaches, for the key that this mode has instead (26F17A0). One
                // that is excluded there is not played at all.
                let hooked = hooks.iter().filter(|hook| hook.when.is_some());
                let hooked = hooked.chain(plain).filter_map(|hook| hook.key(key));
                let own = plain.is_none().then_some(&***key);
                let mut played = hooked.chain(own).filter(|key| !key.is_empty());
                self.f.check(
                    played.all(there),
                    field,
                    Abilities("require a clip of the unit's own animator for timing"),
                );
            }
        }
    }
    fn buffs(&mut self, name: &'static str) -> Checked<BuffList> {
        let cached = self.sources.skill.and_then(|skill| {
            let range = skill.by_field.get(&(self.c.id, name))?;
            Some(&skill.requests[range.clone()])
        });
        let read;
        let buffs = if let Some(buffs) = cached {
            self.c.data.value(name);
            buffs
        } else {
            read = talent::buffs(self.f, self.c, name, talent::anywhere)?;
            &read
        };
        let own = class(self.c) == Some("AnimatedActionToOwnerAbility")
            || matches!(
                name,
                "_passiveBuffs"
                    | "_passiveBuffsToOwner"
                    | "_buffsToOwnerOnCast"
                    | "_unmanagedBuffsWhenToggleOn"
                    | "_buffsWhenCarryPassenger"
                    | "_buffsWhenToggleOff"
                    | "_buffBeforeBurstAttackToOwner"
                    | "_buffsWhenCastOnSameTarget"
                    | "_buffsWhenSwitchTarget"
            )
            || name == "_buffs"
                && !matches!(
                    class(self.c),
                    Some(
                        "AuraAbility"
                            | "GlobalAuraAbility"
                            | "CharacterNonPhysicsAuraAbility"
                            | "AuraAbilityRealCheck"
                            | "RandomAuraAbility"
                            | "AuraWithHostAsSourceAbility"
                            | "BuffToCastTargets"
                            | "BuffToCharacterTileListener"
                    )
                );
        self.resolved(name, buffs, own)
    }
    fn extra_buffs(&mut self) -> Checked<Vec<BuffList>> {
        let mut groups = Vec::new();
        self.each("_extraBuffs", &mut |group| {
            let mut buffs = Vec::new();
            group.each("buffDatas", &mut |data| {
                buffs.push(crate::parts::buff::request(data, |_, _| {})?);
                Ok(())
            })?;
            groups.push(buffs);
            Ok(())
        })?;
        every(groups.iter().map(|g| self.resolved("_extraBuffs", g, true)))
    }
    fn buff(&mut self, name: &'static str, own: bool) -> Checked<Arc<BuffData>> {
        let missing = |_| self.f.reject(name, Data("require BuffData"));
        let data = self.c.data.get(name).map_err(missing)?;
        let request = super::request(self.f, &data, talent::anywhere)?;
        Ok(self.resolved(name, &[request], own)?[0].clone())
    }
    fn table_buff(&mut self, name: &'static str, key: String, own: bool) -> Checked<Arc<BuffData>> {
        let request = Request::Entry {
            key,
            board: Blackboard::default(),
            place: talent::anywhere,
        };
        Ok(self.resolved(name, &[request], own)?[0].clone())
    }
    fn actions(&mut self, name: &'static str) -> Checked<ActionList> {
        let Sources {
            board,
            user,
            ref mut templates,
            ..
        } = *self.sources;
        // BslimeTalent_1 and RangedAttackWithExtraActions preprocess the list for their projectile (30BF68C, 3036D90).
        let preprocess = match (class(self.c), name) {
            (Some("BslimeTalent_1"), "_projectileActions") => Preprocess::Carrier,
            (
                Some("RangedAttackWithExtraActions" | "ProjectileToTileWithExtraActionsAbility"),
                _,
            )
            | (Some("WangVisualStoneMarkAbility"), "_extraActions")
            | (_, "_projectileActions") => Preprocess::Shared,
            (Some("AnimatedActionToTargetAbility"), "_actions") => Preprocess::Aimed,
            _ => Preprocess::None,
        };
        component_actions(
            self.f,
            &self.c.data,
            name,
            board,
            user,
            templates.as_deref_mut(),
            preprocess,
        )
    }
    fn validator(&self, name: &'static str) -> Checked<Option<Validator>> {
        let h = self.sources.hierarchy;
        validator(self.f, h, &self.c.data, name, self.sources.user)
    }
    fn each_item(
        &mut self,
        name: &'static str,
        validator_field: &'static str,
        read: ItemReader<'_>,
    ) -> Checked<()> {
        let missing = |_| self.f.reject(name, Data("require a list"));
        let h = self.sources.hierarchy;
        let user = self.sources.user;
        let list = self.c.data.get(name).map_err(missing)?;
        let items = list.elements().map_err(missing)?;
        for (i, item) in items.enumerate() {
            let own = self.f.below(&format!("{name}[{i}]."));
            let check = validator(&own, h, &item, validator_field, user)?;
            read(&mut Raw(&own, &item), check)?;
            item.close(&own);
        }
        Ok(())
    }
    fn projectile(&mut self, name: &'static str, key: &str) -> Checked<Arc<ProjectileData>> {
        let by = Launcher {
            board: self.sources.board,
            user: self.sources.user,
            templates: self.sources.templates.as_deref_mut(),
            within: None,
        };
        let prefabs = self.sources.prefabs;
        prefabs.projectile(&self.f.below(&format!("{name} ")), key, by)
    }
    fn trigger(&mut self, name: &'static str) -> Checked<Option<TriggerId>> {
        let h = self.sources.hierarchy;
        let Some(index) = reference(self.f, h, &self.c.data, name)? else {
            return Ok(None);
        };
        let component = h.components.get(&index);
        let component =
            component.ok_or_else(|| self.f.reject(name, Data("require a trigger component")))?;
        let trigger = super::search::any_trigger(self.f, h, component.id)?;
        Ok(Some(trigger.set_up(self.sources.searches)))
    }
    fn selector(&mut self, name: &'static str, tiles: bool) -> Checked<Option<SelectorId>> {
        let h = self.sources.hierarchy;
        let Some(index) = reference(self.f, h, &self.c.data, name)? else {
            return Ok(None);
        };
        let component = h.components.get(&index);
        let component =
            component.ok_or_else(|| self.f.reject(name, Data("require a selector component")))?;
        let f = &self.f.below(&format!("{name}."));
        let selector = super::search::selector(f, h, Some(component.id), tiles)?;
        Ok(Some(selector.set_up(self.sources.searches)))
    }
    fn listeners(&mut self) -> Checked<Vec<Arc<dyn Part>>> {
        let h = self.sources.hierarchy;
        let mut parts = vec![];
        for c in h.components.values().filter(|c| c.owner == self.c.owner) {
            let Some(name) = class(c).filter(|name| listens(name)) else {
                continue;
            };
            let f = &self.f.below(&format!("{}[{}].", c.name, c.id));
            parts.push(if let Some(read) = find(GIVERS, name) {
                read(&mut Row {
                    c,
                    f,
                    sources: self.sources,
                    graph: self.graph,
                    ability: self.ability,
                    children: Vec::new(),
                    group_slots: None,
                    passive: Arc::default(),
                    touches: false,
                })?
            } else {
                let check = validator(f, h, &c.data, "_targetValidator", self.sources.user)?;
                find(LISTENERS, name).expect("it is in one of them")(&mut Raw(f, &c.data), check)?
            });
            c.data.close(f);
        }
        Ok(parts)
    }
    fn shared_effect(&self, name: &str, key: &mut String) -> Checked<()> {
        let prefabs = self.sources.prefabs;
        match &prefabs.effects {
            Some(index) if index.knows(key) => Ok(()),
            None if prefabs.visual_action(key) => {
                key.clear();
                Ok(())
            }
            _ => Err(self
                .f
                .reject(&format!("{name}.{key}"), Data("require effect_index.json"))),
        }
    }
    fn unit_effect(&self, name: &str, key: &str) -> Checked<Arc<crate::parts::effect::Index>> {
        self.sources
            .prefabs
            .unit_effects()
            .filter(|index| index.knows(key))
            .cloned()
            .ok_or_else(|| {
                self.f
                    .reject(&format!("{name}.{key}"), Data("require effect_index.json"))
            })
    }
    fn environment(&mut self, name: &'static str) -> Checked<String> {
        let key = self.word(name)?.unwrap_or_default();
        if let Some(t) = &mut self.sources.templates {
            t.environments.insert(key.clone());
        }
        Ok(key)
    }
    fn checker(&mut self, name: &'static str) -> Checked<Arc<dyn Checker>> {
        let h = self.sources.hierarchy;
        let c = reference(self.f, h, &self.c.data, name)?
            .and_then(|k| h.components.get(&k))
            .ok_or_else(|| self.f.reject(name, Data("require a toggle checker")))?;
        let read = class(c)
            .and_then(|key| find(CHECKERS, key))
            .ok_or_else(|| missing(c, self.sources.user))?;
        let f = self.f.below(&format!("{name}."));
        let checker = read(&mut Row {
            c,
            f: &f,
            sources: self.sources,
            graph: self.graph,
            ability: self.ability,
            children: Vec::new(),
            group_slots: None,
            passive: Arc::default(),
            touches: false,
        });
        c.data.close(&f);
        checker
    }
    fn refers(&mut self, name: &'static str, read: Reader<'_>) -> Checked<()> {
        let own = self.c.data.get(name);
        let own = own.and_then(|slot| {
            let accepts = |c: &Component<'_>| c.name == "Torappu.Battle.ProjectileValidator";
            slot.component(self.sources.hierarchy, "ProjectileValidator", accepts)
        });
        let rule = Data("require a ProjectileValidator of this prefab");
        let own = own
            .ok()
            .flatten()
            .ok_or_else(|| self.f.reject(name, rule))?;
        let f = &self.f.below(&format!("{name}."));
        read(&mut Raw(f, &own.data))?;
        own.data.close(f);
        Ok(())
    }
    fn passive(&mut self, buffs: BuffList) {
        self.passive = buffs;
    }
    fn target_range(&mut self, key: &'static str) -> Checked<crate::entity::RangeId> {
        let h = self.sources.hierarchy;
        let component = reference(self.f, h, &self.c.data, key)?
            .and_then(|k| h.components.get(&k))
            .filter(|c| super::modes::is_range(c.name))
            .ok_or_else(|| self.f.reject(key, Data("require a local range")))?;
        let range = super::search::range(self.f, h, component.owner)?;
        Ok(self.sources.searches.range(range))
    }
    fn target_ranges(&mut self, key: &'static str) -> Checked<Vec<crate::entity::RangeId>> {
        let h = self.sources.hierarchy;
        let rule = || self.f.reject(key, Data("require local ranges"));
        let list = self.c.data.get(key).map_err(|_| rule())?;
        let mut found = Vec::new();
        for item in list.elements().map_err(|_| rule())? {
            // 314B148 passes over an empty place.
            let Some(k) = item.target(&h.ids).map_err(|_| rule())? else {
                continue;
            };
            let c = h.components.get(&k);
            let c = c
                .filter(|c| super::modes::is_range(c.name))
                .ok_or_else(rule)?;
            found.push(super::search::range(self.f, h, c.owner)?);
        }
        let searches = &mut self.sources.searches;
        Ok(found.into_iter().map(|own| searches.range(own)).collect())
    }
    fn range(&mut self) -> Checked<()> {
        self.touches = true;
        Ok(())
    }
    fn add_children(&mut self, name: &'static str) -> Checked<Vec<group::Selection>> {
        let h = self.sources.hierarchy;
        let array = self
            .c
            .data
            .get(name)
            .map_err(|_| self.f.reject(name, Data("require an array of abilities")))?;
        let entries = if matches!(
            name,
            "_burstAttack" | "_funnelAction" | "_buildStoneAbility"
        ) {
            vec![array]
        } else {
            array
                .elements()
                .map_err(|_| self.f.reject(name, Data("require an array of abilities")))?
                .collect()
        };
        let mut selections = Vec::new();
        for (i, entry) in entries.into_iter().enumerate() {
            let path = self.f.below(&format!("{name}[{i}]."));
            let (index, trigger) = if matches!(name, "_abilityConfigs" | "_burstAttack") {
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
                        let trigger = super::search::any_trigger(&path, h, component.id)?;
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
            // 315B790 skips nulls, and an empty refresh list is valid.
            if name == "_abilitiesToRefresh" && index.is_none() {
                continue;
            }
            let index = index.ok_or_else(|| path.reject("", Data("require a child ability")))?;
            if class(self.c) == Some("AbilityExChargeGroup")
                && h.components.get(&index).and_then(class) != Some("ExChargeRangedAttack")
            {
                return Err(path.reject("", Data("require an ExChargeRangedAttack")));
            }
            let key = self.graph.read(&path, self.sources, index)?;
            self.children.push((key, trigger));
        }
        if self.children.is_empty()
            && class(self.c) != Some("ExtraAbilities")
            && name != "_abilitiesToRefresh"
        {
            return Err(self
                .f
                .reject(name, Abilities("require at least one child ability")));
        }
        Ok(selections)
    }
    fn linked_counters(&self) -> Checked<Vec<i64>> {
        let h = self.sources.hierarchy;
        let (field, expected, listed) = match class(self.c) {
            Some("TriggerExtraBehaviours") => ("_behaviours", "BuffTriggerEventCounter", true),
            Some("AbilityBehaviourEventLink") => ("_behavioursToLink", "AbilityEventCounter", true),
            _ => ("_linkedBehaviour", "AbilityEventCounter", false),
        };
        let invalid = || {
            self.f.reject(
                field,
                Data("require one local event counter per linked ability"),
            )
        };
        let keys = if listed {
            let list = self.c.data.get(field).map_err(|_| invalid())?;
            list.elements()
                .map_err(|_| invalid())?
                .map(|p| p.target(&h.ids).ok().flatten().ok_or_else(invalid))
                .collect::<Checked<Vec<_>>>()?
        } else {
            reference(self.f, h, &self.c.data, field)?
                .into_iter()
                .collect()
        };
        keys.into_iter()
            .map(|key| {
                let linked = h.components.get(&key).ok_or_else(invalid)?;
                let beside = h.components.values().filter(|c| c.owner == linked.owner);
                if class(linked) != Some(expected)
                    || beside.clone().any(|c| {
                        c.id != linked.id
                            && matches!(
                                class(c),
                                Some("AbilityEventCounter" | "BuffTriggerEventCounter")
                            )
                    })
                {
                    return Err(invalid());
                }
                let mut hosts = beside.filter(|c| modes::is_ability(c));
                let host = hosts.next().ok_or_else(invalid)?;
                if hosts.next().is_some() {
                    return Err(invalid());
                }
                Ok(host.id)
            })
            .collect()
    }
    fn ability_path(&self, name: &'static str) -> Checked<Option<i64>> {
        let h = self.sources.hierarchy;
        let Some(key) = reference(self.f, h, &self.c.data, name)? else {
            return Ok(None);
        };
        let ability = h.components.get(&key).filter(|c| modes::is_ability(c));
        ability
            .map(|c| Some(c.id))
            .ok_or_else(|| self.f.reject(name, Data("require a local ability")))
    }
    // 302BF84: modes point into the one trait assigned separately by Character, not copies of it.
    fn charge_slot(&mut self) -> Checked<Option<usize>> {
        let grouped = self.truth("_useChargeableGroup")?;
        let h = self.sources.hierarchy;
        let root = h
            .components
            .values()
            .find(|c| c.owner == 0 && c.data.declares("_traitAbility"));
        let pending = Data("require the charge counter of the owner's trait");
        let field = if grouped {
            "_chargeableGroup"
        } else {
            "_chargeAbility"
        };
        let root = root.ok_or_else(|| self.f.reject(field, pending))?;
        let ability = reference(self.f, h, &self.c.data, "_chargeAbility")?
            .ok_or_else(|| self.f.reject("_chargeAbility", pending))?;
        let ex = match h.components.get(&ability).and_then(class) {
            Some("ChargeRangedAttack" | "MergeableChargeRangeAttack") => false,
            Some("ExChargeRangedAttack") if !grouped => true,
            _ => {
                return Err(self
                    .f
                    .reject("_chargeAbility", Data("require a local ChargeRangedAttack")));
            }
        };
        let own = reference(self.f, h, &root.data, "_traitAbility")?;
        let (group, expected) = if grouped {
            (
                reference(self.f, h, &self.c.data, field)?,
                "AbilityChargeableGroup",
            )
        } else {
            self.ignore(Unused::Native, &["_chargeableGroup"]);
            if own == Some(ability) {
                return Ok(None);
            }
            self.check(ex, field, pending);
            (own, "AbilityExChargeGroup")
        };
        let group = group
            .filter(|&i| own == Some(i))
            .and_then(|i| h.components.get(&i))
            .filter(|c| class(c) == Some(expected))
            .ok_or_else(|| self.f.reject(field, pending))?;
        let members = group
            .data
            .get("_abilities")
            .map_err(|_| self.f.reject(field, pending))?;
        let mut members = members
            .elements()
            .map_err(|_| self.f.reject(field, pending))?;
        let index = members.position(|v| v.target(&h.ids).ok() == Some(Some(ability)));
        index.map(Some).ok_or_else(|| {
            self.f.reject(
                "_chargeAbility",
                Data("require a reactor of the specified group"),
            )
        })
    }
    fn seal_group(&mut self) {
        self.group_slots = Some(self.children.len());
    }
    fn children(&self) -> usize {
        self.children.len()
    }
    fn child(&self, name: &'static str) -> Checked<Option<usize>> {
        let child = reference(self.f, self.sources.hierarchy, &self.c.data, name)?;
        let place = child.map(|key| {
            let own = self.graph.keys.get(&key);
            let place = self.children.iter().position(|(c, _)| own == Some(c));
            place.ok_or_else(|| self.f.reject(name, Data("require a child of this group")))
        });
        place.transpose()
    }
    fn loops(&self, used: bool) -> Checked<Vec<(i32, Validator)>> {
        let name = "_abilityLoopSettings";
        let missing = |_| {
            self.f
                .reject(name, Data("require an array of loop settings"))
        };
        let settings = self.c.data.get(name).map_err(missing)?;
        let mut loops = Vec::new();
        for row in settings.elements().map_err(missing)? {
            if !used {
                row.ignore(Unused::Native, &["loopIndex", "validator"]);
                continue;
            }
            let index = Raw(self.f, &row).whole("loopIndex")?;
            let h = self.sources.hierarchy;
            let check = validator(self.f, h, &row, "validator", self.sources.user)?;
            let missing = || self.f.reject("validator", Data("require a loop validator"));
            loops.push((index, check.ok_or_else(missing)?));
        }
        Ok(loops)
    }
    fn conditional_actions(&mut self) -> Checked<Vec<(Option<Validator>, i32, ActionList)>> {
        let name = "_conditionalActions";
        let missing = |_| {
            self.f
                .reject(name, Data("require an array of conditional actions"))
        };
        let rows = self.c.data.get(name).map_err(missing)?;
        let mut all = Vec::new();
        let from = &mut self.sources;
        for (i, row) in rows.elements().map_err(missing)?.enumerate() {
            let f = &self.f.below(&format!("{name}[{i}]."));
            let check = validator(f, from.hierarchy, &row, "ownerValidator", from.user)?;
            let event = Raw(f, &row).whole("actionEvent")?;
            // GetProjectileActions 30361EC preprocesses them for the projectile together with its own (30364CC).
            let actions = component_actions(
                f,
                &row,
                "actions",
                from.board,
                from.user,
                from.templates.as_deref_mut(),
                Preprocess::Carrier,
            )?;
            row.close(f);
            all.push((check, event, actions));
        }
        Ok(all)
    }
}
