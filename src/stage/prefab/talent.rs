use super::combat::awakes;
use super::common::{PARALLEL, parallel, short};
use super::modes::lone_talent;
use super::search::range;
use super::skill::{ACTIVE, EFFECTS, flag, no_prefix};
use super::*;
use crate::entity::{Attribute, LifeType};
use crate::read::Rule::{Abilities, Skills, Targets};
use std::sync::Arc;

const TALENT: &str = "Torappu.Battle.Talent";
pub(super) const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const ATTACHMENT: &str = "Torappu.Battle.Abilities.PassiveAttachmentAbility";
const AURA: &str = "Torappu.Battle.Abilities.AuraAbility";
const GLOBAL_AURA: &str = "Torappu.Battle.Abilities.GlobalAuraAbility";
const TOGGLE: &str = "Torappu.Battle.Abilities.ToggleablePassiveBuffAbility";
const CHECKER: &str = "Torappu.Battle.Abilities.BlockedToggleChecker";
/// The classes of a `_traitAbility`.
pub(super) const TRAIT: [&str; 2] = [PASSIVE, PARALLEL];
const VALIDATOR: &str = "Torappu.Battle.TargetValidator";
const TAG_VALIDATOR: &str = "Torappu.Battle.FilterGroupTagTargetValidator";

/// What a talent must have, besides what [`TalentPrefab`] and `modes::Talent` hold.
const FLAGS: &[(&str, i32)] = &[
    ("_overwriteParentRangeId", 0),
    ("_overrideDefaultRangeId", 0),
    ("_fromRawDataToSkill", 0),
    ("_applyTalentRange", 0),
    ("_writeRangeIdToProjectileBlackboard", 0),
    ("_affectWhenNotRootTalent", 0),
    ("_scaleCertainKeyFlag", 0),
    ("_scaleCertainMode", 0),
];
pub(super) const ABILITY: &[(&str, i32)] = &[
    ("_interruptAbilityOnDetach", 0),
    ("_ignoreIfOwnerDead", 0),
    ("_forceAsDmgOrHealAbility", 0),
];

/// An aura takes its buffs back when it leaves and never enters its own operator (EXCLUDE).
const AURA_ABILITY: &[(&str, i32)] = &[
    ("_selfOption", 2),
    ("_removeBuffWhenTargetLeave", 1),
    ("_removeBuffWhenAbilityDetached", 1),
    ("_onlyAddBuffOnceForEachTarget", 0),
    ("_ignoreOwnerFakeDeath", 0),
];

/// A global aura reaches its own operator too (INCLUDE) and takes its buffs back when it leaves. The
/// rest is for what no run has: map layers, rally points and units that are reborn or disappear.
const GLOBAL_AURA_ABILITY: &[(&str, i32)] = &[
    ("_selfOption", 1),
    ("_removeBuffWhenAbilityDetached", 1),
    ("_removeBuffIncludeReborning", 0),
    ("_onlyDetactTargetWhenStarted", 0),
    ("_onlyDetectCurrentMapLayer", 0),
    ("_listenUnitRebornEvent", 0),
    ("_tryRemoveBuffFirstWhenReborn", 0),
    ("_useDurableRallyPointLikeSwitch", 0),
    ("_forceRemoveAllBuffsByKey", 0),
    ("_forceTick", 0),
    ("_excludeReborningEntity", 0),
    ("_clearBuffsWhenDisappear", 0),
];

/// The options of a validator that takes allies on the ground and in the air (2B18F14, 2B25538). The third
/// lets every side pass, with or without the advanced ones (2B251FC).
const ALLIES: &[(&str, i32)] = &[
    ("targetSide", 1),
    ("targetMotion", 3),
    ("ignoreTargetSide", 0),
];
/// Those of an attachment, for whom a heal can reach.
const HEALED: &[(&str, i32)] = &[("targetCategory", 3), ("enableAdvancedOptions", 0)];
/// What native then does not read (2B255AC).
const ADVANCED: &[&str] = &[
    "checkUnitType",
    "containSomeAbnormalFlags",
    "excludeSomeAbnormalFlags",
    "excludedBuffKeys",
    "ignoreAllyTargetFree",
    "ignoreTargetFree",
    "professionMask",
    "purposeMask",
];
/// Those of an aura, for every operator. Without the advanced ones it would ask for no flag (2B255AC), and
/// with `ignoreAllyTargetFree` not for that one (2B25728).
const OPERATORS: &[(&str, i32)] = &[
    ("enableAdvancedOptions", 1),
    ("ignoreAllyTargetFree", 0),
    ("ignoreTargetFree", 0),
    ("targetCategory", 1),
    ("purposeMask", 0),
    ("professionMask", 0),
    ("excludeSomeAbnormalFlags", 0),
    ("containSomeAbnormalFlags", 0),
    ("checkUnitType", 0),
];

/// What a talent does to an operator that has it, besides feeding the slots of its modes.
pub(in crate::stage) struct TalentPrefab {
    /// `_attachInDummy` and `_attachPassiveBuffsOnDummy` of its ability: whether a preview of the operator has
    /// its passives (2B694A0-C4, 268A21C), as loading makes one.
    pub dummy: bool,
    /// The `_buffs` of its PassiveBuffAbility or the `_passiveBuffs` of its AuraAbility, in order.
    /// They stay until the talent leaves.
    pub passives: Vec<Arc<BuffData>>,
    /// The `_additiveActiveBuffs` of a PassiveAttachmentAbility, in order, which every heal of the
    /// operator puts on its target. Each has a lifetime.
    pub attached: Vec<Arc<BuffData>>,
    pub aura: Option<AuraPrefab>,
    /// Its ActiveBuffAbility, which waits for a node to cast it.
    pub active: Option<ActivePrefab>,
}

/// An AuraAbility or a GlobalAuraAbility.
pub(in crate::stage) struct AuraPrefab {
    /// The `_tags` of a global one, which reaches whoever has one of them. The other reaches by range.
    pub tags: Option<Vec<String>>,
    /// Its `_buffs`, in order.
    pub buffs: Vec<Arc<BuffData>>,
}

pub(in crate::stage) enum ModulePart {
    /// The `_buffs` of the ability on its root, which stands in for the `_traitAbility` (2FDA9AC).
    Trait(TraitPrefab),
    /// A talent beside those of the operator (2FDBF7C).
    Talent(Box<Talent>, TalentPrefab),
}

impl ModulePart {
    /// Its inner error has everything that no run executes.
    pub(super) fn read(h: &Hierarchy<'_>) -> Result<Judged<Self>> {
        if let Some((talent, default)) = lone_talent(h)? {
            let prefab = Faults::read(|f| {
                // The modes are those of the operator.
                let rule = Skills("require -1 on a module part");
                f.check(default < 0, "Talent._defaultModeIndex", rule);
                TalentPrefab::read(f, h, &talent)
            });
            return Ok(prefab.map(|prefab| Self::Talent(Box::new(talent), prefab)));
        }
        let shown = |c: &&Component<'_>| ["Transform", EFFECTS].contains(&c.name);
        // GetComponent on the root (29FDDA0).
        let mut root = h.components.values().filter(|c| c.owner == 0);
        let ability = root.find(|c| !shown(c));
        let own = Faults::read(|f| {
            let missing = || f.reject(PASSIVE, Skills("require one"));
            TraitPrefab::read(f, h, ability.ok_or_else(missing)?)
        });
        Ok(own.map(Self::Trait))
    }

    pub fn buffs(&self) -> Box<dyn Iterator<Item = &Arc<BuffData>> + '_> {
        match self {
            Self::Trait(this) => Box::new(this.buffs()),
            Self::Talent(_, talent) => Box::new(talent.buffs()),
        }
    }
}

/// What the ability that is the trait of an operator puts on it.
#[derive(Default)]
pub(in crate::stage) struct TraitPrefab {
    /// The `_buffs` of its PassiveBuffAbility, which stay.
    pub passives: Vec<Arc<BuffData>>,
    /// Those of its ToggleablePassiveBuffAbility, which stay as long as the operator blocks anyone.
    pub blocking: Vec<Arc<BuffData>>,
}

impl TraitPrefab {
    /// Every buff that it names.
    pub fn buffs(&self) -> impl Iterator<Item = &Arc<BuffData>> {
        self.passives.iter().chain(&self.blocking)
    }

    /// `ability` is a PassiveBuffAbility, or an AbilityParallelGroup of one and a
    /// ToggleablePassiveBuffAbility.
    pub(super) fn read(
        f: &Faults<'_>,
        h: &Hierarchy<'_>,
        ability: &Component<'_>,
    ) -> Checked<Self> {
        let (passive, toggle) = if ability.name == PARALLEL {
            let rule = "require a PassiveBuffAbility and then a ToggleablePassiveBuffAbility";
            let [passive, toggle] = parallel(f, h, ability, false, [PASSIVE, TOGGLE], rule)?;
            (passive, Some(toggle))
        } else if ability.name == PASSIVE {
            (ability, None)
        } else {
            let rule = Skills("require one PassiveBuffAbility as a trait");
            return Err(f.reject(ability.name, rule));
        };
        let mut own = vec![ability.id, passive.id];
        own.extend(toggle.map(|toggle| toggle.id));
        let checker = toggle.map(|toggle| checker(f, h, toggle));
        let missing = matches!(checker, Some(Err(_)));
        own.extend(checker.and_then(Checked::ok));
        let rule = Skills("require one PassiveBuffAbility with its effects as a trait");
        for other in below(h, ability.owner) {
            let known = own.contains(&other.id) || missing && other.name == CHECKER;
            f.check(known, other.name, rule);
        }
        let read = |ability: &Component<'_>| {
            let own = &f.below(&format!("{}.", short(ability.name)));
            awakes(own, h, ability.owner);
            basic(own, ability);
            no_prefix(own, &ability.data);
            let buffs = buffs(f, ability, "_buffs", |f, d| self::passive(f, d, None));
            ability.data.close(own);
            buffs
        };
        let (passives, blocking) = (read(passive), toggle.map(read).transpose());
        Ok(Self {
            passives: passives?,
            blocking: blocking?.unwrap_or_default(),
        })
    }
}

/// The BlockedToggleChecker of the ToggleablePassiveBuffAbility `toggle`, by its path ID.
fn checker(f: &Faults<'_>, h: &Hierarchy<'_>, toggle: &Component<'_>) -> Checked<i64> {
    let own = &f.below("ToggleablePassiveBuffAbility.");
    let d = &toggle.data;
    let flags = &[("_setToggleFalseOnDetached", 0), ("_isInverseToggle", 0)];
    d.flags(own, Skills, flags);
    let unset = ["_unmanagedBuffsWhenToggleOn", "_buffsWhenToggleOff"];
    d.unset(own, Skills, &unset);
    let checker = d.get("_checker").and_then(|slot| slot.target(&h.ids));
    let checker = checker.ok().flatten();
    let checker = checker.and_then(|index| h.components.get(&index));
    let checker = checker.filter(|c| c.name == CHECKER && c.owner == toggle.owner);
    let rule = Skills("require a BlockedToggleChecker beside it");
    let checker = checker.ok_or_else(|| own.reject("_checker", rule))?;
    let f = &f.below("BlockedToggleChecker.");
    let flags = &[("_blockMinCnt", 1), ("_blockMaxCnt", -1)];
    checker.data.flags(f, Skills, flags);
    checker.data.unset(f, Skills, &["_buffsToBlockee"]);
    checker.data.close(f);
    Ok(checker.id)
}

/// The components on `node` and below it that a battle acts on.
fn below<'h, 'a>(h: &'h Hierarchy<'a>, node: usize) -> impl Iterator<Item = &'h Component<'a>> {
    let acts = |c: &&Component<'_>| !["Transform", EFFECTS].contains(&c.name);
    let all = h.components.values().filter(acts);
    all.filter(move |c| h.chain(c.owner).any(|n| n == node))
}

/// What every ability of a talent or a trait must have.
pub(super) fn basic(f: &Faults<'_>, ability: &Component<'_>) {
    ability.data.flags(f, Abilities, ABILITY);
    let unset = &["_selector", "_overrideSignalId"];
    ability.data.unset(f, Abilities, unset);
}

/// What `read` makes of each buff in a list of `ability`.
pub(super) fn buffs(
    f: &Faults<'_>,
    ability: &Component<'_>,
    field: &'static str,
    read: impl Fn(&Faults<'_>, &Slot<'_, '_>) -> Checked<Arc<BuffData>>,
) -> Checked<Vec<Arc<BuffData>>> {
    let f = &f.below(&format!("{}.", short(ability.name)));
    let list = || f.reject(field, Data("require a list"));
    let buffs = ability.data.get(field).map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    every(buffs.map(|(i, d)| read(&f.below(&format!("{field}[{i}].")), &d)))
}

impl TalentPrefab {
    /// Every buff that it names.
    pub fn buffs(&self) -> impl Iterator<Item = &Arc<BuffData>> {
        let aura = self.aura.iter().flat_map(|aura| &aura.buffs);
        let active = self.active.iter().flat_map(ActivePrefab::buffs);
        let buffs = self.passives.iter().chain(&self.attached);
        buffs.chain(aura).chain(active)
    }

    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, talent: &Talent) -> Checked<Self> {
        if talent.class != TALENT {
            return Err(f.reject(&talent.class, Skills("require Talent")));
        }
        let ability = talent.ability.as_ref();
        let missing = || f.reject(TALENT, Skills("require an ability beside it"));
        let ability = ability.ok_or_else(missing)?;
        if ![PASSIVE, ATTACHMENT, AURA, GLOBAL_AURA, ACTIVE].contains(&&*ability.class) {
            let rule = "require PassiveBuffAbility, PassiveAttachmentAbility, AuraAbility, \
                        GlobalAuraAbility or ActiveBuffAbility";
            return Err(f.reject(&ability.class, Abilities(rule)));
        }
        let own = &f.below("Talent.");
        let mode = talent.mode;
        let rule = match (&*ability.class, mode) {
            (ATTACHMENT, Some(_)) => Some("require an attachment outside the objects of the modes"),
            (AURA, None) => Some("require an aura below the object of a mode"),
            (GLOBAL_AURA, Some(_)) => {
                Some("require a global aura outside the objects of the modes")
            }
            (ACTIVE, Some(_)) => {
                Some("require an ability that a node casts outside the objects of the modes")
            }
            _ => None,
        };
        if let Some(rule) = rule {
            own.reject("mode", Skills(rule));
        }
        let component = |id: i64| &h.components[&h.ids[&id]];
        let (talent, ability) = (component(talent.path_id), component(ability.path_id));
        let used = ability.data.get("_targetValidator");
        let used = used.and_then(|d| d.pointer()).ok();
        let class = match ability.name {
            GLOBAL_AURA => TAG_VALIDATOR,
            _ => VALIDATOR,
        };
        let validator = |c: &&Component<'_>| c.name == class && used == Some((0, c.id));
        let parts: &[&str] = match ability.name {
            AURA => &["Rigidbody2D", "Torappu.Battle.AutoLoadBoxRange"],
            _ => &[],
        };
        let rule = "require only its ability with its parts and effects beside the talent";
        for other in below(h, talent.owner) {
            let known = [talent.id, ability.id].contains(&other.id)
                || parts.contains(&other.name)
                || validator(&other);
            f.check(known, other.name, Skills(rule));
        }
        awakes(own, h, talent.owner);
        talent.data.flags(own, Skills, FLAGS);
        let dummy = flag(own, &talent.data, "_attachInDummy")?
            && flag(own, &ability.data, "_attachPassiveBuffsOnDummy")?;
        talent.data.close(own);
        if ability.name == ACTIVE {
            let mut known = Vec::new();
            ActivePrefab::read(f, h, ability, Some(talent.id), &mut known)?;
            return Ok(Self {
                dummy,
                passives: Vec::new(),
                attached: Vec::new(),
                aura: None,
                active: known.pop(),
            });
        }

        let own = &f.below(&format!("{}.", short(ability.name)));
        let d = &ability.data;
        basic(own, ability);
        // The validator, if every ally passes that these options let pass, besides those of ALLIES.
        let allies = |options, unset: &[&'static str]| {
            let validator = h.components.values().find(validator);
            let rule = Data("require the validator of its class in this prefab");
            let missing = || own.reject("_targetValidator", rule);
            let validator = &validator.ok_or_else(missing)?.data;
            let data = validator.get("_targetOptions").map_err(|_| missing())?;
            let f = &f.below("TargetValidator._targetOptions.");
            data.flags(f, Targets, ALLIES);
            data.flags(f, Targets, options);
            data.unset(f, Targets, unset);
            Ok(validator)
        };
        let reaching = || buffs(f, ability, "_buffs", self::reaching);
        let (mut attached, mut aura) = (Ok(Vec::new()), Ok(None));
        let mut field = "_buffs";
        match ability.name {
            ATTACHMENT => {
                d.flags(own, Skills, &[("_targetFamilyMask", 15)]);
                d.unset(own, Skills, &["_probKey"]);
                let valid = allies(HEALED, &[]);
                attached = buffs(f, ability, "_additiveActiveBuffs", untimed);
                let valid = valid?;
                if let Ok(options) = valid.get("_targetOptions") {
                    options.ignore(Unused::Native, ADVANCED);
                }
                valid.close(&f.below("TargetValidator."));
            }
            AURA => {
                d.flags(own, Skills, AURA_ABILITY);
                let valid = allies(OPERATORS, &["excludedBuffKeys"]);
                range(own, h, ability.owner, true);
                aura = reaching().and_then(|buffs| {
                    valid?.close(&f.below("TargetValidator."));
                    Ok(Some(AuraPrefab { tags: None, buffs }))
                });
                field = "_passiveBuffs";
            }
            GLOBAL_AURA => {
                d.flags(own, Skills, GLOBAL_AURA_ABILITY);
                let validator = allies(OPERATORS, &["excludedBuffKeys"]);
                let f = &f.below("FilterGroupTagTargetValidator.");
                let tags = validator.and_then(|validator| {
                    let tags = strings(f, validator, "_tags");
                    validator.close(f);
                    tags
                });
                aura = reaching().and_then(|buffs| {
                    let tags = Some(tags?);
                    Ok(Some(AuraPrefab { tags, buffs }))
                });
                field = "_passiveBuffs";
            }
            _ => {}
        }
        let passives = buffs(f, ability, field, |f, d| passive(f, d, mode));
        d.close(own);
        Ok(Self {
            dummy,
            passives: passives?,
            attached: attached?,
            aura: aura?,
            active: None,
        })
    }
}

fn strings(f: &Faults<'_>, d: &Slot<'_, '_>, field: &'static str) -> Checked<Vec<String>> {
    let list = d.value(field).and_then(Value::as_array);
    let strings = list.and_then(|list| list.iter().map(|s| Some(s.as_str()?.into())).collect());
    strings.ok_or_else(|| f.reject(field, Data("require a list of strings")))
}

const MODIFIERS: &str = "attributes.attributeModifiers";

/// One that comes or goes while an ability of its unit is cast, or within a switch of its mode.
pub(super) fn untimed(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<Arc<BuffData>> {
    let data = buff_data(f, d)?;
    let timed = [Attribute::AttackSpeed, Attribute::BaseAttackTime];
    let mut changes = data.changes.iter();
    let none = !changes.any(|change| timed.contains(&change.attribute));
    let rule = "require none of the attack time, which changes with an animation (T8)";
    f.check(none, MODIFIERS, Abilities(rule));
    Ok(data.into())
}

/// Of a talent below `mode`, if there is one.
pub(super) fn passive(
    f: &Faults<'_>,
    d: &Slot<'_, '_>,
    mode: Option<usize>,
) -> Checked<Arc<BuffData>> {
    match mode {
        Some(_) => untimed(f, d),
        None => Ok(buff_data(f, d)?.into()),
    }
}

/// Without modifiers, so that none changes the HP or the attack of others in the middle of a tick.
fn reaching(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<Arc<BuffData>> {
    let data = buff_data(f, d)?;
    let rule = Abilities("require none on an aura before T8");
    f.check(data.changes.is_empty(), MODIFIERS, rule);
    Ok(data.into())
}

/// Of an ability of `_commonAbilities` that is cast.
pub(super) fn given(f: &Faults<'_>, d: &Slot<'_, '_>) -> Checked<Arc<BuffData>> {
    let data = buff_data(f, d)?;
    let rule = Abilities("require IMMEDIATELY or INFINITY");
    f.check(data.life != LifeType::Limited, "lifeTimeType", rule);
    Ok(data.into())
}
