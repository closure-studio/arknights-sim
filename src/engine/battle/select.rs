use super::BattleController;
use crate::engine::{Flag, Fp, InstanceId};
use crate::entity::{Attribute, Limit, Order, Preference, Reach, Selector, Spared, TargetSide};
use crate::math::within;
use std::cmp::Ordering;

/// FilterUtil.WeightedTarget.CompareTo 85EDA84: the lower weight first, in steps of `gap`. Two large
/// weights compare by whole units and then by the steps of the rest, and one of each as they are.
fn compare(a: Fp, b: Fp, gap: Fp) -> Ordering {
    let floor = |weight: Fp| Fp::from(weight.as_int());
    let size = |weight: Fp| weight.max(-weight).cmp(&Fp::from(1_000_000));
    let (a, b) = match (size(a), size(b)) {
        (Ordering::Less, Ordering::Less) => (floor(a / gap), floor(b / gap)),
        (Ordering::Greater, Ordering::Greater) if floor(a) == floor(b) => {
            (floor((a - floor(a)) / gap), floor((b - floor(b)) / gap))
        }
        (Ordering::Greater, Ordering::Greater) => (floor(a), floor(b)),
        _ => (a, b),
    };
    if a.near(b) {
        Ordering::Equal
    } else {
        a.cmp(&b)
    }
}

impl BattleController {
    /// The targets that `selector` finds for the unit `id`, in the order in which a cast reaches them.
    pub(crate) fn select(&self, id: InstanceId, selector: &Selector) -> Vec<InstanceId> {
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
        let source = self.unit(id).side;
        // Only a heal has its own side as the target side.
        let heals = matches!(rules.side, TargetSide::Same);
        // 2B25648-5C asks isTargetFree of another side only, and isHiddenToAlly 27B5858 lets an operator of
        // its own be found that is invincible because it sleeps.
        let hidden = |target: InstanceId| {
            let unit = self.unit(target);
            match unit.side == source {
                true => unit.has(Flag::Invincible) && !unit.has(Flag::Doze),
                false => {
                    unit.is_target_free(Spared::NONE)
                        || self.is_motion_target_free(target, Spared::NONE, self.on_ground(id))
                }
            }
        };
        let found = self.tables().all().iter().copied().filter(|&target| {
            let unit = self.unit(target);
            rules.side.admits(source, unit.side)
                && !targets.contains(&target)
                && self.alive(target)
                && !hidden(target)
                // 2B25728-50.
                && !(unit.side == source && unit.has(Flag::AllyTargetFree))
                // 2B25814-2C.
                && !(heals && unit.has(Flag::HealFree))
                && (!rules.ground_only || self.on_ground(target))
                && self.reaches(id, &selector.reach, target)
        });
        let keyed = found.filter_map(|target| {
            let prior = self.prior(target, rules.order);
            Some((prior, self.weight(target, rules.order)?, target))
        });
        let gap = rules.order.gap();
        let mut found: Vec<_> = keyed.collect();
        found.sort_by(|a, b| {
            let prior = a.0.cmp(&b.0);
            let weight = prior.then_with(|| compare(a.1, b.1, gap));
            // 27C49B0.
            weight.then_with(|| self.instance_uid(a.2).cmp(&self.instance_uid(b.2)))
        });
        if let Some(first) = &rules.first {
            // 2B1956C-F0 swaps those that pass forward, which mixes up the others.
            let mut passed = 0;
            for index in 0..found.len() {
                if self.passes(found[index].2, first) {
                    found.swap(passed, index);
                    passed += 1;
                }
            }
        }
        let free = most - targets.len();
        targets.extend(found.into_iter().map(|(.., target)| target).take(free));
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
    /// The `priorWeight` of a filter, which decides before its weight and without steps
    /// (85EDA84-AC).
    fn prior(&self, id: InstanceId, order: Order) -> Fp {
        match order {
            Order::FlyerThenHatred => Fp::from(i32::from(self.on_ground(id))),
            Order::DefenceThenHatred => -self.unit(id).get(Attribute::Def),
            Order::MassThenHatred => -Fp::from(self.unit(id).mass_level()),
            Order::Hatred | Order::LowestHpRatio | Order::Oldest => Fp::from(0),
        }
    }
    /// `None` for a unit that the order leaves out.
    fn weight(&self, id: InstanceId, order: Order) -> Option<Fp> {
        Some(match order {
            Order::Hatred
            | Order::FlyerThenHatred
            | Order::DefenceThenHatred
            | Order::MassThenHatred => {
                // 2B04AC4-AE8.
                if self.is_enemy(id) {
                    let game = self.game().expect("units exist only in a game");
                    -self.enemy(id).hatred(game.stage())
                } else {
                    -self.character(id).hatred()
                }
            }
            // 2B03E78, 27B2FE4.
            Order::LowestHpRatio => {
                let unit = self.unit(id);
                let full = Fp::from(1);
                let ratio = (unit.hp / unit.max_hp()).clamp(Fp::from(0), full);
                return ratio.below(full).then_some(ratio);
            }
            Order::Oldest => Fp::from(0),
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_compare_in_steps_that_depend_on_their_size() {
        use Ordering::{Equal, Greater, Less};
        let gap = Order::Hatred.gap();
        let taunt = Fp::from(100_000_000);
        for (a, b, plain, taunted) in [
            // Both 20 steps.
            (2.08, 2.01, Equal, Equal),
            (2.12, 2.01, Greater, Greater),
            // The step is a little more than a tenth, so 2 is 19 steps; as a large weight it is two
            // units and none.
            (2.0, 1.95, Equal, Greater),
        ] {
            let (a, b) = (Fp::from_float(a), Fp::from_float(b));
            assert_eq!(compare(a, b, gap), plain, "{a:?} {b:?}");
            assert_eq!(compare(a - taunt, b - taunt, gap), taunted, "{a:?} {b:?}");
        }
        // Next to a weight that is not large, or that is exactly at the limit, nothing is a step.
        let limit = Fp::from(1_000_000);
        let half = Fp::from_float(0.05);
        assert_eq!(compare(limit + half, limit - half, gap), Greater);
        assert_eq!(compare(limit, limit - half, gap), Greater);
        assert_eq!(compare(-taunt, half, gap), Less);
        assert_eq!(compare(limit, limit - Fp::from_raw(42_949), gap), Equal);
    }
}
