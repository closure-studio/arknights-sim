use super::combat::{Class, Problem, awakes, cap};
use super::search::rules;
use super::skill::{ACTIVE, AFTER, Broken, EFFECTS, HitPrefab, active, at, hit_buffs, no_prefix};
use super::talent::{ABILITY, basic, buffs};
use super::*;
use crate::entity::Rules;

const ACTION: &str = "Torappu.Battle.Abilities.AnimatedActionToOwnerAbility";
const SEQUENCE: &str = "Torappu.Battle.Abilities.AbilitySequenceGroup";
pub(super) const PARALLEL: &str = "Torappu.Battle.Abilities.AbilityParallelGroup";
/// It casts itself on whom its selector finds.
pub(super) const MARK: &str = "Torappu.Battle.Abilities.AnimatedActionToTargetAbility";
const SELF: &str = "Torappu.Battle.SelfSelector";

/// The classes that a node of a buff can cast from `_commonAbilities`; the first also from a talent.
pub(super) const CAST: [&str; 3] = [ACTIVE, ACTION, SEQUENCE];

/// Of an AnimatedActionToOwnerAbility and an AnimatedActionToTargetAbility. Not listed is what native
/// reads only under a field listed here or below.
const ACTION_ABILITY: &[(&str, i32)] = &[
    ("_interuptIfTargetDead", 0),
    ("_resetCdStrategy", 1),
    ("_selectTargetSource", 1),
    ("_selectTargetTiming", 0),
    ("_alwaysIncludeTarget", 1),
    ("_faceToFront", 0),
    ("_faceToFirstCastTarget", 0),
    ("_forceFaceToDirection", 0),
    ("_onlyPlayEndAnimWhenIsLastAbility", 0),
    ("_ignorePalsyInterrupt", 0),
    ("_affectedBySlowDown", 0),
];
const ACTION_UNSET: &[&str] = &[
    "_overrideSignalId",
    "_endAnimKey",
    "_downAnimKey",
    "_downEndAnimKey",
    "_upAnimKey",
    "_upEndAnimKey",
];
const TO_OWNER: &[(&str, i32)] = &[
    ("_timeMode", 1),
    ("_allowNoTarget", 0),
    // Its target is where it stands, so it turns nowhere (306B4D8).
    ("_faceToTarget", 1),
    ("_faceToDefault", 0),
];
/// Without an animation, which it neither waits for nor takes its time from.
const TO_TARGET: &[(&str, i32)] = &[
    ("_waitForAttackEvent", 0),
    ("_timeMode", 2),
    ("_allowNoTarget", 1),
    ("_faceToTarget", 0),
    ("_faceToDefault", 1),
];

/// As [`ACTION_ABILITY`]. A run stops the effect of no such ability, so `_alsoStopSubAbilityAffect`
/// (3069CF4) changes nothing.
const SEQUENCE_GROUP: &[(&str, i32)] = &[
    ("_forceNextIfCastFail", 0),
    ("_checkCanUseSubAbility", 0),
    ("_useLongestAbilityCooldown", 0),
    ("_fireCastStartEventWhenCast", 0),
    ("_stopMoveNextWhenNotCasting", 0),
    ("_alsoInterruptCurrentSubAbility", 0),
    ("_alsoStopSubAbilityAffect", 1),
    ("_alsoResetSubAbilityCooldown", 1),
    ("_setDataExceptRedundance", 0),
    ("_interruptIfTargetDead", 0),
    ("_castToInputPosIfTargetInvalid", 0),
    ("_timeMode", 1),
    ("_updateCooldownAfterSubAbilitiesAttached", 0),
    ("_enableLoop", 0),
];

const PARALLEL_GROUP: &[(&str, i32)] = &[
    ("m_Enabled", 1),
    ("_alsoInterruptSubAbilities", 0),
    ("_useEscaptime", 0),
    ("_finishAllAbilitiesIfOneFinish", 0),
    ("_timeMode", 1),
    ("_updateCooldownAfterSubAbilitiesAttached", 0),
];

/// An ability of `_commonAbilities`, of a group there or of a talent that a node of a buff casts.
pub(in crate::stage) struct ActivePrefab {
    path_id: i64,
    /// Its search name (2688A3C), if no other ability of the prefab has it.
    pub name: Option<String>,
    pub cast: ActiveCast,
    /// The `_buffs` of the BuffAfterAffecting beside it.
    pub after: Vec<PassivePrefab>,
}

pub(in crate::stage) enum ActiveCast {
    /// The `_buffs` of an ActiveBuffAbility.
    Buffs(Vec<PassivePrefab>),
    /// An AnimatedActionToOwnerAbility.
    Action {
        animation: String,
        cap: f32,
        /// `_waitForAttackEvent` 0.
        instant: bool,
        /// Its `_activeBuffs`.
        buffs: Vec<PassivePrefab>,
    },
    /// An AbilitySequenceGroup.
    Sequence {
        /// Indices into the [`ActivePrefab`] of the operator.
        children: Vec<usize>,
        always_next: bool,
    },
}

impl ActivePrefab {
    /// The animation key that it plays.
    pub(super) fn animation(&self) -> Option<&str> {
        match &self.cast {
            ActiveCast::Action { animation, .. } => Some(animation),
            ActiveCast::Buffs(_) | ActiveCast::Sequence { .. } => None,
        }
    }

    /// Every buff that it names.
    pub fn buffs(&self) -> impl Iterator<Item = &PassivePrefab> {
        let own = match &self.cast {
            ActiveCast::Buffs(buffs) | ActiveCast::Action { buffs, .. } => &**buffs,
            ActiveCast::Sequence { .. } => &[],
        };
        own.iter().chain(&self.after)
    }

    /// Adds `ability` to `known`, and after a group its children in their order. It is that of `talent`,
    /// or a common one.
    pub(super) fn read(
        h: &Hierarchy<'_>,
        ability: &Component<'_>,
        talent: Option<i64>,
        known: &mut Vec<Self>,
    ) -> std::result::Result<(), Broken> {
        let d = &ability.data;
        let class = ability.name.rsplit('.').next().expect("a class has a name");
        let prefix = format!("{class}.");
        let path = at(&prefix);
        if known.iter().any(|other| other.path_id == ability.id) {
            let rule = "require each ability once in _commonAbilities and their groups";
            return Err(path(("m_PathID", rule)));
        }
        awakes(h, ability.owner).map_err(&path)?;
        // A group passes over a child that is off (3068CA8).
        d.flags(&[("m_Enabled", 1)]).map_err(&path)?;
        no_prefix(d).map_err(&path)?;
        let selector = d.get("_selector").and_then(|s| s.pointer()).ok();
        let selects = |c: &Component<'_>| {
            ability.name == ACTION && c.name == SELF && selector == Some((0, c.id))
        };
        let mut beside = h.components.values().filter(|c| c.owner == ability.owner);
        let other = beside.find(|c| {
            ![Some(ability.id), talent].contains(&Some(c.id))
                && !["Transform", EFFECTS].contains(&c.name)
                && (c.name != AFTER || ability.name == SEQUENCE)
                && !selects(c)
        });
        if let Some(other) = other {
            // Without `_fireCastStartEventWhenCast` a BuffAfterAffecting never hears of a group (3069078).
            let rule = match ability.name {
                SEQUENCE => "require only effects beside it",
                _ => "require only a BuffAfterAffecting, effects and its SelfSelector beside it",
            };
            return Err((format!("{class}.{}", other.name), rule));
        }
        let cast = match ability.name {
            ACTIVE => {
                d.flags(&[("_waitForCasting", 0)]).map_err(&path)?;
                active(d).map_err(&path)?;
                ActiveCast::Buffs(buffs(ability, "_buffs", PassivePrefab::given)?)
            }
            ACTION => {
                let (animation, cap, instant) = action(h, d, selects).map_err(&path)?;
                ActiveCast::Action {
                    animation,
                    cap,
                    instant,
                    buffs: buffs(ability, "_activeBuffs", PassivePrefab::given)?,
                }
            }
            _ => {
                let checked = d.flags(ABILITY).and_then(|()| d.flags(SEQUENCE_GROUP));
                let checked = checked.and_then(|()| d.unset(&["_selector", "_overrideSignalId"]));
                checked.map_err(&path)?;
                ActiveCast::Sequence {
                    children: Vec::new(),
                    always_next: d.on("_alwaysNext").map_err(&path)?,
                }
            }
        };
        let mut followers = h.components.values();
        let after = followers.find(|c| c.owner == ability.owner && c.name == AFTER);
        let after = after.map(|c| {
            let check = c
                .data
                .flags(&[("m_Enabled", 1), ("_onlyCheckOnStopAffect", 0)]);
            check.map_err(at("BuffAfterAffecting."))?;
            buffs(c, "_buffs", PassivePrefab::given)
        });
        let index = known.len();
        known.push(Self {
            path_id: ability.id,
            name: unique_name(h, ability),
            cast,
            after: after.transpose()?.unwrap_or_default(),
        });
        if ability.name != SEQUENCE {
            return Ok(());
        }
        let list = || path(("_abilities", "require a list of at least one ability"));
        let slots = d.get("_abilities").map_err(|_| list())?;
        let mut found = Vec::new();
        for (i, slot) in slots.elements().map_err(|_| list())?.enumerate() {
            let below = |(field, rule): Broken| (format!("{class}._abilities[{i}].{field}"), rule);
            let child = slot.target(&h.ids).ok().flatten();
            let child = child.and_then(|child| h.components.get(&child));
            let child = child.filter(|child| [ACTIVE, ACTION].contains(&child.name));
            let rule = "require an ActiveBuffAbility or an AnimatedActionToOwnerAbility";
            let child = child.ok_or_else(|| below(("m_PathID".into(), rule)))?;
            found.push(known.len());
            Self::read(h, child, None, known).map_err(below)?;
        }
        if found.is_empty() {
            return Err(list());
        }
        if let ActiveCast::Sequence { children, .. } = &mut known[index].cast {
            *children = found;
        }
        Ok(())
    }
}

/// The search name of `ability`: its alias, or the name of its object (2688A3C).
fn unique_name(h: &Hierarchy<'_>, ability: &Component<'_>) -> Option<String> {
    let name = |c: &Component<'_>| {
        let alias = c.data.get("_metadata").ok()?;
        let alias = alias.value("namedAsAlias")?.as_str()?;
        let object = h.nodes[c.owner].name;
        Some(if alias.is_empty() { object } else { alias }.to_owned())
    };
    let own = name(ability)?;
    let named = h
        .components
        .values()
        .filter(|c| name(c).as_ref() == Some(&own));
    (named.count() == 1).then_some(own)
}

/// The animation of an AnimatedActionToOwnerAbility, its cap, and whether it waits for no event. Its own
/// actions are none; its buffs are read apart.
fn action(
    h: &Hierarchy<'_>,
    d: &Slot<'_, '_>,
    selects: impl Fn(&Component<'_>) -> bool,
) -> std::result::Result<(String, f32, bool), Problem> {
    animated(d, TO_OWNER)?;
    if !h.components.values().any(selects) {
        return Err(("_selector", "require a SelfSelector beside it"));
    }
    let key = d.value("_animKey").and_then(Value::as_str);
    let key = key.filter(|key| !key.is_empty());
    let key = key.ok_or(("_animKey", "require an animation key"))?;
    Ok((key.to_owned(), cap(d)?, !d.on("_waitForAttackEvent")?))
}

/// What an animated action needs, with those of its class, `own`.
fn animated(d: &Slot<'_, '_>, own: &[(&'static str, i32)]) -> std::result::Result<(), Problem> {
    d.flags(ABILITY)?;
    d.flags(ACTION_ABILITY)?;
    d.flags(own)?;
    d.unset(ACTION_UNSET)?;
    d.zeroes(&["_cooldown", "_preDelay", "_escapeTime"])?;
    let actions = d.get("_actions").ok();
    let actions = actions.as_ref().and_then(|s| s.value("SerializedState"));
    if !actions.is_some_and(|s| *s == "null" || *s == "[]") {
        return Err(("_actions.SerializedState", "require no action"));
    }
    Ok(())
}

/// How an AnimatedActionToTargetAbility without an animation finds whom it marks, and its
/// `_activeBuffs`, which it puts on them.
pub(super) fn mark(
    h: &Hierarchy<'_>,
    ability: &Component<'_>,
) -> std::result::Result<(Rules, Vec<HitPrefab>), Broken> {
    let name = "AnimatedActionToTargetAbility.";
    let d = &ability.data;
    let checked = animated(d, TO_TARGET).and_then(|()| d.unset(&["_animKey"]));
    let checked = checked.and_then(|()| no_prefix(d));
    checked.map_err(at(name))?;
    let class = Class::RangedAttack;
    let selector = d.get("_selector").and_then(|s| s.pointer()).ok();
    let selector = selector.filter(|&(file, _)| file == 0).map(|(_, id)| id);
    let rules = rules(h, selector, true, class, true);
    let rules = rules.map_err(at(&format!("{name}_selector.")))?;
    Ok((rules, hit_buffs(d, class, name)?))
}

/// The children of the AbilityParallelGroup `group`: one of each of these `classes`, as the `rule` says.
/// `affects` is its `_alsoCheckChildrenAffecting`.
pub(super) fn parallel<'h, 'a>(
    h: &'h Hierarchy<'a>,
    group: &Component<'_>,
    affects: bool,
    classes: [&str; 2],
    rule: &'static str,
) -> std::result::Result<[&'h Component<'a>; 2], Broken> {
    let path = at("AbilityParallelGroup.");
    let d = &group.data;
    let own = [("_alsoCheckChildrenAffecting", i32::from(affects))];
    let checked = awakes(h, group.owner).and_then(|()| basic(group));
    let checked = checked.and_then(|()| d.flags(PARALLEL_GROUP));
    let checked = checked.and_then(|()| d.flags(&own));
    let checked = checked.and_then(|()| d.unset(&["_mainAbility"]));
    checked.and_then(|()| no_prefix(d)).map_err(&path)?;
    let slots = d.get("_abilities");
    let slots = slots.as_ref().ok().and_then(|slots| slots.elements().ok());
    let child = |slot: Slot<'_, '_>| h.components.get(&slot.target(&h.ids).ok()??);
    let found: Option<Vec<_>> = slots.and_then(|slots| slots.map(child).collect());
    let children = match found.as_deref() {
        Some(&[first, second]) if [first.name, second.name] == classes => [first, second],
        _ => return Err(path(("_abilities", rule))),
    };
    // The skill or the module takes the one ability of its root (2A52F10, 29FDDA0).
    if children.iter().any(|child| child.owner == group.owner) {
        return Err(path((
            "_abilities",
            "require them on other objects than its own",
        )));
    }
    for child in children {
        let class = child.name.rsplit('.').next().expect("a class has a name");
        let on = awakes(h, child.owner).and_then(|()| child.data.flags(&[("m_Enabled", 1)]));
        on.map_err(at(&format!("{class}.")))?;
    }
    Ok(children)
}
