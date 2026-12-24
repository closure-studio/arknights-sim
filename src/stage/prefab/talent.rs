use super::combat::{Problem, awakes};
use super::common::{PARALLEL, parallel};
use super::modes::lone_talent;
use super::search::range;
use super::skill::{
    ACTIVE, Broken, BuffData, COMBO_IMMUNE, EFFECTS, IMMUNE, Known, PRIORITY, at, gives, no_prefix,
};
use super::*;
use crate::entity::{Attribute, Flag};
use crate::stage::blackboard::{Blackboard, BlackboardValue};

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

/// The flags of a buff that a talent keeps on others.
const STOPPED: &[Known] = &[gives(1, Flag::SpRecoverStopped)];
/// Those of one that an operator keeps on itself. Nothing shortens it if it has a lifetime, as no operator
/// has a status resistance.
const OWN: &[Known] = &[
    gives(1, Flag::SpRecoverStopped),
    gives(3, Flag::BlockFree),
    gives(5, Flag::Invincible),
    gives(6, Flag::Undeadable),
    gives(7, Flag::HealFree),
    gives(15, Flag::AllyTargetFree),
    gives(18, Flag::ForceDisarmed),
    (IMMUNE, 0, Some(Flag::StunImmune)),
    // FROZEN, STUNNED_NO_AMPLIFY_DAMAGE and SLEEPING: no buff of a run gives them.
    (IMMUNE, 16, None),
    (IMMUNE, 19, None),
    (COMBO_IMMUNE, 0, None),
];

/// What a talent must have. Not listed are what only previews read (`_attachInDummy`), what
/// `modes::Talent` holds, and the lists that native reads only under a flag listed here.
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

/// The options of a validator that takes allies on the ground and in the air (2B18F14, 2B25538).
const ALLIES: &[(&str, i32)] = &[("targetSide", 1), ("targetMotion", 3)];
/// Those of an attachment, for whom a heal can reach. Without the advanced ones it reads no others
/// (2B255AC).
const HEALED: &[(&str, i32)] = &[("targetCategory", 3), ("enableAdvancedOptions", 0)];
/// Those of an aura, for every operator. Without the advanced ones it would ask for no flag (2B255AC), and
/// with `ignoreAllyTargetFree` not for that one (2B25728). Not listed are the values that native reads only
/// under a flag listed here.
const OPERATORS: &[(&str, i32)] = &[
    ("enableAdvancedOptions", 1),
    ("ignoreAllyTargetFree", 0),
    ("targetCategory", 1),
    ("ignoreTargetSide", 0),
    ("purposeMask", 0),
    ("professionMask", 0),
    ("excludeSomeAbnormalFlags", 0),
    ("containSomeAbnormalFlags", 0),
    ("checkUnitType", 0),
];

/// What a talent does to an operator that has it, besides feeding the slots of its modes.
pub(in crate::stage) struct TalentPrefab {
    /// The `_buffs` of its PassiveBuffAbility or the `_passiveBuffs` of its AuraAbility, in order.
    /// They stay until the talent leaves.
    pub passives: Vec<PassivePrefab>,
    /// The `_additiveActiveBuffs` of a PassiveAttachmentAbility, in order, which every heal of the
    /// operator puts on its target. Each has a lifetime.
    pub attached: Vec<PassivePrefab>,
    pub aura: Option<AuraPrefab>,
    /// Its ActiveBuffAbility, which waits for a node to cast it.
    pub active: Option<ActivePrefab>,
}

/// An AuraAbility or a GlobalAuraAbility.
pub(in crate::stage) struct AuraPrefab {
    /// The `_tags` of a global one, which reaches whoever has one of them. The other reaches by range.
    pub tags: Option<Vec<String>>,
    /// Its `_buffs`, in order.
    pub buffs: Vec<PassivePrefab>,
}

/// `lifeTimeType` of a buff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::stage) enum Lifetime {
    /// IMMEDIATELY: it is over with its start.
    Instant = 0,
    /// LIMITED: it ends after the `duration` of the board.
    Limited = 1,
    /// INFINITY.
    Endless = 2,
}

/// A BuffData of a talent.
pub(in crate::stage) struct PassivePrefab {
    pub buff: BuffData,
    /// Its `templateKey`.
    pub template: String,
    pub lifetime: Lifetime,
    /// `stripBlackboardParamsWithBuffKey`: it receives only the entries addressed to its key, and the
    /// `duration` of the whole board if none of them is one.
    pub addressed: bool,
    /// `disableOverride` 0.
    pub grouped: bool,
    /// `overrideKey`: its group, if that is not its key.
    pub named: Option<String>,
    /// `priority`, unless it is negative.
    pub fixed: Option<i32>,
    /// Without that, the entries of the board that make up its priority, in place of its modifiers.
    pub priority: Vec<String>,
    /// Its own `blackboard`, which comes after that of its source (273F7D0-D8).
    pub board: Blackboard,
}

pub(in crate::stage) enum ModulePart {
    /// The `_buffs` of the ability on its root, which stands in for the `_traitAbility` (2FDA9AC).
    Trait(TraitPrefab),
    /// A talent beside those of the operator (2FDBF7C).
    Talent(Box<Talent>, TalentPrefab),
}

impl ModulePart {
    /// Its inner error names the first thing that no run executes.
    pub(super) fn read(h: &Hierarchy<'_>) -> Result<std::result::Result<Self, Broken>> {
        if let Some((talent, default)) = lone_talent(h)? {
            // The modes are those of the operator.
            if default >= 0 {
                let rule = "require -1 on a module part";
                return Ok(Err(("Talent._defaultModeIndex".into(), rule)));
            }
            let prefab = TalentPrefab::read(h, &talent);
            return Ok(prefab.map(|prefab| Self::Talent(Box::new(talent), prefab)));
        }
        let shown = |c: &&Component<'_>| ["Transform", EFFECTS].contains(&c.name);
        // GetComponent on the root (29FDDA0).
        let mut root = h.components.values().filter(|c| c.owner == 0);
        let ability = root.find(|c| !shown(c));
        let ability = ability.ok_or_else(|| (PASSIVE.into(), "require one"));
        Ok(ability
            .and_then(|ability| TraitPrefab::read(h, ability))
            .map(Self::Trait))
    }

    pub fn buffs(&self) -> Box<dyn Iterator<Item = &PassivePrefab> + '_> {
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
    pub passives: Vec<PassivePrefab>,
    /// Those of its ToggleablePassiveBuffAbility, which stay as long as the operator blocks anyone.
    pub blocking: Vec<PassivePrefab>,
}

impl TraitPrefab {
    /// Every buff that it names.
    pub fn buffs(&self) -> impl Iterator<Item = &PassivePrefab> {
        self.passives.iter().chain(&self.blocking)
    }

    /// `ability` is a PassiveBuffAbility, or an AbilityParallelGroup of one and a
    /// ToggleablePassiveBuffAbility.
    pub(super) fn read(
        h: &Hierarchy<'_>,
        ability: &Component<'_>,
    ) -> std::result::Result<Self, Broken> {
        let (passive, toggle) = if ability.name == PARALLEL {
            let rule = "require a PassiveBuffAbility and then a ToggleablePassiveBuffAbility";
            let [passive, toggle] = parallel(h, ability, false, [PASSIVE, TOGGLE], rule)?;
            (passive, Some(toggle))
        } else if ability.name == PASSIVE {
            (ability, None)
        } else {
            return Err((
                ability.name.into(),
                "require one PassiveBuffAbility as a trait",
            ));
        };
        let mut own = vec![ability.id, passive.id];
        own.extend(toggle.map(|toggle| toggle.id));
        let checker = toggle.map(|toggle| checker(h, toggle)).transpose()?;
        own.extend(checker);
        let mut below = h.components.values();
        let other = below.find(|c| {
            !own.contains(&c.id)
                && !["Transform", EFFECTS].contains(&c.name)
                && h.chain(c.owner).any(|node| node == ability.owner)
        });
        if let Some(other) = other {
            let rule = "require one PassiveBuffAbility with its effects as a trait";
            return Err((other.name.into(), rule));
        }
        let read = |ability: &Component<'_>| {
            let name = ability.name.rsplit('.').next().expect("a class has a name");
            let checked = awakes(h, ability.owner).and_then(|()| basic(ability));
            let checked = checked.and_then(|()| no_prefix(&ability.data));
            checked.map_err(at(&format!("{name}.")))?;
            buffs(ability, "_buffs", |d| PassivePrefab::passive(d, None))
        };
        Ok(Self {
            passives: read(passive)?,
            blocking: toggle.map(read).transpose()?.unwrap_or_default(),
        })
    }
}

/// The BlockedToggleChecker of the ToggleablePassiveBuffAbility `toggle`, by its path ID.
fn checker(h: &Hierarchy<'_>, toggle: &Component<'_>) -> std::result::Result<i64, Broken> {
    let path = at("ToggleablePassiveBuffAbility.");
    let d = &toggle.data;
    let checked = d.flags(&[("_setToggleFalseOnDetached", 0), ("_isInverseToggle", 0)]);
    let unset = ["_unmanagedBuffsWhenToggleOn", "_buffsWhenToggleOff"];
    checked.and_then(|()| d.unset(&unset)).map_err(&path)?;
    let checker = d.get("_checker").and_then(|slot| slot.target(&h.ids));
    let checker = checker.ok().flatten();
    let checker = checker.and_then(|index| h.components.get(&index));
    let checker = checker.filter(|c| c.name == CHECKER && c.owner == toggle.owner);
    let rule = "require a BlockedToggleChecker beside it";
    let checker = checker.ok_or_else(|| path(("_checker", rule)))?;
    // `_useBlockAsMin` only names the bound that an entry `cnt` of the board replaces (309C5C4).
    let d = &checker.data;
    let checked = d.flags(&[("m_Enabled", 1), ("_blockMinCnt", 1), ("_blockMaxCnt", -1)]);
    let checked = checked.and_then(|()| d.unset(&["_buffsToBlockee"]));
    checked.map_err(at("BlockedToggleChecker."))?;
    Ok(checker.id)
}

/// What every ability of a talent or a trait must have.
pub(super) fn basic(ability: &Component<'_>) -> std::result::Result<(), Problem> {
    ability.data.flags(ABILITY)?;
    ability.data.unset(&["_selector", "_overrideSignalId"])
}

/// What `read` makes of each buff in a list of `ability`.
pub(super) fn buffs(
    ability: &Component<'_>,
    field: &'static str,
    read: impl Fn(&Slot<'_, '_>) -> std::result::Result<PassivePrefab, Problem>,
) -> std::result::Result<Vec<PassivePrefab>, Broken> {
    let name = ability.name.rsplit('.').next().expect("a class has a name");
    let list = || at(&format!("{name}."))((field, "require a list"));
    let buffs = ability.data.get(field).map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    let buffs = buffs.map(|(i, d)| read(&d).map_err(at(&format!("{name}.{field}[{i}]."))));
    buffs.collect()
}

impl TalentPrefab {
    /// Every buff that it names.
    pub fn buffs(&self) -> impl Iterator<Item = &PassivePrefab> {
        let aura = self.aura.iter().flat_map(|aura| &aura.buffs);
        let active = self.active.iter().flat_map(ActivePrefab::buffs);
        let buffs = self.passives.iter().chain(&self.attached);
        buffs.chain(aura).chain(active)
    }

    /// An error names the first thing that no run executes.
    pub(super) fn read(h: &Hierarchy<'_>, talent: &Talent) -> std::result::Result<Self, Broken> {
        if talent.class != TALENT {
            return Err((talent.class.clone(), "require Talent"));
        }
        let ability = talent.ability.as_ref();
        let ability = ability.ok_or_else(|| (TALENT.into(), "require an ability beside it"))?;
        if ![PASSIVE, ATTACHMENT, AURA, GLOBAL_AURA, ACTIVE].contains(&&*ability.class) {
            let rule = "require PassiveBuffAbility, PassiveAttachmentAbility, AuraAbility, \
                        GlobalAuraAbility or ActiveBuffAbility";
            return Err((ability.class.clone(), rule));
        }
        let path = at("Talent.");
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
            return Err(path(("mode", rule)));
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
        let mut below = h.components.values();
        let other = below.find(|c| {
            ![talent.id, ability.id].contains(&c.id)
                && !["Transform", EFFECTS].contains(&c.name)
                && !parts.contains(&c.name)
                && !validator(c)
                && h.chain(c.owner).any(|node| node == talent.owner)
        });
        if let Some(other) = other {
            let rule = "require only its ability with its parts and effects beside the talent";
            return Err((other.name.into(), rule));
        }
        awakes(h, talent.owner).map_err(&path)?;
        talent.data.flags(FLAGS).map_err(&path)?;
        if ability.name == ACTIVE {
            let mut known = Vec::new();
            ActivePrefab::read(h, ability, Some(talent.id), &mut known)?;
            return Ok(Self {
                passives: Vec::new(),
                attached: Vec::new(),
                aura: None,
                active: known.pop(),
            });
        }

        let name = ability.name.rsplit('.').next().expect("a class has a name");
        let prefix = format!("{name}.");
        let path = at(&prefix);
        let d = &ability.data;
        basic(ability).map_err(&path)?;
        // The validator, if every ally passes that these options let pass, besides those of ALLIES.
        let allies = |options, unset| {
            let validator = h.components.values().find(validator);
            let rule = "require the validator of its class in this prefab";
            let missing = || path(("_targetValidator", rule));
            let validator = &validator.ok_or_else(missing)?.data;
            let data = validator.get("_targetOptions").map_err(|_| missing())?;
            let checked = data.flags(ALLIES).and_then(|()| data.flags(options));
            let checked = checked.and_then(|()| data.unset(unset));
            checked.map_err(at("TargetValidator._targetOptions."))?;
            Ok(validator)
        };
        let passive = |d: &Slot<'_, '_>| PassivePrefab::passive(d, mode);
        let (mut attached, mut aura) = (Vec::new(), None);
        let mut own = "_buffs";
        match ability.name {
            ATTACHMENT => {
                d.flags(&[("_targetFamilyMask", 15)]).map_err(&path)?;
                d.unset(&["_probKey"]).map_err(&path)?;
                allies(HEALED, &[])?;
                attached = buffs(ability, "_additiveActiveBuffs", PassivePrefab::attached)?;
            }
            AURA => {
                d.flags(AURA_ABILITY).map_err(&path)?;
                allies(OPERATORS, &["excludedBuffKeys"])?;
                range(h, ability.owner, true).map_err(&path)?;
                aura = Some(AuraPrefab {
                    tags: None,
                    buffs: buffs(ability, "_buffs", PassivePrefab::reaching)?,
                });
                own = "_passiveBuffs";
            }
            GLOBAL_AURA => {
                d.flags(GLOBAL_AURA_ABILITY).map_err(&path)?;
                let validator = allies(OPERATORS, &["excludedBuffKeys"])?;
                let tags = strings(validator, "_tags");
                aura = Some(AuraPrefab {
                    tags: Some(tags.map_err(at("FilterGroupTagTargetValidator."))?),
                    buffs: buffs(ability, "_buffs", PassivePrefab::reaching)?,
                });
                own = "_passiveBuffs";
            }
            _ => {}
        }
        Ok(Self {
            passives: buffs(ability, own, passive)?,
            attached,
            aura,
            active: None,
        })
    }
}

fn strings(d: &Slot<'_, '_>, field: &'static str) -> std::result::Result<Vec<String>, Problem> {
    let list = d.value(field).and_then(Value::as_array);
    let strings = list.and_then(|list| list.iter().map(|s| Some(s.as_str()?.into())).collect());
    strings.ok_or((field, "require a list of strings"))
}

impl PassivePrefab {
    /// Of a talent below `mode`: those come and go within a switch, where only the attack may follow,
    /// and can have a lifetime of their own.
    pub(super) fn passive(
        d: &Slot<'_, '_>,
        mode: Option<usize>,
    ) -> std::result::Result<Self, Problem> {
        let limited = mode.is_some() && d.flags(&[("lifeTimeType", 1)]).is_ok();
        let lifetime = if limited {
            Lifetime::Limited
        } else {
            Lifetime::Endless
        };
        let this = Self::read(d, lifetime, OWN)?;
        let mut changes = this.buff.modifiers.iter();
        if mode.is_some() && changes.any(|change| change.attribute != Attribute::Atk) {
            let rule = "require only ATK on a talent below the object of a mode";
            return Err(("attributes.attributeModifiers", rule));
        }
        Ok(this)
    }

    /// Without modifiers, so that none changes the HP or the attack of others in the middle of a tick.
    fn reaching(d: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        let this = Self::read(d, Lifetime::Endless, STOPPED)?;
        if !this.buff.modifiers.is_empty() {
            let rule = "require none on an aura";
            return Err(("attributes.attributeModifiers", rule));
        }
        Ok(this)
    }

    /// Without modifiers, so that none changes the HP of a target whose heal is still to come.
    fn attached(d: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        let this = Self::read(d, Lifetime::Limited, &[])?;
        d.flags(&[("disableOverride", 0)])?;
        if !this.buff.modifiers.is_empty() {
            return Err(("attributes.attributeModifiers", "require none"));
        }
        Ok(this)
    }

    /// Of an ability of `_commonAbilities` that is cast. One without a lifetime never acts, so nothing
    /// that it changes would count.
    pub(super) fn given(d: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        let instant = d.flags(&[("lifeTimeType", 0)]).is_ok();
        let lifetime = if instant {
            Lifetime::Instant
        } else {
            Lifetime::Endless
        };
        let this = Self::read(d, lifetime, OWN)?;
        let BuffData {
            modifiers, flags, ..
        } = &this.buff;
        if instant && !(modifiers.is_empty() && flags.is_empty()) {
            let rule = "require neither flags nor modifiers on a buff without a lifetime";
            return Err(("attributes", rule));
        }
        Ok(this)
    }

    fn read(
        d: &Slot<'_, '_>,
        lifetime: Lifetime,
        known: &[Known],
    ) -> std::result::Result<Self, Problem> {
        let flags = [
            ("lifeTimeType", lifetime as i32),
            ("overrideOnEventPriority", 0),
        ];
        let buff = BuffData::read(d, &flags, known)?;
        let board = own_board(d)?;
        // Without a key it is `duration` (2743928).
        let duration = d.value("durationKey").and_then(Value::as_str);
        if !matches!(duration, Some("" | "duration")) {
            return Err(("durationKey", "require none or duration"));
        }
        let flag = |field| d.flag(field).map_err(|_| (field, "require a flag"));
        let grouped = flag("disableOverride")? == 0;
        let addressed = flag("stripBlackboardParamsWithBuffKey")? != 0;
        if addressed && !board.entries().is_empty() {
            let rule = "require none with stripBlackboardParamsWithBuffKey";
            return Err(("blackboard", rule));
        }
        let named = d.value("overrideKey").and_then(Value::as_str);
        let named = named.ok_or(("overrideKey", "require a string"))?;
        let named = (!named.is_empty()).then(|| named.to_owned());
        if named.is_some() {
            // Its card would come behind that (273FD14, 273FD8C).
            d.flags(&[("independentCharacterSource", 0), ("disableOverride", 0)])?;
        }
        let priority = d.value("priority").and_then(Value::as_i64);
        let priority = priority.and_then(|n| i32::try_from(n).ok());
        let priority = priority.filter(|&n| n >= -1);
        let priority = priority.ok_or(("priority", "require -1 or a nonnegative integer"))?;
        let template = d.value("templateKey").and_then(Value::as_str);
        let template = template.ok_or(("templateKey", "require a string"))?;
        Ok(Self {
            buff,
            template: template.into(),
            lifetime,
            addressed,
            grouped,
            named,
            fixed: (priority >= 0).then_some(priority),
            priority: strings(d, PRIORITY)?,
            board,
        })
    }
}

/// The `blackboard` of a buff. An entry with a `valueStr` is that string.
fn own_board(d: &Slot<'_, '_>) -> std::result::Result<Blackboard, Problem> {
    let broken = ("blackboard", "require a list of numbers and strings");
    let mut board = Blackboard::default();
    let entries = d.get("blackboard").map_err(|_| broken)?;
    for entry in entries.elements().map_err(|_| broken)? {
        let text = |name| entry.value(name).and_then(Value::as_str).ok_or(broken);
        let number = f32::from_bits(entry.bits("value").map_err(|_| broken)?);
        let (key, string) = (text("key")?, text("valueStr")?);
        let value = match string {
            "" if number.is_finite() => BlackboardValue::Number(number),
            string if number == 0. => BlackboardValue::String(string.into()),
            _ => return Err(broken),
        };
        if key.is_empty() || !key.is_ascii() || board.get(key).is_some() {
            return Err(("blackboard", "require distinct ASCII keys"));
        }
        board.put(key.into(), value);
    }
    Ok(board)
}
