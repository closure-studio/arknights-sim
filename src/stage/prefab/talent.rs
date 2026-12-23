use super::combat::{Problem, awakes};
use super::search::range;
use super::skill::{Broken, BuffData, EFFECTS, at};
use super::*;

const TALENT: &str = "Torappu.Battle.Talent";
const PASSIVE: &str = "Torappu.Battle.Abilities.PassiveBuffAbility";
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
const ABILITY: &[(&str, i32)] = &[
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
/// It enters every operator beside its own (2B18F14, 2B25538). Not listed are the values that
/// native reads only under a flag listed here.
const ALLIES: &[(&str, i32)] = &[
    ("targetSide", 1),
    ("targetMotion", 3),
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
    /// `_defaultModeIndex`, which counts only for a mode that the unit has (2B6C990).
    pub default_mode: Option<usize>,
    /// The `_buffs` of its PassiveBuffAbility or the `_passiveBuffs` of its AuraAbility, in order.
    pub passives: Vec<PassivePrefab>,
    /// The `_buffs` of its AuraAbility.
    pub aura: Option<Vec<PassivePrefab>>,
}

/// A BuffData that stays until its talent leaves.
pub(in crate::stage) struct PassivePrefab {
    pub buff: BuffData,
    /// Its `templateKey`.
    pub template: String,
    /// `stripBlackboardParamsWithBuffKey`: it receives only the entries addressed to its key.
    pub addressed: bool,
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
        let aura = ability.class == AURA;
        if !aura && ability.class != PASSIVE {
            let rule = "require PassiveBuffAbility or AuraAbility";
            return Err((ability.class.clone(), rule));
        }
        let path = at("Talent.");
        let mode = talent.mode;
        if aura && mode.is_none() {
            return Err(path(("mode", "require an aura below the object of a mode")));
        }
        let parts: &[&str] = if aura {
            &["Rigidbody2D", "Torappu.Battle.AutoLoadBoxRange", VALIDATOR]
        } else {
            &[]
        };
        let component = |id: i64| &h.components[&h.ids[&id]];
        let (talent, ability) = (component(talent.path_id), component(ability.path_id));
        let mut below = h.components.values();
        let other = below.find(|c| {
            ![talent.id, ability.id].contains(&c.id)
                && !["Transform", EFFECTS].contains(&c.name)
                && !parts.contains(&c.name)
                && h.chain(c.owner).any(|node| node == talent.owner)
        });
        if let Some(other) = other {
            let rule = "require only the parts and effects of its ability beside the talent";
            return Err((other.name.into(), rule));
        }
        awakes(h, talent.owner).map_err(&path)?;
        talent.data.flags(FLAGS).map_err(&path)?;
        let index = talent.data.value("_defaultModeIndex");
        let index = index.and_then(Value::as_i64);
        let index = index.ok_or_else(|| path(("_defaultModeIndex", "require an integer")))?;

        let name = if aura {
            "AuraAbility."
        } else {
            "PassiveBuffAbility."
        };
        let path = at(name);
        let d = &ability.data;
        d.flags(ABILITY).map_err(&path)?;
        d.unset(&["_selector", "_overrideSignalId"])
            .map_err(&path)?;
        let buffs = |field: &'static str| {
            let list = || path((field, "require a list"));
            let buffs = d.get(field).map_err(|_| list())?;
            let buffs = buffs.elements().map_err(|_| list())?.enumerate();
            let buffs = buffs.map(|(i, d)| {
                let buff = PassivePrefab::read(&d, mode);
                buff.map_err(at(&format!("{name}{field}[{i}].")))
            });
            buffs.collect::<std::result::Result<Vec<_>, _>>()
        };
        let (passives, aura) = if aura {
            d.flags(AURA_ABILITY).map_err(&path)?;
            allies(h, ability).map_err(at("AuraAbility._targetValidator."))?;
            range(h, ability.owner, true).map_err(&path)?;
            (buffs("_passiveBuffs")?, Some(buffs("_buffs")?))
        } else {
            (buffs("_buffs")?, None)
        };
        Ok(Self {
            default_mode: usize::try_from(index).ok().filter(|&mode| mode < modes),
            passives,
            aura,
        })
    }
}

/// Whether the validator of `aura` lets every living operator beside its own pass.
fn allies(h: &Hierarchy<'_>, aura: &Component<'_>) -> std::result::Result<(), Problem> {
    let missing = ("class", "require a TargetValidator of this prefab");
    let id = aura.data.get("_targetValidator").and_then(|d| d.pointer());
    let (_, id) = id.map_err(|_| missing)?;
    let validator = h.ids.get(&id).and_then(|index| h.components.get(index));
    let validator = validator.filter(|c| c.name == VALIDATOR).ok_or(missing)?;
    let options = validator.data.get("_targetOptions");
    let options = options.map_err(|_| ("_targetOptions", "require target options"))?;
    options.flags(ALLIES)?;
    options.unset(&["excludedBuffKeys"])
}

impl PassivePrefab {
    /// `disableOverride` decides only between buffs with one key, which no operator may have. The
    /// buffs of a talent below a mode come and go within a switch, where no attribute may follow.
    fn read(d: &Slot<'_, '_>, mode: Option<usize>) -> std::result::Result<Self, Problem> {
        let buff = BuffData::read(d, &[("lifeTimeType", 2), ("overrideOnEventPriority", 0)])?;
        if mode.is_some() && !buff.modifiers.is_empty() {
            let rule = "require none on a talent below the object of a mode";
            return Err(("attributes.attributeModifiers", rule));
        }
        d.unset(&["blackboard"])?;
        let template = d.value("templateKey").and_then(Value::as_str);
        let template = template.ok_or(("templateKey", "require a string"))?;
        let addressed = "stripBlackboardParamsWithBuffKey";
        let flag = d.flag(addressed);
        Ok(Self {
            buff,
            template: template.into(),
            addressed: flag.map_err(|_| (addressed, "require a flag"))? != 0,
        })
    }
}
