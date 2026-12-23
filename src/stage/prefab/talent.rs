use super::combat::{Problem, awakes};
use super::skill::{Broken, BuffData, EFFECTS, at};
use super::*;

const TALENT: &str = "Torappu.Battle.Talent";
pub(super) const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
const ATTACHMENT: &str = "Torappu.Battle.Abilities.PassiveAttachmentAbility";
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

/// The options of the validator of an attachment: every ally that a heal can reach. Without the
/// advanced ones it reads no others (2B18F14, 2B255AC).
const ALLIES: &[(&str, i32)] = &[
    ("targetSide", 1),
    ("targetMotion", 3),
    ("targetCategory", 3),
    ("enableAdvancedOptions", 0),
];

/// What a talent does to an operator that has it, besides feeding the slots of its modes.
pub(in crate::stage) struct TalentPrefab {
    /// `_defaultModeIndex`, which counts only for a mode that the unit has (2B6C990).
    pub default_mode: Option<usize>,
    /// The `_buffs` of its PassiveBuffAbility, in order. They stay until the operator leaves.
    pub passives: Vec<PassivePrefab>,
    /// The `_additiveActiveBuffs` of a PassiveAttachmentAbility, in order, which every heal of the
    /// operator puts on its target. Each has a lifetime.
    pub attached: Vec<PassivePrefab>,
}

/// A BuffData of a talent.
pub(in crate::stage) struct PassivePrefab {
    pub buff: BuffData,
    /// Its `templateKey`.
    pub template: String,
    /// Seconds if the board has no `duration`; not read for one without end.
    pub lifetime: f32,
    /// `disableOverride` 0.
    pub grouped: bool,
}

impl TalentPrefab {
    /// `modes` is how many the unit has. An error names the first thing that no run executes.
    pub(super) fn read(
        h: &Hierarchy<'_>,
        talent: &Talent,
        modes: usize,
    ) -> std::result::Result<Self, Broken> {
        if talent.class != TALENT {
            return Err((talent.class.clone(), "require Talent"));
        }
        let ability = talent.ability.as_ref();
        let ability = ability.ok_or_else(|| (TALENT.into(), "require an ability beside it"))?;
        if ![PASSIVE, ATTACHMENT].contains(&&*ability.class) {
            let rule = "require PassiveBuffAbility or PassiveAttachmentAbility";
            return Err((ability.class.clone(), rule));
        }
        let path = at("Talent.");
        if talent.mode.is_some() {
            return Err(path((
                "mode",
                "require it outside the objects of the modes",
            )));
        }
        let component = |id: i64| &h.components[&h.ids[&id]];
        let (talent, ability) = (component(talent.path_id), component(ability.path_id));
        let attaches = ability.name == ATTACHMENT;
        let validator = |c: &&Component<'_>| {
            let used = ability.data.get("_targetValidator");
            attaches
                && c.name == VALIDATOR
                && used.is_ok_and(|v| v.pointer().ok() == Some((0, c.id)))
        };
        let mut below = h.components.values();
        let other = below.find(|c| {
            ![talent.id, ability.id].contains(&c.id)
                && !["Transform", EFFECTS].contains(&c.name)
                && !validator(c)
                && h.chain(c.owner).any(|node| node == talent.owner)
        });
        if let Some(other) = other {
            let rule =
                "require only its ability, that one's validator and effects beside the talent";
            return Err((other.name.into(), rule));
        }
        awakes(h, talent.owner).map_err(&path)?;
        talent.data.flags(FLAGS).map_err(&path)?;
        let index = talent.data.value("_defaultModeIndex");
        let index = index.and_then(Value::as_i64);
        let index = index.ok_or_else(|| path(("_defaultModeIndex", "require an integer")))?;

        let name = ability.name.rsplit('.').next().expect("a class has a name");
        let prefix = format!("{name}.");
        let path = at(&prefix);
        let d = &ability.data;
        d.flags(ABILITY).map_err(&path)?;
        d.unset(&["_selector", "_overrideSignalId"])
            .map_err(&path)?;
        let list = |field, read: fn(&Slot<'_, '_>) -> std::result::Result<_, Problem>| {
            let list = || path((field, "require a list"));
            let buffs = d.get(field).map_err(|_| list())?;
            let buffs = buffs.elements().map_err(|_| list())?.enumerate();
            let buffs = buffs.map(|(i, d)| read(&d).map_err(at(&format!("{name}.{field}[{i}]."))));
            buffs.collect::<std::result::Result<Vec<_>, _>>()
        };
        let mut attached = Vec::new();
        if attaches {
            d.flags(&[("_targetFamilyMask", 15)]).map_err(&path)?;
            d.unset(&["_probKey"]).map_err(&path)?;
            let validator = h.components.values().find(validator);
            let rule = "require a TargetValidator of the talent";
            let validator = validator.ok_or_else(|| path(("_targetValidator", rule)))?;
            let options = validator.data.get("_targetOptions");
            let options = options.map_err(|_| path(("_targetValidator", rule)))?;
            let path = at("TargetValidator._targetOptions.");
            options.flags(ALLIES).map_err(path)?;
            attached = list("_additiveActiveBuffs", PassivePrefab::attached)?;
        }
        Ok(Self {
            default_mode: usize::try_from(index).ok().filter(|&mode| mode < modes),
            passives: list("_buffs", PassivePrefab::passive)?,
            attached,
        })
    }
}

impl PassivePrefab {
    pub(super) fn passive(d: &Slot<'_, '_>) -> std::result::Result<Self, Problem> {
        Self::read(d, 2)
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
        let grouped = d.flag("disableOverride");
        let grouped = grouped.map_err(|_| ("disableOverride", "require a flag"))? == 0;
        let lifetime = d.bits("lifeTime");
        let lifetime = lifetime.map_err(|_| ("lifeTime", "require a number"))?;
        let template = d.value("templateKey").and_then(Value::as_str);
        let template = template.ok_or(("templateKey", "require a string"))?;
        Ok(Self {
            buff,
            template: template.into(),
            lifetime: f32::from_bits(lifetime),
            grouped,
        })
    }
}
