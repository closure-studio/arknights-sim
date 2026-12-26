//! The classes of selector that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use super::options::selector_options;
use super::sort::hp_ratio;
use crate::engine::{
    BattleController, Blackboard, By, Fp, Given, InstanceId, ObjectPtr, OptionsData, Selector,
    SelectorClass, SelectorRef, Sort,
};
use crate::entity::FLAGS;
use crate::math::Vec2;
use crate::parts::sorts;
use crate::read::Rule::Scope;
use crate::read::{Fields, Result};
use std::sync::Arc;

/// Of SourceApplyWay.
const MELEE: u8 = 1;
const RANGED: u8 = 1 << 1;

/// Reads the fields of its class.
pub(crate) type SelectorReader = fn(&mut dyn Fields) -> Result<Arc<dyn SelectorClass>>;

/// The most that a selector finds without a limit (2AB6D2C).
const MOST: i32 = 128;

/// What the data of an AdvancedSelector say.
#[derive(Debug)]
struct Advanced {
    /// `_maxNum`, `_maxTargetKey` and `_maxTargetExtraKey`, if `_limitTargetNum`.
    limit: Option<(i32, String, String)>,
    options: Arc<OptionsData>,
    /// `_targetOptionHookedKeys`: the entries of a board that take the place of those options.
    hooks: Vec<String>,
    ignores_hit_range: bool,
    takes_camouflaged: bool,
    sort: &'static Sort,
    /// `_sortByTauntAtLast`.
    taunt_last: bool,
    excludes_owner: bool,
    from_input: bool,
}

impl Advanced {
    fn read(f: &mut dyn Fields) -> Result<Self> {
        let (limited, most) = (f.truth("_limitTargetNum"), f.whole("_maxNum"));
        let (key, extra) = (f.word("_maxTargetKey"), f.word("_maxTargetExtraKey"));
        // The purpose is that of the ability that resets it.
        let options = selector_options(f, 0);
        let hooks = f.words("_targetOptionHookedKeys");
        let ignores_hit_range = f.truth("_ignoreHitRange");
        let takes_camouflaged = f.truth("_forceIgnoreCamouflage");
        let sort = f.whole("_postFilter").and_then(|number| {
            let rule =
                "require another kind of sort: only 0, 2, 3, 4, 6, 8, 11, 14 and 27 come before P6";
            sorts(number.into()).ok_or_else(|| f.reject("_postFilter", Scope(rule)))
        });
        let taunt_last = f.truth("_sortByTauntAtLast");
        let excludes_owner = f.truth("_excludeOwner");
        let from_input = f.truth("_abilityInputTargetAsSortSource")?;
        let (most, key, extra) = (most?, key?.unwrap_or_default(), extra?.unwrap_or_default());
        Ok(Self {
            limit: limited?.then_some((most, key, extra)),
            options: Arc::new(options?),
            hooks: hooks?,
            ignores_hit_range: ignores_hit_range?,
            takes_camouflaged: takes_camouflaged?,
            sort: sort?,
            taunt_last: taunt_last?,
            excludes_owner: excludes_owner?,
            from_input,
        })
    }

    /// _UpdateTargetOptionsByBlackboard 2AB6E38.
    fn hooked(&self, board: &Blackboard) -> Arc<OptionsData> {
        let hooked = |key: &str| self.hooks.iter().any(|own| own == key) && board.has(key);
        let mut options = self.options.clone();
        let mut change = |key: &str, change: &dyn Fn(&mut OptionsData)| {
            if hooked(key) {
                change(Arc::make_mut(&mut options));
            }
        };
        let truth = |key: &str| board.truth(key) == Some(true);
        change("ignore_target_free", &|own| {
            own.ignore_target_free = truth("ignore_target_free");
        });
        let some = "only_ignore_some_of_target_free_case";
        change(some, &|own| own.only_some = truth(some));
        change("abnormal_flag", &|own| {
            let name = board.text("abnormal_flag");
            let flag = |name: &str| {
                FLAGS
                    .iter()
                    .find(|row| row.name == name)
                    .map(|row| row.flag)
            };
            own.spared.flag = name.and_then(flag);
        });
        options
    }

    /// SetData 2AB6C78.
    fn given(&self, board: &Blackboard) -> Given {
        let most = self.limit.as_ref().map_or(MOST, |(most, key, extra)| {
            let most = board.int(key).unwrap_or(*most);
            most.saturating_add(board.int(extra).unwrap_or(0))
                .clamp(0, MOST)
        });
        Given {
            most: most as usize,
            options: Some(self.hooked(board)),
            ratios: (None, None),
        }
    }

    /// OnPostFilter 2AB7124. Only an ally can be its owner.
    fn post_filter(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) {
        let selector = battle.selector(own);
        let (most, owner) = (selector.given.most, selector.owner.lock(battle));
        // shortcut: a projectile whose source has left takes those it finds by their UID, and not by the kind
        // of its selector; a sort by the last state of the source needs that state kept.
        let Some(owner) = owner else {
            found.truncate(match selector.left {
                Some(_) => most,
                None => 0,
            });
            return;
        };
        if self.excludes_owner && self.options.side == ALLY {
            found.retain(|&id| id != owner);
        }
        // 2AB7418: sorting may use the input, but owner exclusion never does.
        let owner = selector
            .ability
            .as_ref()
            .filter(|_| self.from_input)
            .and_then(|a| battle.input_target(a))
            .unwrap_or(owner);
        if self.taunt_last {
            // 2B021AC.
            battle.rank(found, self.sort, owner, MOST as usize);
            found.sort_by_key(|&id| -battle.unit(id).taunt());
            found.truncate(most);
        } else {
            battle.rank(found, self.sort, owner, most);
        }
    }
}

/// AdvancedProjectileSelector (cs 163520), which finds no units.
#[derive(Debug)]
struct OfProjectiles {
    side: u8,
}
pub(in crate::parts) fn of_projectiles(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let side = f.whole("_targetSide")? as u8;
    Ok(Arc::new(OfProjectiles { side }))
}
impl SelectorClass for OfProjectiles {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: MOST as usize,
            options: None,
            ratios: (None, None),
        }
    }
    /// 2B17208, by whoever is there now: the side of its owner stays the same (2B170C4).
    fn find_projectiles(&self, battle: &BattleController, own: &Selector) -> Vec<ObjectPtr> {
        let (Some(owner), Some(range)) = (own.owner.lock(battle), &own.range) else {
            return Vec::new();
        };
        let sides = battle.unit(owner).side.convert(self.side);
        let mut found = battle.shots();
        found.retain(|ptr| {
            ptr.lock(battle).is_some_and(|id| {
                let shot = battle.shot(id);
                let [x, y, _] = shot.position;
                shot.side.bit() & !sides == 0 && battle.range_holds(range, (x, y))
            })
        });
        found
    }
}

/// SideType ALLY, which `isAlly` compares with.
const ALLY: u8 = 1;

/// AdvancedSelector.
#[derive(Debug)]
struct Plain(Advanced);

pub(in crate::parts) fn advanced(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(Advanced::read(f)?)))
}

impl SelectorClass for Plain {
    fn read_board(&self, board: &Blackboard) -> Given {
        self.0.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.0.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.0.takes_camouflaged
    }
    fn post_filter(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) {
        self.0.post_filter(battle, own, found);
    }
}

/// BlockedOrAdvancedSelector: those that its unit blocks first, and then the others in its range.
#[derive(Debug)]
struct Blocked {
    base: Advanced,
    /// `_limitedMaxTargetNumToBlockedCnt`, with the least that its block count then counts as: one, or none
    /// with `_allowZeroBlockCntLimit` (2BF911C).
    least: Option<i32>,
}

pub(in crate::parts) fn blocked_or_advanced(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f);
    let limited = f.truth("_limitedMaxTargetNumToBlockedCnt");
    let zero = f.truth("_allowZeroBlockCntLimit");
    let least = i32::from(!zero?);
    Ok(Arc::new(Blocked {
        base: base?,
        least: limited?.then_some(least),
    }))
}

impl SelectorClass for Blocked {
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    /// DoFindTargets_DISPOSE 2AC5EC0. It asks those that it blocks in their order for nothing but
    /// ValidateTarget (2AC6460), neither for the conditions nor for the range, and sorts only the others.
    fn find_targets(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let selector = battle.selector_mut(own);
        selector.taken.clear();
        let mut most = selector.given.most;
        let owner = selector.owner.lock(battle)?;
        if let Some(least) = self.least {
            most = most.min(battle.block_cnt(owner).max(least) as usize);
        }
        // No enemy blocks.
        let blocks = battle.alive(owner) && !battle.is_enemy(owner);
        let blocked = blocks.then(|| battle.character(owner).blocked.clone());
        for id in blocked.unwrap_or_default() {
            if battle.selector(own).taken.len() >= most {
                break;
            }
            if self.validates(battle, own, id) {
                battle.selector_mut(own).taken.push(id);
            }
        }
        // 2AC66A4.
        if battle.selector(own).taken.len() < most {
            let mut others = battle.search_range(own, at).unwrap_or_default();
            self.base.post_filter(battle, own, &mut others);
            battle.selector_mut(own).taken.extend(others);
        }
        let taken = &mut battle.selector_mut(own).taken;
        taken.truncate(most);
        Some(std::mem::take(taken))
    }
    /// ValidateTarget 2AC86BC and 2AC7710.
    fn validates(&self, battle: &mut BattleController, own: &SelectorRef, id: InstanceId) -> bool {
        let valid = battle.common_validates(own, id);
        let selector = battle.selector(own);
        let options = selector.options.as_ref();
        valid
            && options.is_some_and(|options| options.still_free(battle, id))
            && !selector.taken.contains(&id)
    }
}

/// SecondaryFilterAdvancedSelector: whom it prefers beside the order.
#[derive(Debug)]
struct Preferring {
    base: Advanced,
    first: Preference,
}

/// `_secondaryFilter`.
#[derive(Debug)]
enum Preference {
    /// changeableMotionMode is FLY.
    Flyer,
    /// Its applyWay has this SourceApplyWay.
    Way(u8),
    /// It has the tag `_filterTag` (slot 101).
    Tagged(String),
    /// It has the buff `_buffKey`, from this source with `_filterBuffSource`, or `_withoutThisBuff` has not.
    Buffed {
        key: String,
        sourced: bool,
        without: bool,
    },
}

pub(in crate::parts) fn secondary_filter(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f);
    let (tag, key) = (f.word("_filterTag"), f.word("_buffKey"));
    let (sourced, without) = (f.truth("_filterBuffSource"), f.truth("_withoutThisBuff"));
    let tile = f.word("_excludeEnemyInRootTileAtFirst")?;
    if tile.is_some_and(|key| !key.is_empty()) {
        let rule =
            Scope("require an empty string: this check of the enemies on a tile comes with P6");
        return Err(f.reject("_excludeEnemyInRootTileAtFirst", rule));
    }
    let first = match f.whole("_secondaryFilter")? {
        0 => Preference::Flyer,
        1 => Preference::Way(RANGED),
        2 => Preference::Tagged(tag?.unwrap_or_default()),
        3 => Preference::Buffed {
            key: key?.unwrap_or_default(),
            sourced: sourced?,
            without: without?,
        },
        5 => Preference::Way(MELEE),
        _ => {
            let rule = Scope("require 0, 1, 2, 3 or 5: the pairs of buffs come with P6");
            return Err(f.reject("_secondaryFilter", rule));
        }
    };
    Ok(Arc::new(Preferring { base: base?, first }))
}

impl Preference {
    /// _CheckSecondFilter 2B19B58.
    fn takes(&self, battle: &BattleController, owner: InstanceId, id: InstanceId) -> bool {
        match self {
            Self::Flyer => !battle.on_ground(id),
            // Loading admits it only for those who search for enemies.
            Self::Way(way) => {
                let actual = if battle.is_enemy(id) {
                    battle.enemy(id).way
                } else {
                    battle
                        .channel(id, crate::engine::ability::Channel::Attack)
                        .map_or(0, |a| battle.apply_way(&a))
                };
                actual & way != 0
            }
            // Enemy.CheckHasFilterTag 2B7F9D0. No operator has one (2B66304).
            Self::Tagged(tag) => battle.is_enemy(id) && battle.enemy(id).tags.contains(tag),
            Self::Buffed {
                key,
                sourced,
                without,
            } => {
                let by = match sourced {
                    true => By::Only(Some(owner)),
                    false => By::Anyone,
                };
                battle.enabled_buffs(id, key, by).next().is_some() != *without
            }
        }
    }
}

impl SelectorClass for Preferring {
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    /// OnPostFilter 2B19364. It leaves its owner in, and swaps those that it prefers forward, which mixes up
    /// the others (2B1956C-F0). With room for one alone that is the first of them, as natively (2B196D0).
    fn post_filter(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) {
        let selector = battle.selector(own);
        let (most, owner) = (selector.given.most, selector.owner.lock(battle));
        let Some(owner) = owner else {
            found.clear();
            return;
        };
        battle.rank(found, self.base.sort, owner, MOST as usize);
        let mut passed = 0;
        for index in 0..found.len() {
            if self.first.takes(battle, owner, found[index]) {
                found.swap(passed, index);
                passed += 1;
            }
        }
        if self.base.taunt_last {
            found.sort_by_key(|&id| -battle.unit(id).taunt());
        }
        found.truncate(most);
    }
}

/// AdvancedSelectorWithinHpRatio and AdvancedSelectorWithinHpRatioInBb: those whose share of HP lies between
/// the two.
#[derive(Debug)]
struct WithinHpRatio {
    base: Advanced,
    /// `_filerMaxHp`, as native has it, and `_filterMinHp`.
    most: Option<Bound>,
    least: Option<Bound>,
    /// The second class compares with a tolerance (2ABE970), the first without (2ABE3B4).
    near: bool,
}

#[derive(Debug)]
struct Bound {
    ratio: f32,
    /// The entry of the board that takes its place.
    key: Option<String>,
    /// Whether the ratio itself is out.
    open: bool,
}

impl Bound {
    /// _Init 2ABE644.
    fn on(&self, board: &Blackboard) -> Fp {
        let given = self.key.as_ref().and_then(|key| board.number(key));
        Fp::from_float(given.unwrap_or(self.ratio))
    }
}

pub(in crate::parts) fn within_hp_ratio(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f);
    let (asks_most, most) = (f.truth("_filerMaxHp"), f.real("_maxHpRatio"));
    let open = f.truth("_maxHpExcludeEqual");
    let (asks_least, least) = (f.truth("_filterMinHp"), f.real("_minHpRatio"));
    let bound = |ratio, open| Bound {
        ratio,
        key: None,
        open,
    };
    let (most, least) = (bound(most?, open?), bound(least?, false));
    Ok(Arc::new(WithinHpRatio {
        base: base?,
        most: asks_most?.then_some(most),
        least: asks_least?.then_some(least),
        near: false,
    }))
}

pub(in crate::parts) fn within_hp_ratio_of_board(
    f: &mut dyn Fields,
) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f);
    let mut bound = |[asks, ratio, loads, key, open]: [&'static str; 5]| {
        let (asks, ratio, loads) = (f.truth(asks), f.real(ratio), f.truth(loads));
        let (key, open) = (f.word(key), f.truth(open));
        let key = key?.unwrap_or_default();
        let bound = Bound {
            ratio: ratio?,
            key: loads?.then_some(key),
            open: open?,
        };
        Ok(asks?.then_some(bound))
    };
    let most = bound([
        "_filerMaxHp",
        "_maxHpRatio",
        "_loadMaxHpRatioFromBb",
        "_maxHpBlackboardKey",
        "_maxHpExcludeEqual",
    ]);
    let least = bound([
        "_filterMinHp",
        "_minHpRatio",
        "_loadMinHpRatioFromBb",
        "_minHpBlackboardKey",
        "_minHpExcludeEqual",
    ]);
    Ok(Arc::new(WithinHpRatio {
        base: base?,
        most: most?,
        least: least?,
        near: true,
    }))
}

impl SelectorClass for WithinHpRatio {
    fn read_board(&self, board: &Blackboard) -> Given {
        let on = |bound: &Option<Bound>| bound.as_ref().map(|bound| bound.on(board));
        Given {
            ratios: (on(&self.most), on(&self.least)),
            ..self.base.given(board)
        }
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    /// ValidateTarget 2ABE310, 2ABE8CC.
    fn validates(&self, battle: &mut BattleController, own: &SelectorRef, id: InstanceId) -> bool {
        if !battle.common_validates(own, id) {
            return false;
        }
        let (most, least) = battle.selector(own).given.ratios;
        let ratio = hp_ratio(battle, id);
        let within = |low: Fp, high: Fp, bound: &Option<Bound>| {
            let open = bound.as_ref().is_some_and(|bound| bound.open);
            match (open, self.near) {
                (true, true) => low.below(high),
                (true, false) => low < high,
                (false, true) => low.at_most(high),
                (false, false) => low <= high,
            }
        };
        most.is_none_or(|most| within(ratio, most, &self.most))
            && least.is_none_or(|least| within(least, ratio, &self.least))
    }
    fn post_filter(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) {
        self.base.post_filter(battle, own, found);
    }
}

/// SelfSelector: its own unit, without a range.
#[derive(Debug)]
struct Itself;

pub(in crate::parts) fn itself(_: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Itself))
}

impl SelectorClass for Itself {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 1,
            options: None,
            ratios: (None, None),
        }
    }
    fn find_targets(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        _: Vec2,
    ) -> Option<Vec<InstanceId>> {
        Some(
            battle
                .selector(own)
                .owner
                .lock(battle)
                .into_iter()
                .collect(),
        )
    }
}
