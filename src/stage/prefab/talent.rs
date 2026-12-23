use super::combat::awakes;
use super::skill::{Broken, BuffData, EFFECTS, at};
use super::*;

const TALENT: &str = "Torappu.Battle.Talent";
const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";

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
const ABILITY: &[(&str, i32)] = &[
    ("_interruptAbilityOnDetach", 0),
    ("_ignoreIfOwnerDead", 0),
    ("_forceAsDmgOrHealAbility", 0),
];

/// What a talent does to an operator that has it, besides feeding the slots of its modes.
pub(in crate::stage) struct TalentPrefab {
    /// `_defaultModeIndex`, which counts only for a mode that the unit has (2B6C990).
    pub default_mode: Option<usize>,
    /// The `_buffs` of its PassiveBuffAbility, in order.
    pub passives: Vec<PassivePrefab>,
}

/// A BuffData that stays until its operator leaves.
pub(in crate::stage) struct PassivePrefab {
    pub buff: BuffData,
    /// Its `templateKey`.
    pub template: String,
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
        if ability.class != PASSIVE {
            return Err((ability.class.clone(), "require PassiveBuffAbility"));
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
        let mut below = h.components.values();
        let other = below.find(|c| {
            ![talent.id, ability.id].contains(&c.id)
                && !["Transform", EFFECTS].contains(&c.name)
                && h.chain(c.owner).any(|node| node == talent.owner)
        });
        if let Some(other) = other {
            let rule = "require only a PassiveBuffAbility and its effects beside the talent";
            return Err((other.name.into(), rule));
        }
        awakes(h, talent.owner).map_err(&path)?;
        talent.data.flags(FLAGS).map_err(&path)?;
        let index = talent.data.value("_defaultModeIndex");
        let index = index.and_then(Value::as_i64);
        let index = index.ok_or_else(|| path(("_defaultModeIndex", "require an integer")))?;

        let path = at("PassiveBuffAbility.");
        let d = &ability.data;
        d.flags(ABILITY).map_err(&path)?;
        d.unset(&["_selector", "_overrideSignalId"])
            .map_err(&path)?;
        let list = || path(("_buffs", "require a list"));
        let buffs = d.get("_buffs").map_err(|_| list())?;
        let buffs = buffs.elements().map_err(|_| list())?.enumerate();
        let passives = buffs.map(|(i, d)| {
            PassivePrefab::read(&d).map_err(at(&format!("PassiveBuffAbility._buffs[{i}].")))
        });
        Ok(Self {
            default_mode: usize::try_from(index).ok().filter(|&mode| mode < modes),
            passives: passives.collect::<std::result::Result<_, _>>()?,
        })
    }
}

impl PassivePrefab {
    /// `disableOverride` decides only between buffs with one key, which no operator may have.
    fn read(d: &Slot<'_, '_>) -> std::result::Result<Self, super::combat::Problem> {
        let fields = [("lifeTimeType", 2), ("overrideOnEventPriority", 0)];
        let buff = BuffData::read(d, &fields, &[])?;
        d.unset(&["blackboard", "durationKey"])?;
        let template = d.value("templateKey").and_then(Value::as_str);
        let template = template.ok_or(("templateKey", "require a string"))?;
        Ok(Self {
            buff,
            template: template.into(),
        })
    }
}
