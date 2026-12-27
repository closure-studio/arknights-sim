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
    ) -> Result<(Self, SkillConfig)> {
        let key = s.prefab_key.as_deref().unwrap_or("null");
        let path = format!("prefab {key}");
        let prefab = prefabs
            .skill(log, key)
            .ok_or_else(|| f.reject(&path, Data("require this skill prefab")))?;
        let part = prefab
            .part
            .as_ref()
            .map_err(|why| f.below(&format!("{path} ")).reject_all(why))?;
        let board = &s.board.blackboard;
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
        Ok((
            Self {
                prefab,
                recovery,
                buffs,
            },
            SkillConfig { sp, cast },
        ))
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
