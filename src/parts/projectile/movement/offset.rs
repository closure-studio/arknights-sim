//! AdvancedMovementWithOffset: the traced point lies beside the target, as far as the board says.
use super::*;

#[derive(Debug)]
pub(crate) struct WithOffset(pub Advanced);
/// m_offset3, once m_hasOffset is set.
#[derive(Clone, Default)]
struct Beside(Option<Vec3>);

/// GetPerpendicularInPlane 2ED492C of a direction with z = 0. The normal is (0, 1, 2) of the constructor 2ED4E4C,
/// normalized by 2ED42F8, so its branch for a zero normal (2ED4A60) cannot run.
fn perpendicular([x, y, z]: Vec3) -> Vec3 {
    let ([nx, ny, nz], _) = normalized([0., 1., 2.]);
    let square = nz * nz + (nx * nx + ny * ny);
    let along = z * nz + (x * nx + y * ny);
    let rest = [
        x - nx * along / square,
        y - ny * along / square,
        z - nz * along / square,
    ];
    let long = length(rest);
    // 2ED4B2C: Vector3.up, which OnInit uses although the answer is false.
    if long < f32::MIN_POSITIVE {
        return [0., 1., 0.];
    }
    let [x, y, z] = normalized(rest).0;
    // 2ED4C84: the direction times the normal.
    normalized([nz * y - ny * z, nx * z - nz * x, ny * x - nx * y]).0
}

impl Moving for WithOffset {
    fn state(&self, own: &mut States) {
        self.0.state(own);
        own.add(Beside::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.0.reset(b, c);
    }
    /// 2ED458C: the offset is there before AdvancedMovement asks for the traced point.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        let board = &b.shot(c.me.projectile).payload.board;
        let offset = b.board(Some(board)).number("projectile_target_pos_offset");
        let beside = match offset {
            Some(offset) => {
                let from = b.aim_point(start)?.unwrap_or_default();
                let to = b.aim_point(target)?.unwrap_or_default();
                let ahead = normalized([to[0] - from[0], to[1] - from[1], 0.]).0;
                Some(perpendicular(ahead).map(|v| v * offset))
            }
            None => None,
        };
        b.shot_part_mut::<Beside>(c.me).0 = beside;
        self.0.set_up(b, c, start, target)
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.0.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.0.check(b, c);
    }
    /// 2ED4CE4: only while m_targetMountPoint is valid. A lost target leaves the last point, offset and all.
    fn trace_point(&self, b: &BattleController, c: Call<'_>) -> Option<Vec3> {
        let point = c.trace_point(b)?;
        let valid = c
            .own(b)
            .mount
            .is_some_and(|mount| matches!(b.aim_point(&mount), Ok(Some(_))));
        let beside = b.shot_part::<Beside>(c.me).0.filter(|_| valid);
        Some(beside.map_or(point, |by| std::array::from_fn(|i| point[i] + by[i])))
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.0.arrives(b, c)
    }
}
