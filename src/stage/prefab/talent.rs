use super::combat::{Problem, awakes};
use super::search::range;
use super::skill::{Broken, BuffData, EFFECTS, at, no_prefix};
use super::*;

const TALENT: &str = "Torappu.Battle.Talent";
pub(super) const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const ATTACHMENT: &str = "Torappu.Battle.Abilities.PassiveAttachmentAbility";
const AURA: &str = "Torappu.Battle.Abilities.AuraAbility";
const VALIDATOR: &str = "Torappu.Battle.TargetValidator";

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
    ("_removeBuffWhenAbilityDetached", 1),
    ("_onlyAddBuffOnceForEachTarget", 0),
    ("_ignoreOwnerFakeDeath", 0),
];

/// The options of a validator that takes allies on the ground and in the air (2B18F14, 2B25538).
const ALLIES: &[(&str, i32)] = &[("targetSide", 1), ("targetMotion", 3)];
/// Those of an attachment, for whom a heal can reach. Without the advanced ones it reads no others
/// (2B255AC).
const HEALED: &[(&str, i32)] = &[("targetCategory", 3), ("enableAdvancedOptions", 0)];
/// Those of an aura, for every operator. Not listed are the values that native reads only under a
/// flag listed here.
const OPERATORS: &[(&str, i32)] = &[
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
    /// The `_buffs` of its AuraAbility, in order.
    pub aura: Option<Vec<PassivePrefab>>,
}

/// A BuffData of a talent.
pub(in crate::stage) struct PassivePrefab {
    pub buff: BuffData,
    /// Its `templateKey`.
    pub template: String,
    /// Seconds if the board has no `duration`; not read for one without end.
    pub lifetime: f32,
    /// `stripBlackboardParamsWithBuffKey`: it receives only the entries addressed to its key.
    pub addressed: bool,
    /// `disableOverride` 0.
    pub grouped: bool,
}

/// The buffs of a module part, or the first thing in it that no run executes.
pub(in crate::stage) type ModulePart = std::result::Result<Vec<PassivePrefab>, Broken>;

/// The ability on the root of a module part, which stands in for the `_traitAbility` (2FDA9AC).
pub(super) fn module_part(h: &Hierarchy<'_>) -> ModulePart {
    let shown = |c: &&Component<'_>| ["Transform", EFFECTS].contains(&c.name);
    let ability = h.components.values().find(|c| !shown(c));
    trait_buffs(h, ability.ok_or((PASSIVE.into(), "require one"))?)
}

/// The `_buffs` of the ability that is the trait of an operator.
pub(super) fn trait_buffs(h: &Hierarchy<'_>, ability: &Component<'_>) -> ModulePart {
    let mut below = h.components.values();
    let other = below.find(|c| {
        let own = c.id == ability.id && c.name == PASSIVE;
        !own && !["Transform", EFFECTS].contains(&c.name)
            && h.chain(c.owner).any(|node| node == ability.owner)
    });
    if let Some(other) = other {
        let rule = "require one PassiveBuffAbility with its effects as a trait";
        return Err((other.name.into(), rule));
    }
    let checked = awakes(h, ability.owner).and_then(|()| basic(ability));
    let checked = checked.and_then(|()| no_prefix(&ability.data));
    checked.map_err(at("PassiveBuffAbility."))?;
    buffs(ability, "_buffs", |d| PassivePrefab::passive(d, None))
}

/// What every ability of a talent or a trait must have.
pub(super) fn basic(ability: &Component<'_>) -> std::result::Result<(), Problem> {
    ability.data.flags(ABILITY)?;
    ability.data.unset(&["_selector", "_overrideSignalId"])
}

/// What `read` makes of each buff in a list of `ability`.
fn buffs(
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
    /// An error names the first thing that no run executes.
    pub(super) fn read(h: &Hierarchy<'_>, talent: &Talent) -> std::result::Result<Self, Broken> {
        if talent.class != TALENT {
            return Err((talent.class.clone(), "require Talent"));
        }
        let ability = talent.ability.as_ref();
        let ability = ability.ok_or_else(|| (TALENT.into(), "require an ability beside it"))?;
        if ![PASSIVE, ATTACHMENT, AURA].contains(&&*ability.class) {
            let rule = "require PassiveBuffAbility, PassiveAttachmentAbility or AuraAbility";
            return Err((ability.class.clone(), rule));
        }
        let path = at("Talent.");
        let mode = talent.mode;
        let rule = match (&*ability.class, mode) {
            (ATTACHMENT, Some(_)) => Some("require an attachment outside the objects of the modes"),
            (AURA, None) => Some("require an aura below the object of a mode"),
            _ => None,
        };
        if let Some(rule) = rule {
            return Err(path(("mode", rule)));
        }
        let component = |id: i64| &h.components[&h.ids[&id]];
        let (talent, ability) = (component(talent.path_id), component(ability.path_id));
        let used = ability.data.get("_targetValidator");
        let used = used.and_then(|d| d.pointer()).ok();
        let validator = |c: &&Component<'_>| c.name == VALIDATOR && used == Some((0, c.id));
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

        let name = ability.name.rsplit('.').next().expect("a class has a name");
        let prefix = format!("{name}.");
        let path = at(&prefix);
        let d = &ability.data;
        basic(ability).map_err(&path)?;
        // Whether every ally passes that these options let pass, besides those of ALLIES.
        let allies = |options, unset| {
            let validator = h.components.values().find(validator);
            let rule = "require a TargetValidator of this prefab";
            let missing = || path(("_targetValidator", rule));
            let data = &validator.ok_or_else(missing)?.data;
            let data = data.get("_targetOptions").map_err(|_| missing())?;
            let checked = data.flags(ALLIES).and_then(|()| data.flags(options));
            let checked = checked.and_then(|()| data.unset(unset));
            checked.map_err(at("TargetValidator._targetOptions."))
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
                aura = Some(buffs(ability, "_buffs", passive)?);
                own = "_passiveBuffs";
            }
            _ => {}
        }
        Ok(Self {
            passives: buffs(ability, own, passive)?,
            attached,
            aura,
        })
    }
}

impl PassivePrefab {
    /// Of a talent below `mode`: those come and go within a switch, where no attribute may follow.
    pub(super) fn passive(
        d: &Slot<'_, '_>,
        mode: Option<usize>,
    ) -> std::result::Result<Self, Problem> {
        let this = Self::read(d, 2)?;
        if mode.is_some() && !this.buff.modifiers.is_empty() {
            let rule = "require none on a talent below the object of a mode";
            return Err(("attributes.attributeModifiers", rule));
        }
        Ok(this)
    }

    /// Without modifiers, so that none changes the HP of a target whose heal is still to come.
    fn attached(d: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        let this = Self::read(d, 1)?;
        d.flags(&[("disableOverride", 0)])?;
        if !this.buff.modifiers.is_empty() {
            return Err(("attributes.attributeModifiers", "require none"));
        }
        Ok(this)
    }

    fn read(d: &Slot<'_, '_>, lifetime_type: i32) -> std::result::Result<Self, Problem> {
        let flags = [
            ("lifeTimeType", lifetime_type),
            ("overrideOnEventPriority", 0),
        ];
        let buff = BuffData::read(d, &flags, &[])?;
        d.unset(&["blackboard", "durationKey"])?;
        let flag = |field| d.flag(field).map_err(|_| (field, "require a flag"));
        let grouped = flag("disableOverride")? == 0;
        let addressed = flag("stripBlackboardParamsWithBuffKey")? != 0;
        let lifetime = d.bits("lifeTime");
        let lifetime = lifetime.map_err(|_| ("lifeTime", "require a number"))?;
        let template = d.value("templateKey").and_then(Value::as_str);
        let template = template.ok_or(("templateKey", "require a string"))?;
        Ok(Self {
            buff,
            template: template.into(),
            lifetime: f32::from_bits(lifetime),
            addressed,
            grouped,
        })
    }
}
