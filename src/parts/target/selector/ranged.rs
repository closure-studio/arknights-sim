use super::{ALLY, MOST, basic_options, range_options};
use crate::engine::{
    BattleController, Blackboard, Given, InstanceId, OptionsData, Selector, SelectorClass,
    SelectorRef,
};
use crate::math::{EPS, Vec2};
use crate::parts::target::options::PROFESSIONS;
use crate::read::{Fields, Result};
use std::sync::Arc;

#[derive(Debug)]
struct Blocked {
    options: Arc<OptionsData>,
    most: usize,
}

/// EmptyRangeSelector 2AFE8EC: keep its geometry but admit neither motion mode.
#[derive(Debug)]
struct Empty;
impl SelectorClass for Empty {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 0,
            options: Some(Arc::new(basic_options(0, (false, false), 0))),
            ratios: (None, None),
        }
    }
}
pub(in crate::parts) fn empty(_: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Empty))
}

/// BlockedSelector.Reset 2AF8BA0: both sides, all motion and all three categories.
pub(in crate::parts) fn blocked(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let mut options = basic_options(3, (true, true), 7);
    options.advanced = true;
    options.ignore_target_free = true; // BlockedSelector.get_ignoreTargetFree 2AF87FC.
    let most = f.whole("_maxTargetNum")?;
    Ok(Arc::new(Blocked {
        options: Arc::new(options),
        most: usize::try_from(most).unwrap_or(MOST as usize),
    }))
}
impl SelectorClass for Blocked {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: self.most,
            options: Some(self.options.clone()),
            ratios: (None, None),
        }
    }
    fn contains_target(&self, b: &BattleController, s: &Selector, id: InstanceId) -> bool {
        s.owner.lock(b).is_some_and(|owner| {
            b.is_enemy(owner) && b.blocker(owner) == Some(id) || b.blocked_by(owner).contains(&id)
        })
    }
    /// 2AF8F30: a combat enemy's blocker precedes the enemies it blocks itself.
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        _: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let owner = b.selector(s).owner.lock(b)?;
        let mut found = Vec::new();
        if b.alive(owner) && (!b.is_enemy(owner) || b.in_combat(owner)) {
            if let Some(first) = b
                .is_enemy(owner)
                .then(|| b.blocker(owner))
                .flatten()
                .filter(|&id| self.validates(b, s, id))
            {
                found.push(first);
            }
            for id in b.blocked_by(owner) {
                if found.len() >= self.most {
                    break;
                }
                if !found.contains(&id) && self.validates(b, s, id) {
                    found.push(id);
                }
            }
        }
        Some(found)
    }
    /// 2AF9AC0 deliberately skips only the side test.
    fn validates(&self, b: &mut BattleController, s: &SelectorRef, id: InstanceId) -> bool {
        b.common_validates(s, id)
            && b.selector(s)
                .options
                .as_ref()
                .is_some_and(|o| o.verify_any_side(b, id))
            && !b.unit(id).invincible()
    }
}

#[derive(Debug)]
struct Random {
    options: Arc<OptionsData>,
    count: i32,
    exclude: bool,
    append: bool,
    blocked: bool,
}
pub(in crate::parts) fn blocked_random(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_random(f, true)
}
pub(in crate::parts) fn random(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_random(f, false)
}
fn read_random(f: &mut dyn Fields, blocked: bool) -> Result<Arc<dyn SelectorClass>> {
    let mut options = range_options(f)?;
    let data = Arc::make_mut(&mut options);
    data.ignore_heal_free = f.truth("_ignoreHealFree")?;
    let mask = f.mask("_professionMask", PROFESSIONS)?;
    if f.truth("_needProfessionMask")? {
        data.professions = mask;
    }
    Ok(Arc::new(Random {
        blocked,
        options,
        count: f.whole("_selectNum")?,
        exclude: f.truth("_excludeSelf")?,
        append: f.truth("_alwaysAppendSelf")?,
    }))
}
impl SelectorClass for Random {
    fn read_board(&self, board: &Blackboard) -> Given {
        Given {
            most: board.int("max_target").unwrap_or(self.count).max(0) as usize,
            options: Some(self.options.clone()),
            ratios: (None, None),
        }
    }
    fn validates(&self, b: &mut BattleController, s: &SelectorRef, id: InstanceId) -> bool {
        b.common_validates(s, id)
            && (!self.blocked
                || b.selector(s)
                    .options
                    .as_ref()
                    .is_some_and(|o| o.still_free(b, id)))
    }
    /// 2B17C74: shuffle the prefix even when every candidate fits, append self afterwards.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let selector = b.selector(s);
        let owner = selector.owner.lock(b);
        if self.exclude {
            if let Some(i) = found.iter().position(|&id| Some(id) == owner) {
                found.remove(i);
            }
        }
        let most = selector.given.most;
        if let Some(owner) = owner.filter(|&o| self.blocked && b.is_character(o) && b.alive(o)) {
            for id in b.blocked_by(owner) {
                if !found.contains(&id) && self.validates(b, s, id) {
                    found.push(id);
                }
            }
        }
        let count = most.min(found.len());
        b.random_imp().shuffle(found, count);
        found.truncate(count);
        if let Some(id) = owner.filter(|id| self.append && !found.contains(id)) {
            found.push(id);
        }
    }
}

#[derive(Debug)]
struct FilteredChain {
    options: Arc<OptionsData>,
    count: i32,
    prefix: bool,
    extra: bool,
    sort: &'static crate::engine::Sort,
}

pub(in crate::parts) fn filtered_chain(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let mut options = range_options(f)?;
    let data = Arc::make_mut(&mut options);
    data.ignore_heal_free = f.truth("_ignoreHealFree")?;
    data.ignore_ally_free = f.truth("_ignoreAllyTargetFree")?;
    let sort = crate::parts::sorts(f.whole("_filterType")?.into()).ok_or_else(|| {
        f.reject(
            "_filterType",
            crate::read::Rule::Scope("require a registered FilterType"),
        )
    })?;
    Ok(Arc::new(FilteredChain {
        options,
        sort,
        count: f.whole("_maxTarget")?,
        prefix: f.truth("_useChainPrefix")?,
        extra: f.truth("_useAdditionalTargetCount")?,
    }))
}
impl SelectorClass for FilteredChain {
    fn read_board(&self, board: &Blackboard) -> Given {
        let (key, extra) = if self.prefix {
            ("chain.max_target", "chain.extra_value")
        } else {
            ("max_target", "extra_value")
        };
        let count = board.int(key).unwrap_or(self.count);
        let extra = if self.extra {
            board.int(extra).unwrap_or(0)
        } else {
            0
        };
        Given {
            most: count.wrapping_add(extra).max(1) as usize,
            options: Some(self.options.clone()),
            ratios: (None, None),
        }
    }
    fn validates(&self, b: &mut BattleController, s: &SelectorRef, id: InstanceId) -> bool {
        b.common_validates(s, id) && !b.selector(s).taken.contains(&id)
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        b.selector_mut(s).taken.clear();
        // 2AFC524–674: the first range query runs, but only the tile's character seeds the chain.
        b.search_range(s, at)?;
        let tile = crate::stage::GridPosition::from_vector_position(at.0, at.1);
        let Some(mut last) = b.bottom(tile) else {
            return Some(vec![]);
        };
        let by = b.selector_owner(b.selector(s))?;
        b.selector_mut(s).taken.push(last);
        while b.selector(s).taken.len() < b.selector(s).given.most {
            let mut candidates = b
                .search_range(s, b.ability_position(last))
                .unwrap_or_default();
            b.rank(&mut candidates, self.sort, &by, 1);
            let Some(&next) = candidates.first() else {
                break;
            };
            b.selector_mut(s).taken.push(next);
            last = next;
        }
        Some(std::mem::take(&mut b.selector_mut(s).taken))
    }
}

#[derive(Debug)]
struct Chained {
    options: Arc<OptionsData>,
    count: i32,
    prefix: bool,
    exclude: bool,
    repeat: bool,
}
pub(in crate::parts) fn chained(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Chained {
        options: range_options(f)?,
        count: f.whole("_maxTarget")?,
        prefix: f.truth("_useChainPrefix")?,
        exclude: f.truth("_excludeOwner")?,
        repeat: f.truth("_fixAllowRepetitionIfNoTarget")?,
    }))
}
impl SelectorClass for Chained {
    /// 2AFAF88, 2AFB400: the initial target is selected before the hop limit is consulted.
    fn read_board(&self, board: &Blackboard) -> Given {
        let key = if self.prefix {
            "chain.max_target"
        } else {
            "max_target"
        };
        Given {
            most: board.int(key).unwrap_or(self.count).max(1) as usize,
            options: Some(self.options.clone()),
            ratios: (None, None),
        }
    }
    /// 2AFB190, 2AFA904: only an exhausted neighbourhood permits returning to earlier targets.
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        mut at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let selector = b.selector(s);
        let most = selector.given.most;
        let exclude = selector
            .owner
            .lock(b)
            .filter(|_| self.exclude && self.options.side == ALLY);
        let mut chosen = Vec::new();
        while chosen.len() < most {
            let mut candidates = b.search_range(s, at)?;
            if !chosen.is_empty() {
                candidates.retain(|&id| Some(id) != exclude);
            }
            let repeat = self.repeat && candidates.iter().all(|id| chosen.contains(id));
            let mut best = None;
            let mut distance = f32::INFINITY;
            for id in candidates {
                if !b.alive(id) || chosen.contains(&id) && (!repeat || chosen.last() == Some(&id)) {
                    continue;
                }
                let (x, y) = b.ability_position(id);
                let d = (x - at.0) * (x - at.0) + (y - at.1) * (y - at.1);
                let preferred = |old| {
                    b.hatred(id).above(b.hatred(old))
                        || b.hatred(id).near(b.hatred(old))
                            && b.instance_uid(id) < b.instance_uid(old)
                };
                if d < distance - EPS || (d - distance).abs() <= EPS && best.is_some_and(preferred)
                {
                    distance = d;
                    best = Some(id);
                }
            }
            let Some(next) = best else { break };
            chosen.push(next);
            at = b.ability_position(next);
        }
        Some(chosen)
    }
}
