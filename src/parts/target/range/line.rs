//! InfiniteLineRange 2AAA0BC: one box across the whole map or along it, whichever way its unit faces.
use super::*;

#[derive(Debug)]
struct Line {
    /// `_horizonOffsetFront` and `_horizonSize`, with `_isHorizontalInfinite`, which comes first.
    across: Option<(f32, f32)>,
    /// `_verticalOffsetFront` and `_verticalSize`, with `_isVerticalInfinite`.
    along: Option<(f32, f32)>,
    extendable: bool,
}
pub(in crate::parts) fn line(f: &mut dyn Fields, _: Colliders) -> Result<Arc<dyn RangeClass>> {
    let across = (f.real("_horizonOffsetFront")?, f.real("_horizonSize")?);
    let along = (f.real("_verticalOffsetFront")?, f.real("_verticalSize")?);
    Ok(Arc::new(Line {
        across: f.truth("_isHorizontalInfinite")?.then_some(across),
        along: f.truth("_isVerticalInfinite")?.then_some(along),
        extendable: f.truth("_extendable")?,
    }))
}
impl RangeClass for Line {
    /// InitCollidersIfNot 2AB11D8 makes it once.
    fn initialized(&self, b: &mut BattleController, r: &crate::engine::RangeRef, _: InstanceId) {
        if b.grid_range(r).origin.is_some() {
            return;
        }
        let map = b.map();
        let most = map.height.max(map.width) as f32;
        let (center, size) = match (self.across, self.along) {
            (Some((offset, size)), _) => ((0., offset), (most * 2., size)),
            (None, Some((offset, size))) => ((offset, 0.), (size, most * 2.)),
            (None, None) => ((0., most * 0.5 - 0.5), (1., most)),
        };
        let shapes = vec![Shape::Box { center, size }];
        let own = b.range_mut(r);
        own.origin = Some(shapes.clone());
        own.shapes = shapes;
        let options = RangeOptions {
            id: None,
            radius: -1.,
        };
        b.update_range_options(r, &options);
    }
    fn extended(&self, shapes: &[Shape], extend: Fp) -> Option<Vec<Shape>> {
        self.extendable.then(|| extended(shapes, extend))
    }
}
