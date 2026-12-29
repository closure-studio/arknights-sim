//! Damage type choices during ON_CALCULATE_DAMAGE.
use super::*;

#[derive(Debug)]
enum Choice {
    Fixed(DamageType),
    Greater(Target),
}

pub(in crate::parts) fn modify(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Choice::Fixed(damage_type(o)?)))
}

pub(in crate::parts) fn weak(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Choice::Greater(target(o, "_sourceType")?)))
}

impl ActionNode for Choice {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        use DamageType::{Arts, Physical};
        match *self {
            // ModifyDamageType 32373D8.
            Self::Fixed(kind) => s.atk_info.damage = Some(kind),
            // 32370D8 / 2734C70: two fresh attacks, without addition or damage events.
            Self::Greater(from) => {
                let (Some(id), Some(Physical | Arts)) = (s.target, s.atk_info.damage) else {
                    return false;
                };
                let source = b.action_target(s, from).map(|id| b.unit(id));
                let damage = |kind| {
                    b.unit(id).calculate(
                        &AttackInfo::new(s.atk_info.atk, kind, s.atk_info.atk_scale),
                        source,
                    )
                };
                let (physical, arts) = (damage(Physical), damage(Arts));
                // RELATIVE_GT 99E9668 / 99EC7F4. A tie keeps the incoming type.
                let tolerance = Fp::EN5 * physical.max(arts);
                if physical > arts + tolerance {
                    s.atk_info.damage = Some(Physical);
                } else if arts > physical + tolerance {
                    s.atk_info.damage = Some(Arts);
                }
            }
        }
        true
    }
}
