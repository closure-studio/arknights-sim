//! The service that sorts candidates and takes the first of them (chapter 21 of P5_BATTLE_FRAMEWORK.md).
use super::super::BattleController;
use crate::engine::{Fp, InstanceId};
use crate::entity::BattleSide;
use crate::math::Vec2;
use std::cmp::Ordering;

/// What a kind of sort says of one candidate. The lower comes first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Weights {
    /// It decides before the weight and without steps (85EDA84-AC). Most kinds have none.
    pub prior: Fp,
    pub weight: Fp,
}

/// The unit that a search belongs to or sorts by. A projectile outlives its source, and its selector still reads
/// the object that this was: what the pool has of it, or whichever unit it has become.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reference {
    pub id: Option<InstanceId>,
    pub side: BattleSide,
    pub at: Vec2,
}

/// One FilterType (cs 511395): how it weighs a candidate against the reference, or that it does not want it.
/// `parts::registry` has a line for each.
#[derive(Debug)]
pub(crate) struct Sort {
    pub number: i32,
    pub weigh: fn(&mut BattleController, InstanceId, &Reference) -> Option<Weights>,
}

impl Sort {
    pub const ALL: i32 = 0;

    /// Weights in one step of this count as equal. _GetWeightSmallEnoughGap 2B02084 has a fixed list, which
    /// the names do not follow: 8 and 22 sort by hatred too.
    fn gap(&self) -> Fp {
        match self.number {
            1 | 4 | 6 | 7 | 10 | 11 | 21 | 57 | 69 | 70 | 75 | 76 | 77 | 82 => Fp::from_float(0.1),
            _ => Fp::EN3,
        }
    }
}

impl Weights {
    /// FilterUtil.WeightedTarget.CompareTo 85EDA84: the lower weight first, in steps of `gap`. Two large
    /// weights compare by whole units and then by the steps of the rest, and one of each as they are.
    pub(crate) fn compare(a: Fp, b: Fp, gap: Fp) -> Ordering {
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
}

impl BattleController {
    /// FilterUtil.Filter 2AFCC58: leaves the first `most` of the candidates in `found`, or all of them for ALL.
    /// It asks each that is alive once, in the order in which they come, and puts it before the first one that
    /// does not precede it.
    pub(crate) fn rank(
        &mut self,
        found: &mut Vec<InstanceId>,
        sort: &Sort,
        reference: &Reference,
        most: usize,
    ) {
        let most = match sort.number {
            Sort::ALL => found.len(),
            _ => most,
        };
        let gap = sort.gap();
        let mut queue: Vec<(Weights, u32, InstanceId)> = Vec::new();
        for id in std::mem::take(found) {
            if !self.alive(id) {
                continue;
            }
            let Some(own) = (sort.weigh)(self, id, reference) else {
                continue;
            };
            let uid = self.instance_uid(id);
            let place = queue.iter().position(|(other, other_uid, _)| {
                let order = own.prior.cmp(&other.prior);
                let order = order.then_with(|| Weights::compare(own.weight, other.weight, gap));
                // 27C49B0.
                order.then_with(|| uid.cmp(other_uid)).is_le()
            });
            queue.insert(place.unwrap_or(queue.len()), (own, uid, id));
            queue.truncate(most);
        }
        found.extend(queue.into_iter().map(|(.., id)| id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_compare_in_steps_that_depend_on_their_size() {
        let compare = Weights::compare;
        use Ordering::{Equal, Greater, Less};
        let gap = Fp::from_float(0.1);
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

    /// 2B02084: 14 kinds have the wide step, whatever their names say.
    #[test]
    fn the_step_comes_from_a_list() {
        let gap = |number| {
            let weigh = |_: &mut BattleController, _: InstanceId, _: &Reference| None;
            Sort { number, weigh }.gap().raw_value()
        };
        let wide = (0..83).filter(|&number| gap(number) == 429_496_736);
        let wide: Vec<_> = wide.collect();
        assert_eq!(wide, [1, 4, 6, 7, 10, 11, 21, 57, 69, 70, 75, 76, 77, 82]);
        assert_eq!([gap(8), gap(22), gap(27)], [4_294_967; 3]);
    }
}
