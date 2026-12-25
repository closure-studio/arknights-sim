use super::BattleController;
use crate::engine::BuffEvent;
use crate::engine::context::Layer;
use crate::engine::{Fp, InstanceId, Tween, UnitEvent};
use crate::entity::Attribute;
use crate::math::{Vec2, norm};
use crate::trace::Event;

struct Candidate {
    uid: u32,
    distance: f32,
    volume: i32,
    id: InstanceId,
}

// WeightedTarget 2B010A8: bucket by FP.EN3, then allocation UID.
fn select(candidates: &mut [Candidate], mut free: i32) -> impl Iterator<Item = InstanceId> + '_ {
    candidates.sort_unstable_by_key(|c| ((Fp::from_float(c.distance) / Fp::EN3).as_int(), c.uid));
    candidates.iter().filter_map(move |c| {
        if free < c.volume {
            return None;
        }
        free -= c.volume;
        Some(c.id)
    })
}
fn sub(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: Vec2, f: f32) -> Vec2 {
    (a.0 * f, a.1 * f)
}
fn sq(a: Vec2) -> f32 {
    a.0 * a.0 + a.1 * a.1
}

// CalculateBlockOffset 2BFB348: push away from other slots only on collision.
fn slot(origin: Vec2, target: Vec2, others: impl Iterator<Item = Vec2> + Clone) -> Vec2 {
    let mut base = sub(target, origin);
    if sq(base) < 0.25 {
        base = mul(norm(base), 0.5);
    }
    let p = add(origin, base);
    if !others.clone().any(|q| sq(sub(p, q)) < 0.01) {
        return p;
    }
    let mut push = (0., 0.);
    for q in others {
        let d = sub(p, q);
        let d2 = sq(d);
        if d2 < 0.01 {
            let (x, y) = sub(q, origin);
            push = add(push, norm((y, -x)));
        } else if d2 < 0.16 {
            push = add(push, mul(mul(norm(d), 0.4 - d2.sqrt()), 50.));
        }
    }
    add(
        origin,
        mul(norm(add(base, mul(norm(push), 0.2))), sq(base).sqrt()),
    )
}
impl BattleController {
    fn used(&self, id: InstanceId) -> i32 {
        self.character(id)
            .blocked
            .iter()
            .map(|&e| self.enemy(e).volume)
            .sum()
    }
    pub(super) fn search(&mut self, id: InstanceId) {
        let c = self.character(id);
        let origin = c.tile.center();
        let uid = self.instance_uid(id);
        let mut volume = self.used(id);
        let free = c.unit.int(Attribute::BlockCnt) - volume;
        // Its search period runs on (2BB14B0).
        if !c.unit.blocks_none() && free > 0 {
            let blocks = c.blocks;
            let enemies = self.tables().of_type(true).iter();
            let mut candidates: Vec<_> = enemies
                .filter_map(|&enemy| {
                    let e = self.enemy(enemy);
                    // In the order of 2BB2744, 2B80034 and 2B80204. An operator's block mode is WALK.
                    if blocks != Some(e.unit.side) || e.blocker.is_some() {
                        return None;
                    }
                    let distance = sq(sub(e.map_position(), origin));
                    let blockable = distance <= f32::from_bits(0x3eff_febd)
                        && self.alive(enemy)
                        // Enemy.hasCombat 2B7BA98, of the current mode.
                        && e.unit.slots().combat.is_some()
                        && !e.unit.block_free()
                        && e.ground;
                    blockable.then(|| Candidate {
                        uid: self.instance_uid(enemy),
                        id: enemy,
                        distance,
                        volume: e.volume,
                    })
                })
                .collect();
            for enemy in select(&mut candidates, free) {
                let pos = slot(
                    origin,
                    self.enemy(enemy).map_position(),
                    self.character(id)
                        .blocked
                        .iter()
                        .map(|&other| self.enemy(other).stable_position()),
                );
                volume += self.enemy(enemy).volume;
                self.hold(enemy, id, pos);
                self.character_mut(id).blocked.push(enemy);
                self.record(Event::Block {
                    uid,
                    enemy: self.instance_uid(enemy),
                    volume,
                    count: self.character(id).blocked.len(),
                });
                self.finish_block(id, enemy);
            }
        }
        self.record(Event::Search {
            uid,
            volume,
            count: self.character(id).blocked.len(),
        });
    }
    /// `owner` blocks `enemy`, which slides to its place `to` (Enemy._MoveToBlockPosition 2B8097C).
    pub(super) fn hold(&mut self, enemy: InstanceId, owner: InstanceId, to: Vec2) {
        let from = self.enemy(enemy).map_position();
        let step = move |battle: &mut Self, part: Fp| {
            let part = part.as_float();
            let at = |from, to| from + (to - from) * part;
            let position = (at(from.0, to.0), at(from.1, to.1));
            battle.enemy_mut(enemy).slide_to(position);
        };
        let slide = Tween::new(Fp::from(0), Fp::from(1), Fp::from_float(0.2), step);
        let slide = slide.on_stop(move |battle| battle.enemy_mut(enemy).slide = None);
        let slide = self.start_tween(slide);
        let enemy = self.enemy_mut(enemy);
        enemy.slide = Some((slide, to));
        enemy.blocker = Some(owner);
    }
    /// Enemy.ReleaseFromBlocker 2B89B80: with or without a blocker, the block displacement is killed
    /// where it is (2B89CD4-D1C).
    pub(super) fn let_go(&mut self, enemy: InstanceId) -> Option<InstanceId> {
        if let Some((slide, _)) = self.enemy(enemy).slide {
            self.stop_tween(slide);
        }
        self.enemy_mut(enemy).blocker.take()
    }
    pub(super) fn release(&mut self, enemy: InstanceId) {
        if let Some(id) = self.let_go(enemy) {
            self.character_mut(id).blocked.retain(|&e| e != enemy);
            self.record(Event::Unblock {
                uid: self.instance_uid(id),
                enemy: self.instance_uid(enemy),
                volume: self.used(id),
            });
            self.finish_block(id, enemy);
        }
    }
    /// BlockManager.UpdateBlockees 2BB24D0, which Character.OnAttributeDirty 2B6A588 calls: the last enemy
    /// goes (2BB10CC) as long as the rest is too much. Nothing searches for others.
    pub(super) fn release_excess(&mut self, id: InstanceId) {
        let most = self.unit(id).int(Attribute::BlockCnt);
        while let Some(&last) = self.character(id).blocked.last() {
            if self.used(id) <= most {
                break;
            }
            self.release(last);
        }
    }
    /// Register- and UnregisterBlocker (2B80834-4C, 2B80E80-AC), then Character.OnBlockeeChanged
    /// 2B67F28: the pool and then the buffs of both.
    fn finish_block(&mut self, blocker: InstanceId, enemy: InstanceId) {
        for id in [enemy, blocker] {
            self.emit(UnitEvent::BlockeeChanged, id, Layer::default());
            self.raise(BuffEvent::OwnerBlockeeChanged, id, Layer::default());
        }
    }
    pub(super) fn release_all(&mut self, id: InstanceId) {
        let blocked = std::mem::take(&mut self.character_mut(id).blocked);
        if !blocked.is_empty() && self.trace().is_some() {
            let enemies = blocked.iter().map(|&e| self.instance_uid(e)).collect();
            self.record(Event::UnblockAll {
                uid: self.instance_uid(id),
                enemies,
            });
        }
        for e in blocked {
            self.enemy_mut(e).blocker = None;
            self.finish_block(id, e);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_skips_oversize_and_equal_buckets_use_uid() {
        let mut battle = BattleController::new(0);
        let ids: [InstanceId; 4] =
            std::array::from_fn(|_| battle.allocate(crate::engine::PlayerSide::Default, None));
        let candidate = |index: usize, distance, volume| {
            let id = ids[index - 1];
            Candidate {
                id,
                uid: battle.instance_uid(id),
                distance,
                volume,
            }
        };
        let mut targets = [
            candidate(3, 0.2501, 1),
            candidate(2, 0.2508, 2),
            candidate(4, 0.3, 1),
            candidate(1, 0.1, 4),
        ];
        assert_eq!(select(&mut targets, 2).collect::<Vec<_>>(), [ids[1]]);
        assert_eq!(select(&mut targets, 1).collect::<Vec<_>>(), [ids[2]]);
        assert_eq!(
            select(&mut targets, 3).collect::<Vec<_>>(),
            [ids[1], ids[2]]
        );
    }
}
