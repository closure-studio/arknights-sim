//! A preview of the selected level. A battle constructs the actual component from its prefab.
use super::parameters::{SkillParameters, SkillType};
use super::prefab::PrefabData;
use crate::engine::{Blackboard, Fp};
use crate::entity::{BuffData, Recovery};
use crate::parts::buff::{Request, check, number};
use crate::read::Rule::Data;
use crate::read::{Faults, Result};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct SkillConfig {
    pub sp: SpConfig,
    pub cast: SkillCast,
}

/// The selected level's nominal cost, initial amount and increment. The complete mask and charges
/// are on SkillParameters.sp, not reconstructed from this preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpConfig {
    pub cost: i32,
    pub initial: i32,
    pub source: SpSource,
    pub increment: Fp,
    pub recovers_during_effect: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpSource {
    Time = 1,
    Attack = 2,
    Hit = 4,
    Never = 8,
    Combined = 16,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkillCast {
    Buff(BuffCast),
    Attack {
        prefab: String,
        scale: Fp,
        range_id: Option<String>,
    },
    Component {
        prefab: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BuffCast {
    pub automatic: bool,
    pub enters_state: bool,
    pub buff: Arc<BuffData>,
}

pub(super) type Resolve<'a> = &'a dyn Fn(&Request) -> Result<Arc<BuffData>>;

pub(super) struct ResolvedSkill<'a> {
    pub prefab: &'a super::prefab::SkillPrefab,
    pub recovery: Recovery,
    pub buffs: Vec<Arc<BuffData>>,
}

impl<'a> ResolvedSkill<'a> {
    pub(super) fn read(
        f: &Faults<'_>,
        log: &crate::read::Log,
        prefabs: &'a PrefabData,
        s: &SkillParameters,
        data: Resolve<'_>,
    ) -> Result<Option<(Self, SkillConfig)>> {
        let board = &s.board.blackboard;
        // 2B6C7DC skips the component, but 2B5F088 still passes spData to Entity.Init.
        let Some(key) = s.prefab_key.as_deref().filter(|key| !key.is_empty()) else {
            let sp = recovery(f, s, board, false)?;
            f.check(
                sp.max_sp() == 0,
                "spData.spCost",
                Data("require zero SP capacity without a skill component"),
            );
            return Ok(None);
        };
        let path = format!("prefab {key}");
        let prefab = prefabs
            .skill(log, key)
            .ok_or_else(|| f.reject(&path, Data("require this skill prefab")))?;
        let part = prefab
            .part
            .as_ref()
            .map_err(|why| f.below(&format!("{path} ")).reject_all(why))?;
        let recovery = recovery(f, s, board, part.fields.recover)?;
        let source = match recovery.kinds {
            1 => SpSource::Time,
            2 => SpSource::Attack,
            4 => SpSource::Hit,
            8 => SpSource::Never,
            _ => SpSource::Combined,
        };
        let sp = SpConfig {
            cost: recovery.cost,
            initial: recovery.initial,
            source,
            increment: Fp::from_float(s.sp.increment),
            recovers_during_effect: recovery.recovers_during_effect,
        };
        let mut buffs = Vec::new();
        for req in &part.requests {
            let buff = data(req)?;
            check(f, &buff, &buff.join(board))?;
            buffs.push(buff);
        }
        let cast = if let Some(scale) = part.scale {
            let v = number(f, board, scale, 1.)?;
            f.check(
                v >= Fp::from(0),
                &format!("blackboard[{scale}]"),
                Data("require a nonnegative number"),
            );
            SkillCast::Attack {
                prefab: key.into(),
                scale: v,
                range_id: s.range_id.clone().filter(|id| {
                    !id.is_empty() && (!part.class.next_attack() || part.trigger.is_some())
                }),
            }
        } else if let Some(i) = part.preview_buff {
            SkillCast::Buff(BuffCast {
                automatic: s.skill_type == SkillType::Auto,
                enters_state: part.fields.switch,
                buff: buffs[i].clone(),
            })
        } else {
            SkillCast::Component { prefab: key.into() }
        };
        Ok(Some((
            Self {
                prefab,
                recovery,
                buffs,
            },
            SkillConfig { sp, cast },
        )))
    }
}

fn recovery(
    f: &Faults<'_>,
    s: &SkillParameters,
    board: &Blackboard,
    recover: bool,
) -> Result<Recovery> {
    let sp = &s.sp;
    f.check(
        matches!(s.duration_type, 0 | 1),
        "durationType",
        Data("require NONE (0) or AMMO (1)"),
    );
    f.check(
        (0..=15).contains(&sp.sp_type),
        "spData.spType",
        Data("require a mask of 1, 2, 4, 8"),
    );
    f.check(
        sp.max_charge_time >= 0 && sp.max_charge_time.checked_mul(sp.cost).is_some(),
        "spData.maxChargeTime",
        Data("require a nonnegative charge count with capacity within i32"),
    );
    f.check(
        sp.cost >= 0,
        "spData.spCost",
        Data("require nonnegative SP"),
    );
    f.check(
        sp.initial >= 0,
        "spData.initSp",
        Data("require nonnegative SP"),
    );
    f.check(
        sp.increment >= 0.,
        "spData.increment",
        Data("require nonnegative SP"),
    );
    for key in Recovery::KEYS {
        number(f, board, key, 1.)?;
    }
    Ok(Recovery::from_data(sp, board, recover))
}

#[test]
fn crate_skill_data_survives_without_a_component_but_missing_assets_fail() {
    use crate::stage::{
        Assembly, GameData, Member, Parameters, UnitRef, prefab::shipped::LEVEL_INPUTS,
    };
    use std::path::Path;

    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let member = Member {
        character: "trap_001_crate".into(),
        card: 1,
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let row = data
        .assemble(&LEVEL_INPUTS, UnitRef::Member(&member))
        .unwrap();
    assert!(row.unresolved.is_empty(), "{:?}", row.unresolved);
    assert!(row.skill.is_none());
    let Parameters::Member(mut p) = row.parameters else {
        unreachable!()
    };
    assert_eq!(p.skill.as_ref().unwrap().prefab_key, None);
    let beacon = Member {
        character: "trap_709_cdbeacon".into(),
        ..member.clone()
    };
    let row = data
        .assemble(&LEVEL_INPUTS, UnitRef::Member(&beacon))
        .unwrap();
    let Parameters::Member(beacon) = row.parameters else {
        unreachable!()
    };
    let sp = beacon.skill.unwrap().sp;
    assert_eq!((sp.cost, sp.max_charge_time), (25, 1));
    let mut missed = Vec::new();
    let mut rejects = |reason: &'static str, change: &dyn Fn(&mut SkillParameters)| {
        let mut bad = *p.clone();
        change(bad.skill.as_mut().unwrap());
        let (row, _) = Assembly::member(&LEVEL_INPUTS, &data.buffs, &member, bad, &[], None);
        if !row
            .unresolved
            .iter()
            .any(|e| e.to_string().contains(reason))
        {
            missed.push((reason, row.unresolved));
        }
    };
    rejects("durationType:", &|s| s.duration_type = 7);
    rejects("spData.spType:", &|s| s.sp.sp_type = 99);
    rejects("spData.spCost: require nonnegative SP", &|s| s.sp.cost = -1);
    rejects("spData.maxChargeTime:", &|s| s.sp.max_charge_time = -1);
    rejects("spData.initSp:", &|s| s.sp.initial = -1);
    rejects("spData.increment:", &|s| s.sp.increment = -1.);
    rejects("spData.spCost: require zero SP capacity", &|s| {
        s.sp = sp.clone()
    });
    assert!(missed.is_empty(), "missing refusals: {missed:?}");
    let mut zero = *p.clone();
    let skill = zero.skill.as_mut().unwrap();
    skill.sp = sp;
    skill.sp.cost = 0;
    let (row, _) = Assembly::member(&LEVEL_INPUTS, &data.buffs, &member, zero, &[], None);
    assert!(row.unresolved.is_empty(), "{:?}", row.unresolved);
    for key in ["", "missing_skill_asset"] {
        p.skill.as_mut().unwrap().prefab_key = Some(key.into());
        let (row, plan) =
            Assembly::member(&LEVEL_INPUTS, &data.buffs, &member, *p.clone(), &[], None);
        assert!(plan.selected.is_none() && row.skill.is_none());
        if key.is_empty() {
            assert!(row.unresolved.is_empty(), "{:?}", row.unresolved);
        } else {
            assert!(
                row.unresolved.iter().any(|e| e
                    .to_string()
                    .contains("prefab missing_skill_asset: require this skill prefab")),
                "{:?}",
                row.unresolved
            );
        }
    }
}
