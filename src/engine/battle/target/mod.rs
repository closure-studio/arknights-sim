//! Whom a unit can target (chapters 20 and 21 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::{Flag, Fp, InstanceId};
use crate::entity::{Limit, Preference, Reach, Selector, Spared};
use crate::math::within;

mod options;
mod sort;
pub(crate) use options::{OptionsData, TargetOptions};
pub(crate) use sort::{Sort, Weights};

impl BattleController {
    /// The targets that `selector` finds for the unit `id`, in the order in which a cast reaches them.
    pub(crate) fn select(&mut self, id: InstanceId, selector: &Selector) -> Vec<InstanceId> {
        let rules = &selector.rules;
        let most = match rules.limit {
            Limit::Most(most) => most,
            Limit::Blocks => self.block_cnt(id).max(1) as usize,
        };
        // Native takes blocked enemies without re-checking side or range (2AC5EC0, 2B2608C), but
        // skips an invincible one (2ABDF1C). The rest comes from the range (2AC66A4-6794). An enemy
        // holds no one (admission rule 21).
        let mut targets = Vec::new();
        if rules.blocked_first && !self.is_enemy(id) {
            let blocked = self.character(id).blocked.iter().copied();
            targets.extend(
                blocked
                    .filter(|&held| !self.unit(held).invincible())
                    .take(most),
            );
        }
        if targets.len() == most {
            return targets;
        }
        let options = TargetOptions::bind(rules.options.clone(), self, id);
        let found = self.tables().all().iter().copied().filter(|&target| {
            !targets.contains(&target)
                && self.alive(target)
                && options.verify(self, target)
                // SelectorTrigger.Validator 2B49858. isHiddenToAlly 27B5858 leaves out one of its own that
                // is invincible, unless it only sleeps.
                && !(self.unit(target).side == self.unit(id).side
                    && self.unit(target).has(Flag::Invincible)
                    && !self.unit(target).has(Flag::Doze))
                && self.reaches(id, &selector.reach, target)
        });
        let mut found: Vec<_> = found.collect();
        self.rank(&mut found, rules.sort, id, 128);
        if let Some(first) = &rules.first {
            // 2B1956C-F0 swaps those that pass forward, which mixes up the others.
            let mut passed = 0;
            for index in 0..found.len() {
                if self.passes(found[index], first) {
                    found.swap(passed, index);
                    passed += 1;
                }
            }
        }
        let free = most - targets.len();
        targets.extend(found.into_iter().take(free));
        targets
    }
    /// isStillMotionTargetFreeWithImmuneFlag 27B55F0 for a source that `walks`. An operator compares its block
    /// mode, which is WALK (2B67C98).
    pub(crate) fn is_motion_target_free(
        &self,
        id: InstanceId,
        spared: Spared,
        walks: bool,
    ) -> bool {
        let flags = &self.unit(id).attributes.flags;
        flags.has_beside(Flag::MotionTargetFree, spared) && self.on_ground(id) != walks
    }
    /// Whether Entity.changeableMotionMode is WALK, as that of an operator is.
    pub(crate) fn on_ground(&self, id: InstanceId) -> bool {
        !self.is_enemy(id) || self.enemy(id).ground
    }
    /// CharacterData.profession of an operator.
    pub(crate) fn profession(&self, id: InstanceId) -> i32 {
        let game = self.game().expect("units exist only in a game");
        game.run.squad[self.character(id).card].profession
    }
    /// SecondaryFilterAdvancedSelector._CheckSecondFilter 2B19B58.
    fn passes(&self, id: InstanceId, first: &Preference) -> bool {
        match first {
            Preference::Flyer => !self.on_ground(id),
            // Only an operator prefers these, and all its targets are enemies.
            Preference::Ranged => self.enemy(id).ranged,
            // Enemy.CheckHasFilterTag 2B7F9D0.
            Preference::Tagged(tag) => self.enemy(id).tags.iter().any(|own| **own == **tag),
        }
    }
    /// Entity.hatred: that of an enemy is computed anew (2B7A124), an operator's was with its last change
    /// (2B5AC0C).
    pub(crate) fn hatred(&self, id: InstanceId) -> Fp {
        if self.is_enemy(id) {
            let game = self.game().expect("units exist only in a game");
            self.enemy(id).hatred(game.stage())
        } else {
            self.character(id).hatred()
        }
    }
    pub(super) fn reaches(&self, id: InstanceId, reach: &Reach, target: InstanceId) -> bool {
        let [x, y, _] = self.root_position(id);
        let [a, b, _] = self.root_position(target);
        let body = self.unit(target).body;
        let radius = body.expect("a run with a squad loads every body").radius;
        match reach {
            Reach::Circle(reach) => within((x, y), (a, b), reach + radius),
            Reach::Tiles(tiles) => {
                let (dx, dy) = (a - x, b - y);
                let (col, row) = match self.unit(id).direction {
                    0 => (dy, -dx),
                    1 => (dx, dy),
                    2 => (-dy, dx),
                    3 => (-dx, -dy),
                    _ => unreachable!(),
                };
                // Box2D polygon skin expands each box by twice linearSlop.
                let r = radius + 0.01;
                tiles.iter().any(|&(i, j)| {
                    let a = ((i - col).abs() - 0.5).max(0.);
                    let b = ((j - row).abs() - 0.5).max(0.);
                    a * a + b * b <= r * r
                })
            }
        }
    }
}
