//! Who blocks whom (BlockManager, chapter 18 of P5_BATTLE_FRAMEWORK.md). Operators do, and enemies with a side to
//! block.
use super::ability::Channel;
use super::{BattleController, BuffEvent, By};
use crate::engine::context::Layer;
use crate::engine::{Arg, Attribute, Flag, Fp, InstanceId, ObjectPtr, Tween, UnitEvent};
use crate::entity::Blockee;
use crate::math::{Vec2, norm};
use crate::stage::map::MotionMode;
use crate::stage::prefab::BlockCondition;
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

// CalculateBlockOffset 2BFB348: push away from other slots only on collision. The place is from `origin`.
fn slot(
    origin: Vec2,
    target: Vec2,
    least: f32,
    others: impl Iterator<Item = Vec2> + Clone,
) -> Vec2 {
    // Products of the original (2BFB6C8, 2BFB84C, 2BFB8AC), which are more than the literals 0.01 and 0.16.
    const TOUCHES: f32 = 0.1 * 0.1;
    const NEAR: f32 = 0.4 * 0.4;
    let mut base = sub(target, origin);
    // ExtendToMinLength 2BFBD78.
    if sq(base) < least * least {
        base = mul(norm(base), least);
    }
    let p = add(origin, base);
    if !others.clone().any(|q| sq(sub(p, q)) < TOUCHES) {
        return base;
    }
    let mut push = (0., 0.);
    for q in others {
        let d = sub(p, q);
        let d2 = sq(d);
        if d2 < TOUCHES {
            let (x, y) = sub(q, origin);
            push = add(push, norm((y, -x)));
        } else if d2 < NEAR {
            push = add(push, mul(mul(norm(d), 0.4 - d2.sqrt()), 50.));
        }
    }
    mul(norm(add(base, mul(norm(push), 0.2))), sq(base).sqrt())
}
impl BattleController {
    /// Who has blocked the enemy `id` and is still there (m_blocker).
    pub(crate) fn blocker(&self, id: InstanceId) -> Option<InstanceId> {
        self.enemy(id).blocker.lock(self)
    }
    /// Those that `id` blocks, as they came, without the objects that wait in their pool.
    pub(crate) fn blocked_by(&self, id: InstanceId) -> Vec<InstanceId> {
        let list = self.unit(id).block.list.iter();
        list.filter_map(|own| self.blockee(own)).collect()
    }
    /// Has the unit `id` block these and no others, who hear nothing of it.
    #[cfg(test)]
    pub(crate) fn hold(&mut self, id: InstanceId, enemies: &[InstanceId]) {
        let list = enemies.iter().map(|&enemy| Blockee {
            enemy,
            object: self.unit(enemy).object,
            volume: self.enemy(enemy).block_volume(),
        });
        let list: Vec<_> = list.collect();
        let block = &mut self.unit_mut(id).block;
        block.total = list.iter().map(|own| own.volume).sum();
        block.list = list;
    }
    fn blockee(&self, own: &Blockee) -> Option<InstanceId> {
        let unit = self.any_unit(own.enemy);
        let same = unit.is_some_and(|unit| unit.object == own.object);
        same.then_some(own.enemy)
            .or_else(|| self.unit_of(own.object))
    }
    /// The numbers in the list of `id`, 0 for one that is in its pool.
    pub(super) fn blockee_uids(&self, id: InstanceId) -> Vec<u32> {
        let list = self.unit(id).block.list.iter();
        list.map(|own| {
            self.blockee(own)
                .map_or(0, |enemy| self.instance_uid(enemy))
        })
        .collect()
    }
    fn blocked_volume(&self, id: InstanceId) -> i32 {
        self.unit(id).block.total
    }
    /// CheckBlockVolumeNotExceeded 2BB248C.
    pub(crate) fn has_block_room(&self, owner: InstanceId, enemy: InstanceId) -> bool {
        self.enemy(enemy).block_volume() + self.blocked_volume(owner) <= self.block_cnt(owner)
    }
    /// set_blockVolumeAddition 2B7B5F4 and OnBlockVolumeChanged 2B7B684: its blocker counts anew and lets go at once
    /// of whom it has no room for.
    pub(crate) fn set_volume_addition(&mut self, id: InstanceId, addition: i32) {
        self.enemy_mut(id).volume_addition = addition;
        let blocker = self
            .blocker(id)
            .filter(|&owner| self.any_unit(owner).is_some());
        let Some(owner) = blocker.filter(|&owner| self.can_block(owner)) else {
            return;
        };
        // RecalculateVolume 2BB117C.
        let mut list = self.unit(owner).block.list.clone();
        for own in &mut list {
            if let Some(enemy) = self.blockee(own) {
                own.volume = self.enemy(enemy).block_volume();
            }
        }
        let block = &mut self.unit_mut(owner).block;
        block.total = list.iter().map(|own| own.volume).sum();
        block.list = list;
        self.limit_blockees(owner);
    }
    /// stableBlockPosition 2B7C060.
    fn stable_position(&self, id: InstanceId) -> Vec2 {
        let enemy = self.enemy(id);
        let slide = enemy.slide.filter(|_| self.blocker(id).is_some());
        slide.map_or(enemy.map_position(), |(_, end)| end)
    }
    /// canBlockEnemies: every operator (2B5C8C4), and an enemy that has a side to block (2B8DBE4).
    pub(crate) fn can_block(&self, id: InstanceId) -> bool {
        self.unit(id).block.sides != 0
    }
    /// blockMode (2B536B8, 2B8E970). No tile says one of its own.
    pub(crate) fn block_mode(&self, id: InstanceId) -> MotionMode {
        match self.is_enemy(id) {
            true => self.enemy(id).motion(),
            // Character.get_blockMode 2B536B8 / TileDynamicPositionController 29C7C54.
            false
                if self.is_character(id)
                    && self
                        .root_tile(id)
                        .is_some_and(|at| self.map().tile(at).rise > 0.1) =>
            {
                MotionMode::Fly
            }
            false => self.unit(id).block.mode,
        }
    }
    /// The attribute counts for one who blocks in the air alone (2BB07F0-D8), and an enemy does not ask for it at
    /// all.
    pub(crate) fn common_block_radius_square(&self, id: InstanceId) -> f32 {
        const GROUND: f32 = f32::from_bits(0x3eff_febd);
        const AIR: f32 = 0.799_951_4;
        if self.block_mode(id) == MotionMode::Walk {
            return GROUND;
        }
        let scale = self.unit(id).get(Attribute::BlockRadiusScale);
        if self.is_enemy(id) || scale.near(Fp::from(1)) {
            return AIR;
        }
        let radius = scale.as_float() * 0.8944;
        radius * radius
    }
    pub(crate) fn common_within_block_range(
        &self,
        owner: InstanceId,
        target: InstanceId,
        shrink: f32,
    ) -> bool {
        self.block_distance(owner, target) <= self.block_radius_square(owner) - shrink
    }
    fn block_distance(&self, owner: InstanceId, target: InstanceId) -> f32 {
        let [[a, b, _], [x, y, _]] = [target, owner].map(|id| self.root_position(id));
        sq(sub((a, b), (x, y)))
    }
    /// CheckBlockableWithoutCheckRange 2B80204.
    pub(crate) fn blockable(&self, owner: InstanceId, enemy: InstanceId) -> bool {
        self.alive(enemy)
            && self.has_combat(enemy)
            && !self.unit(enemy).block_free()
            // _CheckMotionModeBlockable 2B80320.
            && (self.unit(owner).block.any
                || self.enemy(enemy).motion() == self.block_mode(owner))
            && self.meets_block_condition(owner, enemy)
    }
    /// SpecialBlockCondition.CheckBlockable 2BA128C.
    fn meets_block_condition(&self, owner: InstanceId, enemy: InstanceId) -> bool {
        // CheckBuff 27B98F4 of what is enabled.
        let has = |id, key: &String| self.enabled_buffs(id, key, By::Anyone).next().is_some();
        match &self.enemy(enemy).block_condition {
            BlockCondition::None => true,
            BlockCondition::AnyPair(pairs) => {
                let both = |key: &String, id| key.is_empty() || has(id, key);
                let mut pairs = pairs.iter().peekable();
                pairs.peek().is_none() || pairs.any(|[own, by]| both(own, enemy) && both(by, owner))
            }
            BlockCondition::SamePairs(pairs) => pairs
                .iter()
                .all(|[own, by]| has(enemy, own) == has(owner, by)),
            BlockCondition::Tag(tags) => self.has_group_tag(owner, tags),
        }
    }
    /// Character.hasCombat 2B5B3C4 and Enemy.hasCombat 2B7BA98 both test the current mode.
    pub(crate) fn has_combat(&self, id: InstanceId) -> bool {
        self.has_channel(id, Channel::Combat) && !self.unit(id).has(Flag::DisableCombat)
    }
    /// CheckBlockable 2B80034: also of one that `owner` blocks already, which nobody can block again.
    pub(crate) fn takes_blocker(&self, owner: InstanceId, enemy: InstanceId) -> bool {
        self.blocker(enemy).is_none()
            && self.within_block_range(owner, enemy, 0.)
            && self.blockable(owner, enemy)
    }

    /// Character.ChangeBlockMode 2B64810 and ResetBlockMode 2B6496C. A new mode lets go of everybody.
    pub fn change_block_mode(&mut self, id: InstanceId, mode: Option<MotionMode>) {
        let own = || self.running_block(id);
        let mode = mode.unwrap_or_else(own);
        let changed = {
            let block = &mut self.unit_mut(id).block;
            let changed = block.mode != mode;
            block.mode = mode;
            if changed {
                block.old_mode = mode;
            }
            changed
        };
        if changed {
            self.clear_blockees(id);
            self.raise(BuffEvent::OwnerBlockModeChanged, id, Layer::default());
        }
    }
    /// `_blockMode` of the operator `id`.
    fn running_block(&self, id: InstanceId) -> MotionMode {
        let game = self.game().expect("units exist only in a game");
        game.run.squad[self.character(id).data].block.0
    }

    /// FilterUtil.FilterWithVolumne 67ED95C: the nearest first by the distance and the volume that `weigh` gives, as
    /// long as there is room in `free`.
    pub(crate) fn filter_by_volume(
        &self,
        found: impl Iterator<Item = InstanceId>,
        free: i32,
        weigh: impl Fn(InstanceId) -> (f32, i32),
    ) -> Vec<InstanceId> {
        let candidate = |id| {
            let (distance, volume) = weigh(id);
            Candidate {
                uid: self.instance_uid(id),
                distance,
                volume,
                id,
            }
        };
        let mut found: Vec<_> = found.map(candidate).collect();
        select(&mut found, free).collect()
    }

    /// Revalidate blockees and raise the native event when the effective mode changes, including tile height.
    pub(crate) fn update_block_mode(&mut self, id: InstanceId) {
        let mode = self.block_mode(id);
        if std::mem::replace(&mut self.unit_mut(id).block.old_mode, mode) != mode {
            self.clear_blockees(id);
            self.raise(BuffEvent::OwnerBlockModeChanged, id, Layer::default());
        }
    }

    /// The OnTick of what blocks (2B68D70-E30, 2B8D5F4-684): the flags are asked for, not the state.
    pub(crate) fn tick_block(&mut self, id: InstanceId) {
        self.search_blockee(id, false);
    }
    /// SearchBlockeeImmediate 2B61BA0.
    pub(crate) fn search_blockee_at_once(&mut self, id: InstanceId) {
        if self.alive(id) {
            self.search_blockee(id, true);
        }
    }
    /// BlockManager.SearchBlockee 2BB13B8 once its period is over. A forced one in between leaves the period as it is.
    pub(crate) fn common_search_blockee(&mut self, id: InstanceId, force: bool) {
        let uid = self.instance_uid(id);
        let search = &mut self.unit_mut(id).block.search;
        if force {
            search.next();
        } else if !search.due() {
            return;
        }
        let free = self.block_cnt(id) - self.blocked_volume(id);
        // Its search period runs on (2BB14B0).
        let flies = self.block_mode(id) == MotionMode::Fly;
        let stands = || {
            // 2994B2C/4B48: the board overrides the original tile, not a trap's height.
            self.root_tile(id).is_some_and(|at| {
                self.tile(at)
                    .blockable
                    .unwrap_or_else(|| !self.original_highland(at))
            })
        };
        if !self.unit(id).blocks_none() && free > 0 && (flies || stands()) {
            let sides = self.unit(id).block.sides;
            let enemies = if self.remote().dynamic_tree {
                // 2BB16F0-1994. The circle of 2B5CBC4 and 2B8EAF4 knows no BLOCK_RADIUS_SCALE.
                let [x, y, _] = self.root_position(id);
                #[expect(clippy::approx_constant, reason = "the client has .7071 itself")]
                let radius = if flies { 0.8944 } else { 0.7071 };
                self.query_circle((x, y), radius, true)
            } else {
                self.tables().of_type(true).to_vec()
            };
            // In the order of 2BB2744, 2B80034 and 2B80204.
            let enemies = enemies.into_iter().filter(|&enemy| {
                enemy != id
                    && self.unit(enemy).side.bit() & sides != 0
                    && self.takes_blocker(id, enemy)
            });
            let found = self.filter_by_volume(enemies, free, |enemy| {
                let volume = self.enemy(enemy).block_volume();
                (self.block_distance(id, enemy), volume)
            });
            for enemy in found {
                self.add_blockee(id, enemy);
            }
        }
        self.record(Event::Search {
            uid,
            force: force.into(),
        });
    }
    /// AddBlockee 2BB1FD4.
    pub(crate) fn add_blockee(&mut self, owner: InstanceId, enemy: InstanceId) {
        let (uid, enemy_uid) = (self.instance_uid(owner), self.instance_uid(enemy));
        self.try_block(owner, enemy);
        let block = &self.unit(owner).block;
        self.record(Event::Block {
            uid,
            enemy: enemy_uid,
            volume: block.total,
            count: block.list.len(),
        });
    }
    /// It asks for the room and the conditions once more.
    fn try_block(&mut self, owner: InstanceId, enemy: InstanceId) {
        if owner == enemy || !self.has_block_room(owner, enemy) {
            return;
        }
        let [x, y, _] = self.root_position(owner);
        let others = self.blocked_by(owner).into_iter();
        let others: Vec<_> = others.map(|other| self.stable_position(other)).collect();
        let (at, least) = (self.enemy(enemy).map_position(), self.block_least(owner));
        let offset = slot((x, y), at, least, others.into_iter());
        let offset = self.block_offset(owner, offset, enemy);
        if self.register_blocker(owner, enemy, offset) && self.alive(enemy) {
            let own = self.enemy(enemy);
            let own = Blockee {
                enemy,
                object: own.unit.object,
                volume: own.block_volume(),
            };
            let block = &mut self.unit_mut(owner).block;
            block.total += own.volume;
            block.list.push(own);
        }
        self.blockee_changed(owner);
    }
    /// Enemy.RegisterBlocker 2B806EC.
    fn register_blocker(&mut self, owner: InstanceId, enemy: InstanceId, offset: Vec2) -> bool {
        if !self.takes_blocker(owner, enemy) {
            return false;
        }
        self.enemy_mut(enemy).blocker = ObjectPtr::new(self, owner);
        self.blockee_changed(enemy);
        let [x, y, _] = self.root_position(owner);
        self.slide(enemy, add((x, y), offset));
        true
    }
    /// Enemy.UnregisterBlocker 2B80D2C.
    fn unregister_blocker(&mut self, owner: InstanceId, enemy: InstanceId) {
        if self.blocker(enemy) == Some(owner) {
            self.enemy_mut(enemy).blocker = ObjectPtr::NULL;
            self.blockee_changed(enemy);
        }
    }
    /// The pool and then the buffs (2B80834-4C, 2B67F28, 2B8ED4C).
    fn blockee_changed(&mut self, id: InstanceId) {
        self.emit(UnitEvent::BlockeeChanged, id, Arg::Nothing);
        self.raise(BuffEvent::OwnerBlockeeChanged, id, Layer::default());
    }
    /// Enemy._MoveToBlockPosition 2B8097C. The end of any such way, also of one that another has followed,
    /// forgets the one in hand (2B8F688).
    pub(super) fn slide(&mut self, enemy: InstanceId, to: Vec2) {
        let from = self.enemy(enemy).map_position();
        let step = move |battle: &mut Self, part: Fp| {
            let part = part.as_float();
            let at = |from, to| from + (to - from) * part;
            battle.set_position(enemy, (at(from.0, to.0), at(from.1, to.1)));
        };
        let slide = Tween::new(Fp::from(0), Fp::from(1), Fp::from_float(0.2), step);
        let slide = slide.on_stop(move |battle| battle.enemy_mut(enemy).slide = None);
        let slide = self.start_tween(slide);
        self.enemy_mut(enemy).slide = Some((slide, to));
    }

    /// BlockManager.RemoveBlockee 2BB2630, which tells of it whether it had the enemy or not.
    pub(crate) fn remove_blockee(&mut self, owner: InstanceId, enemy: InstanceId) {
        let (uid, enemy_uid) = (self.instance_uid(owner), self.instance_uid(enemy));
        self.forget_blockee(owner, enemy);
        self.unregister_blocker(owner, enemy);
        self.unblocked(owner, uid, enemy_uid);
    }
    /// The end of RemoveBlockee (2BB26A4, 2BB26B8).
    fn unblocked(&mut self, owner: InstanceId, uid: u32, enemy: u32) {
        self.blockee_changed(owner);
        let block = &self.unit(owner).block;
        self.record(Event::Unblock {
            uid,
            enemy,
            volume: block.total,
            count: block.list.len(),
        });
    }
    /// BlockedEnemyManager.Remove 2BB0F28: the first entry alone, and as much as the enemy counts now.
    fn forget_blockee(&mut self, owner: InstanceId, enemy: InstanceId) {
        let own = self.enemy(enemy);
        let (object, volume) = (own.unit.object, own.block_volume());
        let block = &mut self.unit_mut(owner).block;
        let at = block.list.iter().position(|own| own.object == object);
        if let Some(at) = at {
            block.list.remove(at);
            block.total -= volume;
        }
    }
    /// Enemy.ReleaseFromBlocker 2B89B80: with or without a blocker, the way to its place is killed where it is,
    /// after everybody has heard (2B89CD4-D1C).
    pub(crate) fn release_from_blocker(&mut self, enemy: InstanceId) {
        if let Some(owner) = self
            .blocker(enemy)
            .filter(|&owner| self.any_unit(owner).is_some())
        {
            if self.can_block(owner) {
                self.remove_blockee(owner, enemy);
            }
        }
        if let Some((slide, _)) = self.enemy(enemy).slide {
            self.stop_tween(slide);
        }
    }
    /// Enemy.ReleaseBlock 2B82954.
    pub(crate) fn release_block(&mut self, enemy: InstanceId) {
        self.release_from_blocker(enemy);
        if self.can_block(enemy) {
            self.clear_blockees(enemy);
        }
    }
    /// BlockManager.UpdateBlockees 2BB24D0: the last enemy goes (2BB1118) as long as the rest is more than there
    /// was room for at first. Nothing searches for others.
    pub(crate) fn limit_blockees(&mut self, id: InstanceId) {
        let most = self.block_cnt(id);
        while self.blocked_volume(id) > most {
            let Some(last) = self.unit(id).block.list.last().copied() else {
                break;
            };
            match self.blockee(&last) {
                Some(enemy) => self.remove_blockee(id, enemy),
                // An object in its pool, which nobody has blocked.
                None => {
                    let block = &mut self.unit_mut(id).block;
                    block.list.pop();
                    block.total -= last.volume;
                    self.unblocked(id, self.instance_uid(id), 0);
                }
            }
        }
    }
    /// Character.RevalidateBlockees 2B67FC4. As it asks each whether anybody could block it now, none stays.
    pub(crate) fn recheck_blockees(&mut self, id: InstanceId) {
        if self.block_mode(id) == MotionMode::Fly {
            for enemy in self.blocked_by(id) {
                if !self.takes_blocker(id, enemy) {
                    self.remove_blockee(id, enemy);
                }
            }
        }
    }
    /// BlockManager.ClearAllBlockees 2BB2ACC, which also tells of none.
    pub(crate) fn clear_blockees(&mut self, id: InstanceId) {
        let enemies = self.blockee_uids(id);
        if !enemies.is_empty() {
            self.record(Event::UnblockAll {
                uid: self.instance_uid(id),
                enemies,
            });
        }
        // 2BB2AF0-B1C: down the list as it is then, whatever those who hear of it do to it.
        for index in (0..self.unit(id).block.list.len()).rev() {
            let own = self.unit(id).block.list.get(index).copied();
            if let Some(enemy) = own.and_then(|own| self.blockee(&own)) {
                self.unregister_blocker(id, enemy);
            }
        }
        let block = &mut self.unit_mut(id).block;
        block.list.clear();
        block.total = 0;
        self.blockee_changed(id);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_skips_oversize_and_equal_buckets_use_uid() {
        let mut battle = BattleController::new(0);
        let ids: [InstanceId; 4] = std::array::from_fn(|_| {
            battle.allocate(crate::engine::PlayerSide::Default, None, "BObject")
        });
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

    /// 2BFB6C8: the square of a tenth as an f32 is more than 0.01, so this one is too near.
    #[test]
    fn a_place_a_tenth_away_from_another_one_is_too_near() {
        let (x, y) = slot((0., 0.), (0.5, 0.), 0.25, [(0.56, 0.08)].into_iter());
        assert!((x - 0.468_199).abs() < 1e-5 && (y + 0.175_471).abs() < 1e-5);
    }
}
