//! ComposedRange: an AutoLoadBoxRange to which somebody links others, here a ComposedRangeTalent.
use super::*;
use crate::engine::RangeRef;
use crate::entity::PartPath;

#[derive(Debug)]
struct Composed {
    base: Arc<dyn RangeClass>,
    /// `_isOr`.
    or: bool,
}

/// m_ranges of the composed ranges of a unit, by where they are. One that has been reset is in it, linked or not.
#[derive(Clone, Default)]
struct Links(Vec<(PartPath, Vec<RangeRef>)>);

pub(in crate::parts) fn composed(
    f: &mut dyn Fields,
    own: Colliders,
) -> Result<Arc<dyn RangeClass>> {
    Ok(Arc::new(Composed {
        or: f.truth("_isOr")?,
        base: boxes(f, own)?,
    }))
}

pub(in crate::parts) fn is_composed(b: &BattleController, range: &RangeRef) -> bool {
    links(b, b.grid_range(range)).is_some()
}
fn links<'a>(b: &'a BattleController, range: &Range) -> Option<&'a [RangeRef]> {
    let all = b.unit(range.owner.lock(b)?).own.find::<Links>()?;
    let own = all.0.iter().find(|(path, _)| *path == range.path())?;
    Some(&own.1)
}
/// ResetByRanges 2A9C808.
pub(in crate::parts) fn link(b: &mut BattleController, range: &RangeRef, to: Vec<RangeRef>) {
    let own = b.grid_range(range);
    let path = own.path();
    let Some(id) = own.owner.lock(b) else {
        return;
    };
    let own = &mut b.unit_mut(id).own;
    if own.find::<Links>().is_none() {
        own.add(Links::default());
    }
    let all = &mut own.get_mut::<Links>().0;
    match all.iter_mut().find(|(known, _)| *known == path) {
        Some((_, links)) => *links = to,
        None => all.push((path, to)),
    }
}

impl RangeClass for Composed {
    fn init(&self, range: &mut Range, options: &RangeOptions, table: &RangeTable) {
        self.base.init(range, options, table);
    }
    /// 2A9BE8C.
    fn initialized(&self, b: &mut BattleController, r: &RangeRef, id: InstanceId) {
        self.base.initialized(b, r, id);
        link(b, r, Vec::new());
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.base.extended(shapes, extend)
    }
    /// 2A9BF70: one who is in two of them comes twice.
    fn find_targets(
        &self,
        b: &mut BattleController,
        range: &Range,
        at: Vec2,
        ask: &Ask<'_>,
    ) -> Option<Vec<InstanceId>> {
        let mut found = self.base.find_targets(b, range, at, ask);
        let linked = links(b, range).unwrap_or_default().to_vec();
        for other in &linked {
            if let Some(others) = b.find_in_range(other, at, ask) {
                found.get_or_insert_default().extend(others);
            }
        }
        found
    }
    /// 2A9C5A4.
    fn holds(&self, b: &BattleController, range: &Range, from: Vec2, at: Vec2) -> bool {
        let own = self.base.holds(b, range, from, at);
        let mut others = links(b, range).unwrap_or_default().iter();
        if self.or {
            own || others.any(|other| b.range_holds(other, at))
        } else {
            own && others.all(|other| b.range_holds(other, at))
        }
    }
    /// 2A9C37C.
    fn find_tiles(&self, b: &BattleController, range: &Range, at: Vec2) -> Vec<GridPosition> {
        let mut tiles = self.base.find_tiles(b, range, at);
        for other in links(b, range).unwrap_or_default() {
            tiles.extend(b.find_tiles_in_range(other, at));
        }
        tiles
    }
}
