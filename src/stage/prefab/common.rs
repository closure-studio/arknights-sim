use super::combat::{Class, awakes, cap};
use super::search::rules;
use super::skill::{ACTIVE, AFTER, EFFECTS, active, hit_buffs, no_prefix};
use super::talent::{ABILITY, basic, buffs};
use super::*;
use crate::entity::Rules;
use crate::read::Rule::{Abilities, Skills};
use std::sync::Arc;

const ACTION: &str = "Torappu.Battle.Abilities.AnimatedActionToOwnerAbility";
const SEQUENCE: &str = "Torappu.Battle.Abilities.AbilitySequenceGroup";
pub(super) const PARALLEL: &str = "Torappu.Battle.Abilities.AbilityParallelGroup";
/// It casts itself on whom its selector finds.
pub(super) const MARK: &str = "Torappu.Battle.Abilities.AnimatedActionToTargetAbility";
const SELF: &str = "Torappu.Battle.SelfSelector";

/// The classes that a node of a buff can cast from `_commonAbilities`; the first also from a talent.
pub(super) const CAST: [&str; 3] = [ACTIVE, ACTION, SEQUENCE];

/// Of an AnimatedActionToOwnerAbility and an AnimatedActionToTargetAbility.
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
    ("_checkFaceToFirstCastTargetDownAttack", 0),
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
    ("_attackType", 1),
    ("_useDynamicAttackType", 0),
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
    pub after: Vec<Arc<BuffData>>,
}

pub(in crate::stage) enum ActiveCast {
    /// The `_buffs` of an ActiveBuffAbility.
    Buffs(Vec<Arc<BuffData>>),
    /// An AnimatedActionToOwnerAbility.
    Action {
        animation: String,
        cap: f32,
        /// `_waitForAttackEvent` 0.
        instant: bool,
        /// Its `_activeBuffs`.
        buffs: Vec<Arc<BuffData>>,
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
    pub fn buffs(&self) -> impl Iterator<Item = &Arc<BuffData>> {
        let own = match &self.cast {
            ActiveCast::Buffs(buffs) | ActiveCast::Action { buffs, .. } => &**buffs,
            ActiveCast::Sequence { .. } => &[],
        };
        own.iter().chain(&self.after)
    }

    /// Adds `ability` to `known`, and after a group its children in their order. It is that of `talent`,
    /// or a common one.
    pub(super) fn read(
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        ability: &Component<'_>,
        talent: Option<i64>,
        known: &mut Vec<Self>,
    ) -> Checked<()> {
        let d = &ability.data;
        let class = short(ability.name);
        let own = &f.below(&format!("{class}."));
        if known.iter().any(|other| other.path_id == ability.id) {
            let rule = Skills("require each ability once in _commonAbilities and their groups");
            return Err(own.reject("m_PathID", rule));
        }
        awakes(own, h, ability.owner);
        no_prefix(own, d);
        let selector = d.get("_selector").and_then(|s| s.pointer()).ok();
        let selects = |c: &Component<'_>| {
            ability.name == ACTION && c.name == SELF && selector == Some((0, c.id))
        };
        for other in h.components.values().filter(|c| {
            c.owner == ability.owner
                && ![Some(ability.id), talent].contains(&Some(c.id))
                && !["Transform", EFFECTS].contains(&c.name)
                && (c.name != AFTER || ability.name == SEQUENCE)
                && !selects(c)
        }) {
            // Without `_fireCastStartEventWhenCast` a BuffAfterAffecting never hears of a group (3069078).
            let rule = match ability.name {
                SEQUENCE => "require only effects beside it",
                _ => "require only a BuffAfterAffecting, effects and its SelfSelector beside it",
            };
            own.reject(other.name, Abilities(rule));
        }
        let cast = match ability.name {
            ACTIVE => {
                d.flags(own, Abilities, &[("_waitForCasting", 0)]);
                active(own, d);
                buffs(f, ability, "_buffs", talent::given).map(ActiveCast::Buffs)
            }
            ACTION => {
                let action = action(own, h, d, selects);
                let buffs = buffs(f, ability, "_activeBuffs", talent::given);
                action.and_then(|(animation, cap, instant)| {
                    Ok(ActiveCast::Action {
                        animation,
                        cap,
                        instant,
                        buffs: buffs?,
                    })
                })
            }
            _ => {
                d.flags(own, Abilities, ABILITY);
                d.flags(own, Abilities, SEQUENCE_GROUP);
                // The validators of the loops get their data even without `_enableLoop` (306873C).
                let unset = &["_selector", "_overrideSignalId", "_abilityLoopSettings"];
                d.unset(own, Abilities, unset);
                let always_next = d.on(own, Abilities, "_alwaysNext");
                always_next.map(|always_next| ActiveCast::Sequence {
                    children: Vec::new(),
                    always_next,
                })
            }
        };
        let mut followers = h.components.values();
        let after = followers.find(|c| c.owner == ability.owner && c.name == AFTER);
        let after = after.map(|c| {
            let own = &f.below("BuffAfterAffecting.");
            c.data
                .flags(own, Abilities, &[("_onlyCheckOnStopAffect", 0)]);
            let buffs = buffs(f, c, "_buffs", talent::given);
            c.data.close(own);
            buffs
        });
        let index = known.len();
        known.push(Self {
            path_id: ability.id,
            name: unique_name(h, ability),
            cast: cast?,
            after: after.transpose()?.unwrap_or_default(),
        });
        let rule = Skills("require a list of at least one ability");
        let list = || own.reject("_abilities", rule);
        let slots = d.get("_abilities");
        d.close(own);
        if ability.name != SEQUENCE {
            return Ok(());
        }
        let slots = slots.map_err(|_| list())?;
        let slots = slots.elements().map_err(|_| list())?.enumerate();
        let found = every(slots.map(|(i, slot)| {
            let below = own.below(&format!("_abilities[{i}]."));
            let child = slot.target(&h.ids).ok().flatten();
            let child = child.and_then(|child| h.components.get(&child));
            let child = child.filter(|child| [ACTIVE, ACTION].contains(&child.name));
            let rule = Abilities("require an ActiveBuffAbility or an AnimatedActionToOwnerAbility");
            let child = child.ok_or_else(|| below.reject("m_PathID", rule))?;
            let place = known.len();
            Self::read(&below, h, child, None, known)?;
            Ok(place)
        }))?;
        if found.is_empty() {
            return Err(list());
        }
        if let ActiveCast::Sequence { children, .. } = &mut known[index].cast {
            *children = found;
        }
        Ok(())
    }
}

/// The name of a class without its namespace.
pub(super) fn short(class: &str) -> &str {
    class.rsplit('.').next().expect("a class has a name")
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
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    d: &Slot<'_, '_>,
    selects: impl Fn(&Component<'_>) -> bool,
) -> Checked<(String, f32, bool)> {
    animated(f, d, TO_OWNER);
    let selected = h.components.values().find(|c| selects(c));
    let rule = Abilities("require a SelfSelector beside it");
    f.check(selected.is_some(), "_selector", rule);
    if let Some(selector) = selected {
        selector.data.close(&f.below("SelfSelector."));
    }
    let key = d.value("_animKey").and_then(Value::as_str);
    let key = key.filter(|key| !key.is_empty());
    let key = key.ok_or_else(|| f.reject("_animKey", Data("require an animation key")));
    let (cap, waits) = (cap(f, d), d.on(f, Abilities, "_waitForAttackEvent"));
    Ok((key?.to_owned(), cap?, !waits?))
}

/// What an animated action needs, with those of its class, `own`.
fn animated(f: &Faults<'_>, d: &Slot<'_, '_>, own: &[(&'static str, i32)]) {
    d.flags(f, Abilities, ABILITY);
    d.flags(f, Abilities, ACTION_ABILITY);
    d.flags(f, Abilities, own);
    d.unset(f, Abilities, ACTION_UNSET);
    let times = &["_cooldown", "_preDelay", "_escapeTime"];
    d.zeroes(f, Abilities, times);
    let actions = d.get("_actions").ok();
    let actions = actions.as_ref().and_then(|s| s.value("SerializedState"));
    let none = actions.is_some_and(|s| *s == "null" || *s == "[]");
    let rule = Abilities("require no action");
    f.check(none, "_actions.SerializedState", rule);
}

/// How an AnimatedActionToTargetAbility without an animation finds whom it marks, and its
/// `_activeBuffs`, which it puts on them.
pub(super) fn mark(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    ability: &Component<'_>,
) -> Checked<(Rules, Vec<Arc<BuffData>>)> {
    let f = &f.below("AnimatedActionToTargetAbility.");
    let d = &ability.data;
    animated(f, d, TO_TARGET);
    d.unset(f, Abilities, &["_animKey"]);
    d.ignore(Unused::Native, &["_maxAnimScale"]);
    no_prefix(f, d);
    let class = Class::RangedAttack;
    let selector = d.get("_selector").and_then(|s| s.pointer()).ok();
    let selector = selector.filter(|&(file, _)| file == 0).map(|(_, id)| id);
    let rules = rules(&f.below("_selector."), h, selector, true, class, true);
    let buffs = hit_buffs(f, d);
    d.close(f);
    Ok((rules?, buffs?))
}

/// The children of the AbilityParallelGroup `group`: one of each of these `classes`, as the `rule` says.
/// `affects` is its `_alsoCheckChildrenAffecting`.
pub(super) fn parallel<'h, 'a>(
    f: &Faults<'_>,
    h: &'h Hierarchy<'a>,
    group: &Component<'_>,
    affects: bool,
    classes: [&str; 2],
    rule: &'static str,
) -> Checked<[&'h Component<'a>; 2]> {
    let own = &f.below("AbilityParallelGroup.");
    let d = &group.data;
    awakes(own, h, group.owner);
    basic(own, group);
    d.flags(own, Abilities, PARALLEL_GROUP);
    let affecting = [("_alsoCheckChildrenAffecting", i32::from(affects))];
    d.flags(own, Abilities, &affecting);
    d.unset(own, Abilities, &["_mainAbility"]);
    no_prefix(own, d);
    let slots = d.get("_abilities");
    d.close(own);
    let slots = slots.as_ref().ok().and_then(|slots| slots.elements().ok());
    let child = |slot: Slot<'_, '_>| h.components.get(&slot.target(&h.ids).ok()??);
    let found: Option<Vec<_>> = slots.and_then(|slots| slots.map(child).collect());
    let children = match found.as_deref() {
        Some(&[first, second]) if [first.name, second.name] == classes => [first, second],
        _ => return Err(own.reject("_abilities", Abilities(rule))),
    };
    // The skill or the module takes the one ability of its root (2A52F10, 29FDDA0).
    let apart = children.iter().all(|child| child.owner != group.owner);
    let rule = Skills("require them on other objects than its own");
    own.check(apart, "_abilities", rule);
    for child in children {
        awakes(&f.below(&format!("{}.", short(child.name))), h, child.owner);
    }
    Ok(children)
}
