//! Torappu.Battle.PropLikeEnemy (cs 796160): a thing that loses one HP for each hit, whatever that comes to.
use super::enemy::EnemyClass;
use crate::engine::{
    BattleController, Fp, HpSwitches, InstanceId, Modifier, TargetType, UnitClass,
};
use crate::entity::DamageType;
use crate::read::Rule::Enemies;
use crate::read::{Fields, Result, Unused};
use std::sync::Arc;

/// DamageType (cs 426126).
const DAMAGE_TYPES: &[(&str, i32)] = &[
    ("NONE", 0),
    ("PHYSICAL", 1),
    ("MAGICAL", 2),
    ("PURE", 3),
    ("HEAL", 4),
    ("ELEMENT", 5),
];

#[derive(Debug)]
pub(super) struct PropLikeEnemy {
    /// `_specificModeIndex` with `_onlyAffectSpecificModeIndex`: in any other mode it is a common enemy.
    mode: Option<i32>,
    /// `_acceptDamageType` with `_acceptSpecificDamageType`: the only type beside PURE that does anything.
    accepts: Option<i32>,
    has_sp: bool,
}

impl PropLikeEnemy {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        let specific = d.truth("_onlyAffectSpecificModeIndex")?;
        let mode = d.whole("_specificModeIndex")?;
        let accepts = d.truth("_acceptSpecificDamageType")?;
        let rule = Enemies("require a member of DamageType");
        let damage = d.member("_acceptDamageType", DAMAGE_TYPES, rule)?;
        // CreateEffects, at its birth (2BB6F24).
        d.ignore(Unused::Battle, &["_basicEffects"]);
        Ok(Arc::new(Self {
            mode: specific.then_some(mode),
            accepts: accepts.then_some(damage),
            has_sp: d.truth("_hasSp")?,
        }))
    }
}

impl UnitClass for PropLikeEnemy {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 32E15D0 → 2BB71CC: the mode restriction applies only to a state check.
    fn is_prop_like(&self, mode: usize, check_state: bool) -> bool {
        !check_state || self.mode.is_none_or(|own| own == mode as i32)
    }

    /// 2BB6AF8.
    fn write_modifier(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) -> bool {
        let common = !self.is_prop_like(battle.unit(id).mode, true);
        match modifier.target_type() {
            TargetType::Hp if !common => {
                let damage = modifier.damage;
                let refused = |own| damage.map_or(0, |damage| damage as i32) != own;
                // 2BB6BF4-C40.
                if damage != Some(DamageType::Pure) && self.accepts.is_some_and(refused) {
                    return false;
                }
                if modifier.final_delta() < Fp::from(0) {
                    let hp = battle.unit(id).hp - Fp::from(1);
                    battle.set_hp(id, hp, HpSwitches::default());
                    // Whatever has become of it (2BB6CF8).
                    modifier.real_delta = Fp::from(-1);
                }
                true
            }
            // What it does with SP that it has is the common step (2BB6D24-E80).
            TargetType::Sp if !common && !self.has_sp => false,
            TargetType::Hp | TargetType::Ep | TargetType::Sp => {
                EnemyClass.write_modifier(battle, id, modifier, force)
            }
            _ if common => EnemyClass.write_modifier(battle, id, modifier, force),
            _ => false,
        }
    }
}
