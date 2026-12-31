//! Act43Side nodes: each asks or tells the manager of the filmed area and fails without it.
use super::*;
use crate::parts::env::shooting as film;

#[derive(Debug)]
enum Act {
    /// The unit that must look at the target.
    Faces(Target),
    Inside,
    Block(bool),
    Interact(bool),
    Film(bool),
    Turn,
}
#[derive(Debug)]
struct Shooting(Target, Act);

pub(in crate::parts) fn faces(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Faces(target(o, "_sourceType")?);
    Ok(Box::new(Shooting(target(o, "_targetType")?, act)))
}
pub(in crate::parts) fn inside(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Shooting(target(o, "_targetType")?, Act::Inside)))
}
pub(in crate::parts) fn block(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Block(o.bool("_isActivate")?);
    Ok(Box::new(Shooting(target(o, "_targetType")?, act)))
}
pub(in crate::parts) fn interact(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Interact(o.bool("_isEnter")?);
    Ok(Box::new(Shooting(target(o, "_targetType")?, act)))
}
pub(in crate::parts) fn update(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Film(o.bool("_isShooting")?);
    Ok(Box::new(Shooting(target(o, "_targetType")?, act)))
}
pub(in crate::parts) fn turn(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Shooting(target(o, "_ownerType")?, Act::Turn)))
}

/// MapUtil.ParseDirectionStrict 2BFEF30: only along a row or a column.
fn strict(row: i32, col: i32) -> Option<u8> {
    match (row.signum(), col.signum()) {
        (1, 0) => Some(0),
        (0, 1) => Some(1),
        (-1, 0) => Some(2),
        (0, -1) => Some(3),
        _ => None,
    }
}

impl ActionNode for Shooting {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        let at = b.grid(id);
        match self.1 {
            // 3167CB0 / 288AFEC
            Act::Faces(source) => {
                let Some(from) = b
                    .action_target(s, source)
                    .filter(|_| film::area(b).is_some())
                else {
                    return false;
                };
                let from = b.grid(from);
                strict(from.row - at.row, from.col - at.col) == Some(b.unit(id).direction)
            }
            Act::Inside => film::lit(b, at),          // 3168464
            Act::Block(on) => film::block(b, at, on), // 31681DC
            Act::Interact(on) => film::interact(b, id, on), // 31686E8
            Act::Film(on) => film::film(b, id, on),   // 3167F64
            // 3168960: only an area that points the other way turns it.
            Act::Turn => {
                let side = if b.unit(id).left { 3 } else { 1 };
                let Some(direction) = film::area(b)
                    .and_then(|area| area.direction(at))
                    .filter(|&d| (d == 1 || d == 3) && d != side)
                else {
                    return false;
                };
                let to = crate::math::DIRECTIONS[usize::from(direction)];
                b.set_body_and_face_direction(id, to, false);
                true
            }
        }
    }
}
