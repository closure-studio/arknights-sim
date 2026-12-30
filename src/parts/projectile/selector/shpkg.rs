use super::{Choosing, Plain, Selects};
use crate::engine::BattleController as B;
use crate::entity::{Aim, BattleSide, PartRef, ProjectileEvent, States};
use crate::math::Vec2;
use crate::parts::env::paint::PAINT;
use crate::stage::GridPosition;

#[derive(Debug)]
pub(crate) struct Burst;
#[derive(Clone, Default)]
struct Sweep {
    col: i32,
    wait: i32,
    manager: Option<u32>,
}
impl Choosing for Burst {
    fn state(&self, own: &mut States) {
        own.add(Sweep::default());
    }
    // 2EC0DAC: hit_interval counts selections, not frames.
    fn init(&self, b: &mut B, me: PartRef, _: &Aim) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        *b.shot_part_mut(me) = Sweep {
            col: b.stage().map.width as i32 - 1,
            wait: board.int("hit_interval").unwrap_or(1),
            manager: b.env(PAINT).map(|env| env.uid),
        };
    }
    // 2EC0F54 / 2EC0FF8: an empty column costs no selection period.
    fn choose(&self, b: &mut B, _: &Selects, me: PartRef, _: Vec2) {
        let state = b.shot_part_mut::<Sweep>(me);
        if state.wait > 0 {
            state.wait -= 1;
            return;
        }
        let (start, manager) = (state.col, state.manager);
        if manager.and_then(|uid| b.environment(uid)).is_some() {
            for col in (1..=start).rev() {
                let mut hit = false;
                for row in 0..b.stage().map.height as i32 - 1 {
                    let tile = GridPosition { row, col };
                    if b.tile_color(tile) == Some(Some(BattleSide::Enemy)) {
                        b.run_shot_actions_on(me.projectile, ProjectileEvent::HitTile, tile);
                        hit = true;
                    }
                }
                b.shot_part_mut::<Sweep>(me).col = col - 1;
                if hit {
                    return;
                }
            }
        }
        b.stop_shot(me.projectile);
    }
}

#[derive(Debug)]
pub(crate) struct Ray;
#[derive(Clone, Copy)]
struct Row(Option<(u32, GridPosition)>);
impl Choosing for Ray {
    fn state(&self, own: &mut States) {
        own.add(Row(None));
    }
    // 2EC124C: cache the target tile, not the projectile's changing position.
    fn init(&self, b: &mut B, me: PartRef, target: &Aim) {
        let tile = b
            .aim_point(target)
            .ok()
            .flatten()
            .map(|[x, y, _]| GridPosition::from_vector_position(x, y))
            .filter(|&tile| b.on_map(tile));
        let manager = b.env(PAINT).map(|env| env.uid);
        *b.shot_part_mut(me) = Row(manager.zip(tile.map(|tile| GridPosition {
            row: b.stage().map.height as i32 - 1,
            col: tile.col,
        })));
    }
    // 2EC14BC / 2EC1540: base object hits precede the tile actions, including on row zero.
    fn choose(&self, b: &mut B, own: &Selects, me: PartRef, _: Vec2) {
        let Some((manager, mut tile)) = b
            .shot_part::<Row>(me)
            .0
            .filter(|&(uid, tile)| tile.row >= 0 && b.environment(uid).is_some())
        else {
            b.stop_shot(me.projectile);
            return;
        };
        Plain.choose(b, own, me, tile.center());
        b.run_shot_actions_on(me.projectile, ProjectileEvent::HitTile, tile);
        tile.row -= 1;
        b.shot_part_mut::<Row>(me).0 = Some((manager, tile));
    }
}
