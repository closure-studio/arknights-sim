//! What asks or tells the manager of an environment. Without its environment each of these fails.
use super::{Site, target};
use crate::engine::{
    BattleController as B,
    BlackboardValue::Number,
    Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::BuffData;
use crate::parts::env::pollute::POLLUTED;
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

/// CreateNoSourceBuff 31C4F40, with which the scripts of environments add theirs.
#[derive(Debug)]
struct NoSource {
    owner: Target,
    derived: bool,
    data: Arc<BuffData>,
}
pub(in crate::parts) fn no_source(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let owner = target(o, "_buffOwner")?;
    let new = o.get("_buff")?.object()?;
    Ok(Box::new(NoSource {
        owner,
        derived: o.bool("_isDerivedBuff")?,
        data: super::buff::new_buff(o, new, owner, site)?,
    }))
}
impl ActionNode for NoSource {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let given = self.data.join(b.board(board));
        let new = b.create_buff((owner, None), &self.data, given, None, None);
        if let (true, Some(new), Some(parent)) = (self.derived, new, s.buff) {
            b.derive(new, parent, true);
        }
        true
    }
}

/// 32F6578
#[derive(Debug)]
struct RallyPoint(Target);
pub(in crate::parts) fn rally_point(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let field = o.get("_checkIsInRallyPointMode")?;
    field.require(!field.bool()?, Data("require false"))?;
    Ok(Box::new(RallyPoint(target(o, "_targetType")?)))
}
impl ActionNode for RallyPoint {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        b.action_target(s, self.0).is_some_and(|id| b.is_rally(id))
    }
}

/// The Act31Side nodes, about the root tile of a unit.
#[derive(Debug)]
struct Water {
    of: Target,
    act: Act,
}
#[derive(Debug)]
enum Act {
    Holds,
    Polluted,
    Compare {
        area: bool,
        op: Comparison,
        key: String,
        value: i32,
    },
    Assign {
        area: bool,
        ratio: bool,
        key: String,
    },
    Rebuild,
    Area(i32),
    Slowly {
        value: i32,
        /// How far it looks for water if there is none under the unit.
        radius: Option<f32>,
    },
}
fn water(o: &mut Object<'_>, act: Act) -> Node {
    let of = target(o, "_sourceType")?;
    Ok(Box::new(Water { of, act }))
}
/// `_checkSourceBehindTile`: only trap_dhsb_t_1 has it, whose other nodes are not there either.
fn own_tile(o: &mut Object<'_>) -> Result<()> {
    let field = o.get("_checkSourceBehindTile")?;
    field.require(!field.bool()?, Data("require the tile of the unit itself"))
}
pub(in crate::parts) fn in_water(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    own_tile(o)?;
    water(o, Act::Holds)
}
pub(in crate::parts) fn in_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    water(o, Act::Polluted)
}
pub(in crate::parts) fn compare_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    own_tile(o)?;
    let act = Act::Compare {
        area: o.bool("_needAreaPV")?,
        op: Comparison::read(o, "_condType")?,
        key: o.string("_checkValueKey")?.into(),
        value: o.int("_checkValue")?,
    };
    water(o, act)
}
pub(in crate::parts) fn assign_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Assign {
        area: !o.bool("_assignTilePV")?,
        ratio: o.bool("_assignPVRatio")?,
        key: o.string("_polluteVKey")?.into(),
    };
    water(o, act)
}
pub(in crate::parts) fn rebuild_areas(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    water(o, Act::Rebuild)
}
pub(in crate::parts) fn pollute_area(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let value = o.int("_addPolluteV")?;
    water(o, Act::Area(value))
}
pub(in crate::parts) fn pollute(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let field = o.get("_useSnapshotTile")?;
    field.require(!field.bool()?, Data("require the tile of the unit itself"))?;
    let radius = o.float("_rangeRadius")?;
    let act = Act::Slowly {
        value: o.int("_addPolluteV")?,
        radius: o.bool("_needCheckTile")?.then_some(radius),
    };
    water(o, act)
}
impl ActionNode for Water {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.of) else {
            return false;
        };
        if b.env(POLLUTED).is_none() {
            return false;
        }
        let at = b.root_tile(id);
        let value = |area| at.and_then(|at| b.water_value(at, area));
        match &self.act {
            Act::Holds => return value(false).is_some(),
            // 2946C04
            Act::Polluted => return value(true).is_some_and(|value| value > 0),
            Act::Compare {
                area,
                op,
                key,
                value: least,
            } => {
                let least = b.board(board).int(key).unwrap_or(*least);
                let value = value(*area).unwrap_or(-1);
                return op.test(Fp::from(value), Fp::from(least));
            }
            Act::Assign { area, ratio, key } => {
                let value =
                    value(*area).map_or(-1., |value| value as f32 / if *ratio { 100. } else { 1. });
                b.write(board, key, Number(value));
            }
            Act::Rebuild => match at {
                Some(at) => b.rebuild_pollution(at),
                None => return false,
            },
            Act::Area(value) => {
                let value = b.board(board).int("value").unwrap_or(*value);
                if let Some(at) = at {
                    b.pollute_area(at, value);
                }
            }
            Act::Slowly { value, radius } => {
                let by = b.board(board).int("value").unwrap_or(*value);
                let radius = radius.map(|own| b.board(board).number("range_radius").unwrap_or(own));
                match (at.filter(|&at| b.is_water(at)), radius) {
                    (Some(at), _) => b.pollute_slowly(at, by),
                    (None, Some(radius)) => b.pollute_around(id, radius, by),
                    (None, None) => {}
                }
            }
        }
        true
    }
}
