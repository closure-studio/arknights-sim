//! Reads what the data say about a target.
use crate::engine::{Flag, OptionsData};
use crate::entity::{COMBOS, FLAGS, Spared};
use crate::read::Rule::Data;
use crate::read::{Fields, Result};

pub(in crate::parts) const SIDES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("ALLY", 1),
    ("ENEMY", 2),
    ("BOTH_ALLY_AND_ENEMY", 3),
    ("NEUTRAL", 4),
    ("ALL", 7),
];
pub(in crate::parts) const MOTIONS: &[(&str, i32)] =
    &[("NONE", 0), ("WALK_ONLY", 1), ("FLY_ONLY", 2), ("ALL", 3)];
pub(super) const CATEGORIES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("DEFAULT", 1),
    ("TRAP_OR_ITEM", 2),
    ("OBSTACLE", 4),
];
pub(super) const PURPOSES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("DAMAGE", 1),
    ("HEAL", 2),
    ("EP_DAMAGE", 4),
    ("EP_HEAL", 8),
];
pub(super) const UNIT_TYPES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("CHARACTER", 1),
    ("ENEMY", 2),
    ("TOKEN", 4),
    ("ALL", 7),
];
pub(crate) const BUILDABLE: &[(&str, i32)] =
    &[("NONE", 0), ("MELEE", 1), ("RANGED", 2), ("ALL", 3)];
pub(crate) const RARITIES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("TIER_1", 1),
    ("TIER_2", 2),
    ("TIER_3", 4),
    ("TIER_4", 8),
    ("TIER_5", 16),
    ("TIER_6", 32),
    ("ALL", 63),
];
pub(crate) const PROFESSIONS: &[(&str, i32)] = &[
    ("NONE", 0),
    ("WARRIOR", 1),
    ("SNIPER", 2),
    ("TANK", 4),
    ("MEDIC", 8),
    ("SUPPORT", 16),
    ("CASTER", 32),
    ("SPECIAL", 64),
    ("TOKEN", 128),
    ("TRAP", 256),
    ("PIONEER", 512),
];
/// An AbnormalFlag, or none for E_NUM.
pub(super) fn flag(fields: &mut dyn Fields, name: &'static str) -> Result<Option<Flag>> {
    let names = FLAGS.iter().map(|row| (row.name, row.flag as i32));
    let names: Vec<_> = names.chain([("E_NUM", FLAGS.len() as i32)]).collect();
    let number = fields.member(name, &names, Data("require an AbnormalFlag"))?;
    Ok(FLAGS.get(number as usize).map(|row| row.flag))
}

pub(in crate::parts) fn abnormal_flags(f: &mut dyn Fields) -> Result<Vec<Flag>> {
    let names = FLAGS.each_ref().map(|row| (row.name, row.flag as i32));
    let values = f.members("_abnormalFlags", &names, Data("require abnormal flags"))?;
    Ok(values.into_iter().map(|i| FLAGS[i as usize].flag).collect())
}

/// The flag `name`, if `switch` turns it on.
pub(super) fn switched_flag(
    fields: &mut dyn Fields,
    switch: &'static str,
    name: &'static str,
) -> Result<Option<Flag>> {
    let (on, flag) = (fields.truth(switch), flag(fields, name));
    let (on, flag) = (on?, flag?);
    if on && flag.is_none() {
        return Err(fields.reject(name, Data("require a flag")));
    }
    Ok(flag.filter(|_| on))
}

/// What the flag `flag_name` and the combination `combo_name` spare.
pub(super) fn spared(
    fields: &mut dyn Fields,
    flag_name: &'static str,
    combo_name: &'static str,
) -> Result<Spared> {
    let flag = flag(fields, flag_name);
    let names = COMBOS.iter().zip(0..).map(|(row, number)| (row.0, number));
    let none = COMBOS.len() as i32;
    let names: Vec<_> = names.chain([("E_NUM", none)]).collect();
    let combo = fields.member(combo_name, &names, Data("require an AbnormalCombo"))?;
    let combos = if combo < none { 1 << combo } else { 0 };
    Ok(Spared {
        flag: flag?,
        combos,
    })
}

pub(super) fn motion(fields: &mut dyn Fields, name: &'static str) -> Result<(bool, bool)> {
    let motion = fields.mask(name, MOTIONS)?;
    Ok((motion & 1 != 0, motion & 2 != 0))
}

/// Every serialized field of TargetOptions.
pub(crate) fn target_options(f: &mut dyn Fields) -> Result<OptionsData> {
    let (side, any_side) = (f.mask("targetSide", SIDES), f.truth("ignoreTargetSide"));
    let motion = motion(f, "targetMotion");
    let category = f.mask("targetCategory", CATEGORIES);
    let advanced = f.truth("enableAdvancedOptions");
    let excluded_buffs = f.words("excludedBuffKeys");
    let checks_type = f.truth("checkUnitType");
    let types = f.mask("unitTypeMask", UNIT_TYPES);
    let ignore_target_free = f.truth("ignoreTargetFree");
    let only_some = f.truth("onlyIgnoreSomeOfTargetFreeCase");
    let spared = spared(f, "abnormalFlag", "abnormalCombo");
    let ignore_motion = f.truth("ignoreMotionMode");
    let ignore_ally_free = f.truth("ignoreAllyTargetFree");
    let ignore_heal_free = f.truth("ignoreHealFree");
    let excluded_flag = switched_flag(f, "excludeSomeAbnormalFlags", "excludeAbnormalFlag");
    let contained_flag = switched_flag(f, "containSomeAbnormalFlags", "containAbnormalFlag");
    let professions = f.mask("professionMask", PROFESSIONS);
    let purpose = f.mask("purposeMask", PURPOSES);
    let types = types?;
    Ok(OptionsData {
        side: side? as u8,
        any_side: any_side?,
        motion: motion?,
        category: category?,
        advanced: advanced?,
        excluded_buffs: excluded_buffs?,
        unit_types: checks_type?.then_some(types),
        ignore_target_free: ignore_target_free?,
        only_some: only_some?,
        spared: spared?,
        ignore_motion: ignore_motion?,
        ignore_ally_free: ignore_ally_free?,
        ignore_heal_free: ignore_heal_free?,
        excluded_flag: excluded_flag?,
        contained_flag: contained_flag?,
        professions: professions?,
        purpose: purpose? as u8,
    })
}

/// Those that an AdvancedSelector gives to TargetOptions.AdvancedOptions (2B15048), for an ability with this
/// `purpose`. It has no keys of buffs and no flag that a target needs.
pub(crate) fn selector_options(f: &mut dyn Fields, purpose: u8) -> Result<OptionsData> {
    let side = f.mask("_targetSide", SIDES);
    let motion = motion(f, "_targetMotion");
    let category = f.mask("_targetCategory", CATEGORIES);
    let checks_type = f.truth("_checkUnitType");
    let types = f.mask("_unitTypeMask", UNIT_TYPES);
    let ignore_target_free = f.truth("_ignoreTargetFree");
    let only_some = f.truth("_onlyIgnoreSomeOfTargetFreeCase");
    let spared = spared(f, "_abnormalFlag", "_abnormalCombo");
    let ignore_motion = f.truth("_ignoreMotionMode");
    let ignore_ally_free = f.truth("_ignoreAllyTargetFree");
    let ignore_heal_free = f.truth("_ignoreHealFree");
    let excluded_flag = switched_flag(f, "_excludeSomeAbnormalFlags", "_excludeAbnormalFlag");
    let asks = f.truth("_needProfessionMask");
    let professions = f.mask("_professionMask", PROFESSIONS);
    let (types, professions) = (types?, professions?);
    Ok(OptionsData {
        side: side? as u8,
        any_side: false,
        motion: motion?,
        category: category?,
        advanced: true,
        excluded_buffs: Vec::new(),
        unit_types: checks_type?.then_some(types),
        ignore_target_free: ignore_target_free?,
        only_some: only_some?,
        spared: spared?,
        ignore_motion: ignore_motion?,
        ignore_ally_free: ignore_ally_free?,
        ignore_heal_free: ignore_heal_free?,
        excluded_flag: excluded_flag?,
        contained_flag: None,
        professions: if asks? { professions } else { 0 },
        purpose,
    })
}
