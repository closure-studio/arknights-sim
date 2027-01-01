//! The classes of selector that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use super::options::selector_options;
use super::sort::hp_ratio;
use crate::engine::{
    BattleController, Blackboard, By, Fp, Given, InstanceId, ObjectPtr, OptionsData, Selector,
    SelectorClass, SelectorRef, Sort,
};
use crate::entity::{AbilityEvent, AbilityRef, FLAGS};
use crate::math::{EPS, Vec2};
use crate::parts::sorts;
use crate::read::Rule::{Abilities, Scope};
use crate::read::{Fields, Result};
use crate::sort::legacy_sort;
use std::cmp::Ordering;
use std::sync::Arc;

pub(in crate::parts) mod linked;
pub(in crate::parts) mod ranged;
pub(crate) use ranged::chain_with_validators;
pub(in crate::parts) mod sandbox;
pub(in crate::parts) mod sfsui;

/// Of SourceApplyWay.
pub(in crate::parts) const MELEE: u8 = 1;
pub(in crate::parts) const RANGED: u8 = 1 << 1;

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
        Self::with_options(f, false, None)
    }

    fn with_options(
        f: &mut dyn Fields,
        always_ignore: bool,
        fixed_sort: Option<&'static Sort>,
    ) -> Result<Self> {
        let (limited, most) = (f.truth("_limitTargetNum"), f.whole("_maxNum"));
        let (key, extra) = (f.word("_maxTargetKey"), f.word("_maxTargetExtraKey"));
        // The purpose is that of the ability that resets it.
        let options = selector_options(f, 0);
        let hooks = f.words("_targetOptionHookedKeys");
        let ignores_hit_range = if always_ignore {
            f.ignore(crate::read::Unused::Native, &["_ignoreHitRange"]);
            Ok(true)
        } else {
            f.truth("_ignoreHitRange")
        };
        let takes_camouflaged = f.truth("_forceIgnoreCamouflage");
        let sort = if let Some(sort) = fixed_sort {
            f.ignore(crate::read::Unused::Native, &["_postFilter"]);
            Ok(sort)
        } else {
            f.whole("_postFilter").and_then(|number| {
                sorts(number.into())
                    .ok_or_else(|| f.reject("_postFilter", Abilities("not registered")))
            })
        };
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
        let (most, owner) = (selector.given.most, battle.selector_owner(selector));
        let Some(owner) = owner else {
            found.clear();
            return;
        };
        if self.excludes_owner && self.options.side == ALLY {
            found.retain(|&id| Some(id) != owner.id);
        }
        // 2AB7418: sorting may use the input, but owner exclusion never does.
        let by = selector
            .ability
            .as_ref()
            .filter(|_| self.from_input)
            .and_then(|a| battle.input_target(a))
            .map_or(owner, |id| battle.reference(id));
        if self.taunt_last {
            // 2B021AC.
            battle.rank(found, self.sort, &by, MOST as usize);
            found.sort_by_key(|&id| -battle.unit(id).taunt());
            found.truncate(most);
        } else {
            battle.rank(found, self.sort, &by, most);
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
        let mut found = battle.enumerate_shots();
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

/// TokenOrHostSelector 2B42024 limits before the buff test. The advanced class limits after it.
#[derive(Debug)]
struct Related {
    advanced: Option<Advanced>,
    upgrade: Option<Upgrade>,
    limit: usize,
    range: bool,
    buff: Option<(String, bool)>,
}
fn read_related(
    f: &mut dyn Fields,
    advanced: Option<Advanced>,
    upgrade: Option<Upgrade>,
) -> Result<Arc<dyn SelectorClass>> {
    let (limit, range) = if advanced.is_some() {
        (128, f.truth("_checkInRange")?)
    } else {
        let n = f.whole("_maxTargetNum")?;
        (usize::try_from(n).unwrap_or(128), false)
    };
    let buff = if f.truth("_checkBuff")? {
        Some((
            f.word("_buffKey")?.unwrap_or_default(),
            f.truth("_isExcluded")?,
        ))
    } else {
        f.ignore(crate::read::Unused::Native, &["_buffKey", "_isExcluded"]);
        None
    };
    Ok(Arc::new(Related {
        advanced,
        upgrade,
        limit,
        range,
        buff,
    }))
}
pub(in crate::parts) fn related(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_related(f, None, None)
}
pub(in crate::parts) fn advanced_related(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f)?;
    read_related(f, Some(base), None)
}

/// NecromancerUpgradeTokenSelector 2B11FB4: it sorts and limits instead of its base.
#[derive(Debug)]
struct Upgrade {
    /// The ability whose queue of tiles it reads.
    queue: String,
    stack: String,
}
/// That ability from the first lookup that finds it until the next Reset (m_tileQueue 2B11BF4, 2B11E20).
#[derive(Clone)]
struct Queued(Option<AbilityRef>);

pub(in crate::parts) fn upgrade(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    f.member(
        "_necromancerUpgradeFilterType",
        &[("MORPHS", 0)],
        Scope("require MORPHS"),
    )?;
    if !f.truth("_useOtherSelectorQueue")? {
        // Nothing calls PushTileIntoQueue 2B11F14, so a queue of its own would stay empty.
        return Err(f.reject("_useOtherSelectorQueue", Scope("require another queue")));
    }
    let upgrade = Upgrade {
        queue: f.word("_selectorAbilityName")?.unwrap_or_default(),
        stack: f.word("_stackBuffKey")?.unwrap_or_default(),
    };
    let base = Advanced::with_options(f, false, sorts(0))?;
    read_related(f, Some(base), Some(upgrade))
}

impl Upgrade {
    fn trigger(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
    ) -> Option<crate::stage::GridPosition> {
        use super::tile::necromancer::{has_queue, next_tile};
        let bound = b.selector(s).own.get::<Queued>().0.clone();
        let ability = bound.or_else(|| {
            let owner = b.selector(s).owner.lock(b)?;
            let found = b.named_ability(owner, &self.queue)?;
            has_queue(b, &found).then_some(found)
        })?;
        b.selector_mut(s).own.get_mut::<Queued>().0 = Some(ability.clone());
        next_tile(b, &ability)
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        // 2B12054: an entry goes even if there is nothing to sort.
        let trigger = self.trigger(b, s);
        if found.len() >= 2 {
            let count = found.len();
            b.random_imp().shuffle(found, count);
            // 2B1265C, 2B12418.
            found.sort_by_key(|&id| {
                let near = trigger.zip(b.root_tile(id)).map_or(2, |(at, own)| {
                    match (at.row - own.row).abs() + (at.col - own.col).abs() {
                        0 => 0,
                        1 => 1,
                        _ => 2,
                    }
                });
                (b.stack_of(id, &self.stack, By::Anyone, false), near)
            });
        }
        found.truncate(b.selector(s).given.most);
    }
}

impl SelectorClass for Related {
    fn can_exclude(&self) -> bool {
        self.advanced.is_some()
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.advanced.as_ref().map_or(
            Given {
                most: self.limit,
                options: None,
                ratios: (None, None),
            },
            |a| a.given(board),
        )
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        _: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let selector = b.selector(s);
        let Some(owner) = selector.owner.lock(b).filter(|&id| b.is_character(id)) else {
            return Some(vec![]);
        };
        let mut found = b
            .token_or_host(owner)
            .filter(|&id| {
                !self.range
                    || selector
                        .range
                        .as_ref()
                        .is_none_or(|r| b.range_holds(r, b.ability_position(id)))
            })
            .take(self.limit)
            .filter(|&id| {
                self.buff.as_ref().is_none_or(|(key, excluded)| {
                    b.enabled_buffs(id, key, By::Anyone).next().is_some() != *excluded
                })
            })
            .collect();
        self.post_filter(b, s, &mut found);
        Some(found)
    }
    fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) -> Given {
        if self.upgrade.is_some() {
            match state.find_mut::<Queued>() {
                Some(queued) => queued.0 = None,
                None => state.add(Queued(None)),
            }
        }
        self.read_board(board)
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        if let Some(upgrade) = &self.upgrade {
            upgrade.post_filter(b, s, found);
        } else if let Some(base) = &self.advanced {
            base.post_filter(b, s, found);
        }
    }
}
#[derive(Debug)]
struct Tagged {
    base: Advanced,
    tag: Option<String>,
    tags: Vec<String>,
    except: bool,
    key: Option<String>,
    keys: Vec<String>,
    exclude: bool,
    any: bool,
    from: bool,
    host: bool,
}
pub(in crate::parts) fn tagged(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_tagged(f, false)
}
/// AdvancedSelectorWithTagAndBuffKeyIgnoredHitRange.get_ignoreHitRange 2B1F24C.
pub(in crate::parts) fn tagged_ignored(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_tagged(f, true)
}
fn read_tagged(f: &mut dyn Fields, ignore: bool) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Tagged {
        base: Advanced::with_options(f, ignore, None)?,
        tag: f.word("_filterTag")?,
        tags: f.words("_filterTagList")?,
        except: f.truth("_tagExcluded")?,
        key: f.word("_buffKey")?,
        keys: f.words("_buffs")?,
        exclude: f.truth("_buffKeyExcluded")?,
        any: f.truth("_checkOrInsteadOfAnd")?,
        from: f.truth("_filterBuffSource")?,
        host: f.truth("_filterTokenHost")?,
    }))
}
impl SelectorClass for Tagged {
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    /// ConditionFilter 2AC1358. The OR list has its own source check, not _CheckBuff's host gate.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let owner = b.selector(s).owner.lock(b);
        let by = if self.from {
            By::Only(owner)
        } else {
            By::Anyone
        };
        found.retain(|&id| {
            if self
                .tag
                .as_ref()
                .is_some_and(|tag| b.has_group_tag(id, std::slice::from_ref(tag)) == self.except)
            {
                return false;
            }
            if !self.tags.is_empty() && b.has_group_tag(id, &self.tags) == self.except {
                return false;
            }
            let has = |key: &String| b.enabled_buffs(id, key, by).next().is_some();
            let check = |key: &String| {
                if self.host
                    && !owner.is_some_and(|o| {
                        b.is_character(o)
                            && b.is_character(id)
                            && b.character_data(id).is_token()
                            && b.character_data(o).is_token()
                            && b.character_data(id).linked == b.character_data(o).linked
                    })
                {
                    return false;
                }
                has(key) != self.exclude
            };
            self.key.as_ref().is_none_or(check)
                && (self.keys.is_empty()
                    || if self.any {
                        self.keys.iter().any(has) != self.exclude
                    } else {
                        self.keys.iter().all(check)
                    })
        });
        self.base.post_filter(b, s, found);
    }
}

/// AdvancedSelector.
#[derive(Debug)]
struct Plain(Advanced, Filter);
#[derive(Debug)]
enum Filter {
    Basic,
    ElementBreak(bool),
    LastFirst,
    CreatedTag(super::Comparison, bool, String),
    Sandbox(sandbox::Filter),
    OwnerTile(Option<(super::Comparison, i32)>),
    Enemy(EnemyOptions),
    Mass(super::Comparison, Fp),
    Height(bool),
    Buildable(i32),
    NoVisionBehind,
    Abnormal {
        flags: Vec<crate::entity::Flag>,
        exclude: bool,
        immune: bool,
    },
    Name(String),
    /// The board key with the only instance UID that stays.
    Uid(String),
    OwnerPosition,
    GlobalBuff(String),
    Healable(String),
    Caused {
        recorder: String,
        limit: usize,
        characters: bool,
    },
    Blocker,
    Extra {
        count: i32,
        random: bool,
    },
}

/// m_enemyKey.
#[derive(Clone)]
struct EnemyKey(String);
#[derive(Debug)]
struct EnemyOptions {
    levels: i32,
    motion: i32,
    way: i32,
    none: bool,
    /// `_enemyKey`, and whether `_filterEnemyKeyMode` is Exclude.
    key: Option<(String, bool)>,
    mode: Option<i32>,
    tag: Option<String>,
    buff: Option<(String, bool)>,
    no_combat: bool,
    visible: bool,
    immune: Option<(crate::entity::Flag, bool)>,
    can_block: bool,
    /// `_checkReachableToOwner`, with `_avoidObstacleLike`.
    reach: Option<bool>,
}

pub(super) fn enemy_matches(
    b: &BattleController,
    id: InstanceId,
    levels: i32,
    motion: i32,
    way: i32,
    none: bool,
) -> bool {
    if !b.is_enemy(id) {
        return false;
    }
    let enemy = b.enemy(id);
    levels & (1 << enemy.level_type) != 0
        && motion & if b.on_ground(id) { 1 } else { 2 } != 0
        && (none && enemy.way == 0 || i32::from(enemy.way) & way != 0)
}

/// Trap.CheckHasFilterTag 2BC2E98 adds its own tags to the character rule.
pub(in crate::parts) fn has_tag(b: &BattleController, id: InstanceId, tag: &str) -> bool {
    if b.is_enemy(id) {
        b.enemy(id).tags.iter().any(|own| own == tag)
    } else {
        b.character_data(id)
            .token
            .as_ref()
            .is_some_and(|t| t.filter_tags.iter().any(|own| own == tag))
    }
}

pub(in crate::parts) fn enemy_options(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f)?;
    for key in ["_filterUnbalance", "_filterEnemyMassLevel"] {
        if f.truth(key)? {
            return Err(f.reject(key, Scope("require an additional enemy filter (P6)")));
        }
    }
    f.ignore(
        crate::read::Unused::Native,
        &["_massCompareType", "_massLevel"],
    );
    let modes = [("Include", 0), ("Exclude", 1)];
    let key = if f.truth("_filterByEnemiesKey")? {
        let own = f.word("_enemyKey")?.unwrap_or_default();
        let rule = Scope("require to include or exclude the key");
        Some((own, f.member("_filterEnemyKeyMode", &modes, rule)? == 1))
    } else {
        let unused = ["_filterEnemyKeyMode", "_enemyKey"];
        f.ignore(crate::read::Unused::Native, &unused);
        None
    };
    // 2ABAE4C-2ABAE84: `_filterNotInUnbalance` only turns the immunity test around.
    let inverted = f.truth("_filterNotInUnbalance")?;
    let immune = super::options::switched_flag(f, "_filterAbnormalImmune", "_abnormalFlagImmune")?
        .map(|flag| (flag, inverted));
    let options = EnemyOptions {
        key,
        immune,
        levels: f.whole("_enemyLevelMask")?,
        motion: f.whole("_motionMask")?,
        way: f.whole("_applyWay")?,
        none: f.truth("_allowNoneApplyWay")?,
        mode: f
            .truth("_filterByEnemiesMode")?
            .then_some(f.whole("_enemyMode")?),
        tag: f
            .truth("_filterByEnemiesTag")?
            .then_some(f.word("_enemyTag")?.unwrap_or_default()),
        buff: f.truth("_filterBuff")?.then_some((
            f.word("_buffKey")?.unwrap_or_default(),
            f.truth("_buffKeyExcluded")?,
        )),
        no_combat: f.truth("_excludeInCombat")?,
        visible: f.truth("_excludeDisappeared")?,
        can_block: f.truth("_checkOwnerCanBlockEnemy")?,
        reach: if f.truth("_checkReachableToOwner")? {
            Some(f.truth("_avoidObstacleLike")?)
        } else {
            f.ignore(crate::read::Unused::Native, &["_avoidObstacleLike"]);
            None
        },
    };
    Ok(Arc::new(Plain(base, Filter::Enemy(options))))
}

#[derive(Debug)]
struct StackCount {
    base: Advanced,
    key: String,
    count: i32,
    minimum: bool,
    missing: bool,
    source: bool,
    op: super::Comparison,
}
#[derive(Clone)]
pub(crate) struct Count(pub i32);
pub(in crate::parts) fn stack_count(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(StackCount {
        base: Advanced::read(f)?,
        key: f.word("_buffKey")?.unwrap_or_default(),
        count: f.whole("_buffStackcount")?,
        minimum: f.truth("_keepMinistAsCnt")?,
        missing: f.truth("notCheckContainsBuff")?,
        source: f.truth("_checkBuffSource")?,
        op: super::Comparison::read(f, "_compareType")?,
    }))
}
impl SelectorClass for StackCount {
    fn can_exclude(&self) -> bool {
        true
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        let state = &mut b.selector_mut(s).own;
        *state = Default::default();
        state.add(Count(self.count));
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        if !self.key.is_empty() {
            let by = if self.source {
                By::Only(b.selector(s).owner.lock(b))
            } else {
                By::Anyone
            };
            let stack = |b: &BattleController, id| b.stack_of(id, &self.key, by, false);
            // 2AB9FF0 compares against an unsigned maximum before the ordinary filter.
            if self.minimum {
                let min = found.iter().map(|&id| stack(b, id)).min().unwrap_or(-1);
                b.selector_mut(s).own.get_mut::<Count>().0 = min;
            }
            let count = b.selector(s).own.get::<Count>().0;
            found.retain(|&id| {
                (self.missing || b.enabled_buffs(id, &self.key, By::Anyone).next().is_some())
                    && self.op.test(Fp::from(stack(b, id)), Fp::from(count))
            });
        }
        self.base.post_filter(b, s, found);
    }
}

/// AdvancedSelectorClemnt: buffs that a candidate needs or must not have, and tiles that its shots leave alone.
#[derive(Debug)]
struct Clemnt {
    base: Advanced,
    /// `_buffKey` and `_excludeBuffKey`, each with whether only the owner's counts.
    needs: (String, bool),
    refuses: (String, bool),
    shot: String,
}
pub(in crate::parts) fn clemnt(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Clemnt {
        base: Advanced::read(f)?,
        needs: (
            f.word("_buffKey")?.unwrap_or_default(),
            f.truth("_filterBuffSource")?,
        ),
        refuses: (
            f.word("_excludeBuffKey")?.unwrap_or_default(),
            f.truth("_filterExcludeBuffSource")?,
        ),
        shot: f.word("_sameGridBanProjectileKey")?.unwrap_or_default(),
    }))
}
impl SelectorClass for Clemnt {
    fn can_exclude(&self) -> bool {
        true
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    /// 2AB8134: 2AB81E4, 2AB8360 and 2AB84DC, each only with a key.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let owner = b.selector(s).owner.lock(b);
        for ((key, own), held) in [(&self.needs, true), (&self.refuses, false)] {
            if !key.is_empty() {
                let by = if *own { By::Only(owner) } else { By::Anyone };
                found.retain(|&id| b.enabled_buffs(id, key, by).next().is_some() == held);
            }
        }
        if let Some(owner) = owner.filter(|_| !self.shot.is_empty()) {
            for ptr in b.managed_shots(owner).clone() {
                if let Some(id) = ptr.lock(b).filter(|&id| *b.shot(id).data.key == *self.shot) {
                    let [x, y, _] = b.shot(id).position;
                    let at = crate::stage::GridPosition::from_vector_position(x, y);
                    found.retain(|&id| b.grid(id) != at);
                }
            }
        }
        self.base.post_filter(b, s, found);
    }
}

#[derive(Clone, Debug)]
struct Created(Fp, Fp);

pub(in crate::parts) fn created_tag(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::CreatedTag(
            super::Comparison::read(f, "_compareWithOwnerCreatedTime")?,
            f.truth("_tagExcluded")?,
            f.word("_filterTag")?.unwrap_or_default(),
        ),
    )))
}

pub(in crate::parts) fn secondary_ex(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    if f.whole("_secondaryFilterEx")? != 0 {
        return Err(f.reject(
            "_secondaryFilterEx",
            Scope("require INSERT_THE_LAST_AT_FRONT"),
        ));
    }
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::LastFirst)))
}

pub(in crate::parts) fn element_break(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::ElementBreak(f.truth("_CheckNotInElementBreak")?),
    )))
}

pub(in crate::parts) fn advanced(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::Basic)))
}
pub(in crate::parts) fn from_owner(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::OwnerPosition)))
}
pub(in crate::parts) fn by_uid(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let key = f.word("_blackboardKey")?.unwrap_or_default();
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::Uid(key))))
}
/// 2B1D0A8 overrides the getter, not the serialized field.
pub(in crate::parts) fn ignore_hit_range(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::with_options(f, true, None)?,
        Filter::Basic,
    )))
}
pub(in crate::parts) fn owner_tile(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let mass = if f.truth("_filterEnemyMassLevel")? {
        Some((
            super::Comparison::read(f, "_massLevelCondType")?,
            f.whole("_massLevelToCompare")?,
        ))
    } else {
        f.ignore(
            crate::read::Unused::Native,
            &["_massLevelCondType", "_massLevelToCompare"],
        );
        None
    };
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::OwnerTile(mass))))
}
pub(in crate::parts) fn no_vision_behind(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::NoVisionBehind)))
}
pub(in crate::parts) fn buildable(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let kind = f.member(
        "_buildableType",
        super::options::BUILDABLE,
        Scope("require a buildable type"),
    )?;
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::Buildable(kind))))
}
pub(in crate::parts) fn mass(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::Mass(
            super::Comparison::read(f, "_condType")?,
            Fp::from(f.whole("_massLevel")?),
        ),
    )))
}
pub(in crate::parts) fn height(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let high = f.member(
        "_heightType",
        &[("LOWLAND", 0), ("HIGHLAND", 1)],
        Scope("require lowland or highland"),
    )? == 1;
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::Height(high))))
}
pub(in crate::parts) fn abnormal(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let filter = Filter::Abnormal {
        flags: super::options::abnormal_flags(f)?,
        exclude: f.truth("_abnormalFlagExcluded")?,
        immune: f.truth("_filterAbnormalImmune")?,
    };
    Ok(Arc::new(Plain(Advanced::read(f)?, filter)))
}
pub(in crate::parts) fn by_id(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::Name(f.word("_filterID")?.unwrap_or_default()),
    )))
}
/// Kalts2Selector: who cannot be healed is no target, except Mon3tr.
pub(in crate::parts) fn kalts2(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::Healable(f.word("_mon3terId")?.unwrap_or_default()),
    )))
}
pub(in crate::parts) fn caused_damage(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::Caused {
            recorder: f.word("_damageRecorderBuffKey")?.unwrap_or_default(),
            limit: f.whole("_maxTargetNum")?.max(0) as usize,
            characters: f.truth("_characterOnly")?,
        },
    )))
}
pub(in crate::parts) fn global_buff(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(
        Advanced::read(f)?,
        Filter::GlobalBuff(f.word("_buffKey")?.unwrap_or_default()),
    )))
}
pub(in crate::parts) fn blocker(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Plain(Advanced::read(f)?, Filter::Blocker)))
}
pub(in crate::parts) fn extra_target(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f)?;
    let count = f.whole("_additionalNum")?;
    let random = f.truth("_randomSelectTarget")?;
    Ok(Arc::new(Plain(base, Filter::Extra { count, random })))
}

impl SelectorClass for Plain {
    // AdvancedSelector inherits TargetSelector.ValidateTile (2B26288), not its unit filter.
    fn validates_tile(
        &self,
        _: &BattleController,
        _: &Selector,
        _: crate::stage::GridPosition,
    ) -> bool {
        true
    }
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        let mut given = self.0.given(board);
        if matches!(self.1, Filter::Extra { .. }) {
            given.ratios.0 = board.number("prob").map(Fp::from_float);
        }
        given
    }
    fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) -> Given {
        // 2ABA9A0
        if let Filter::Enemy(EnemyOptions {
            key: Some((own, _)),
            ..
        }) = &self.1
        {
            let key = EnemyKey(board.text("enemy_key").unwrap_or(own).to_owned());
            match state.find_mut::<EnemyKey>() {
                Some(own) => *own = key,
                None => state.add(key),
            }
        }
        self.read_board(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.0.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.0.takes_camouflaged
    }
    // 2AC1E94: capture both keys at Reset, not when candidates arrive.
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        if matches!(self.1, Filter::CreatedTag(..)) {
            let owner = b.selector(s).owner.lock(b).expect("created time owner");
            let keys = Created(
                b.unit(owner).created,
                Fp::from(b.instance_uid(owner) as i32),
            );
            let state = &mut b.selector_mut(s).own;
            *state = Default::default();
            state.add(keys);
        }
    }
    /// 2AFEDC8: a current blocker is taken directly, even outside the range.
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let selector = b.selector(s);
        let most = selector.given.most;
        let first = selector
            .owner
            .lock(b)
            .filter(|&id| matches!(self.1, Filter::Blocker) && b.is_enemy(id))
            .and_then(|id| b.blocker(id));
        if matches!(self.1, Filter::Blocker) && most <= usize::from(first.is_some()) {
            return Some(first.into_iter().collect());
        }
        // 2AB91E4: whatever place is asked for.
        let at = match self.1 {
            Filter::OwnerPosition => b.ability_position(b.selector(s).owner.lock(b)?),
            _ => at,
        };
        let mut found = b.search_range(s, at)?;
        // 2B0E870: whatever the options say of heal-free targets.
        if let Filter::Healable(spared) = &self.1 {
            found.retain(|&id| {
                !b.unit(id).has(crate::entity::Flag::HealFree) || b.unit_key(id) == spared
            });
        }
        self.post_filter(b, s, &mut found);
        if let Some(first) = first {
            found.retain(|&id| id != first);
            found.insert(0, first);
            found.truncate(most);
        }
        Some(found)
    }
    fn post_filter(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) {
        // 2B1A038, 2B1A2E8: duplicate the last ranked candidate before the final limit.
        if matches!(self.1, Filter::LastFirst) {
            let selector = battle.selector(own);
            let Some(owner) = battle.selector_owner(selector) else {
                found.clear();
                return;
            };
            let most = selector.given.most;
            if self.0.excludes_owner && self.0.options.side == ALLY {
                found.retain(|&id| Some(id) != owner.id);
            }
            battle.rank(found, self.0.sort, &owner, MOST as usize);
            if self.0.taunt_last {
                found.sort_by_key(|&id| -battle.unit(id).taunt());
            }
            if let Some(&last) = found.last() {
                found.insert(0, last);
            }
            found.truncate(most);
            return;
        }
        // 2B209F0: the global additions pass TargetOptions, not the physical range.
        if let Filter::GlobalBuff(key) = &self.1 {
            let selector = battle.selector(own);
            let Some(owner) = battle.selector_owner(selector) else {
                found.clear();
                return;
            };
            if self.0.excludes_owner && self.0.options.side == ALLY {
                found.retain(|&id| Some(id) != owner.id);
            }
            let most = selector.given.most;
            let has =
                |b: &BattleController, id| b.enabled_buffs(id, key, By::Anyone).next().is_some();
            if let Some(options) = &selector.options {
                for id in battle.aura_units() {
                    if !found.contains(&id) && options.verify(battle, id) && has(battle, id) {
                        found.push(id);
                    }
                }
            }
            // 2B021AC / 2B20E1C: stable buff-first pass after ordinary ranking.
            battle.rank(found, self.0.sort, &owner, MOST as usize);
            found.sort_by_key(|&id| !has(battle, id));
            found.truncate(most);
            return;
        }
        if let Filter::Sandbox(filter) = &self.1 {
            return filter.apply(&self.0, battle, own, found);
        }
        // 2ABA534, 2AC1F7C: both run before the ordinary limit.
        if let Filter::ElementBreak(exclude) = self.1 {
            found.retain(|&id| battle.unit(id).ep.recovering != exclude);
        }
        if let Filter::CreatedTag(op, exclude, tag) = &self.1 {
            let Created(time, uid) = *battle.selector(own).own.get::<Created>();
            found.retain(|&id| {
                let t = battle.unit(id).created;
                (op.test(t, time)
                    || t.near(time) && op.test(Fp::from(battle.instance_uid(id) as i32), uid))
                    && has_tag(battle, id, tag) != *exclude
            });
        }
        // 2ABEBC8: without a number in the board of its ability nobody goes.
        if let Filter::Uid(key) = &self.1 {
            let ability = battle.selector(own).ability.as_ref();
            let board = ability.map(|a| battle.board(Some(&battle.ability(a).board)));
            let uid = board.and_then(|board| board.text(key)?.trim().parse::<u32>().ok());
            if let Some(uid) = uid.filter(|_| !key.is_empty()) {
                found.retain(|&id| battle.instance_uid(id) == uid);
            }
        }
        // 2ABE14C: case-sensitive Object.name.Contains, before sorting or capping.
        if let Filter::Name(key) = &self.1 {
            found.retain(|&id| battle.unit_key(id).contains(key));
        }
        // 2AB7CA0: a missing candidate tile bypasses only the tile check, not enemy mass.
        if let Filter::OwnerTile(mass) = &self.1 {
            if let Some(owner) = battle
                .selector(own)
                .owner
                .lock(battle)
                .filter(|&id| battle.alive(id))
            {
                let root = battle.root_tile(owner);
                found.retain(|&id| {
                    battle.root_tile(id).is_none_or(|tile| Some(tile) == root)
                        && mass.as_ref().is_none_or(|(op, limit)| {
                            !battle.is_enemy(id)
                                || op.test(Fp::from(battle.unit(id).mass_level()), Fp::from(*limit))
                        })
                });
            }
        }
        // 2ABFF48 / 2AC00A4: offset the live position before rounding to a grid.
        if let Filter::NoVisionBehind = self.1 {
            found.retain(|&id| {
                let (x, y) = battle.ability_position(id);
                let (dx, dy) = crate::math::DIRECTIONS
                    .get(battle.unit(id).direction as usize)
                    .copied()
                    .unwrap_or_default();
                let rear = crate::stage::GridPosition::from_vector_position(x - dx, y - dy);
                !battle.on_map(rear) || battle.tile(rear).conditions & 8 != 0
            });
        }
        // AdvancedSelectorWithBuildableType 2ABA2A8: equality, not mask intersection.
        if let Filter::Buildable(kind) = self.1 {
            found.retain(|&id| {
                battle
                    .root_tile(id)
                    .is_some_and(|t| battle.tile(t).buildable == kind)
            });
        }
        // 2ABEDF4–2ABF084: compare only enemies, before the base sort and limit.
        if let Filter::Mass(op, limit) = &self.1 {
            found.retain(|&id| {
                battle.is_enemy(id) && op.test(Fp::from(battle.unit(id).mass_level()), *limit)
            });
        }
        if let Filter::Height(high) = self.1 {
            found.retain(|&id| {
                battle
                    .root_tile(id)
                    .is_some_and(|t| battle.tile(t).highland == high)
            });
        }
        if let Filter::Abnormal {
            flags,
            exclude,
            immune,
        } = &self.1
        {
            found.retain(|&id| {
                let unit = battle.unit(id);
                flags.is_empty()
                    || flags.iter().any(|&flag| {
                        if *immune {
                            unit.attributes.flags.immune(flag)
                        } else {
                            unit.has(flag)
                        }
                    }) != *exclude
            });
        }
        // 2AC0D08: roll even on an empty search, before filtering full-HP candidates.
        if let Filter::Extra { count, random } = self.1 {
            let selector = battle.selector(own);
            let Some(by) = battle.selector_owner(selector) else {
                found.clear();
                return;
            };
            let mut most = selector.given.most;
            let prob = selector.given.ratios.0.unwrap_or_default().as_float();
            if self.0.limit.is_some() && battle.random_imp().dice(prob).hit {
                most = most.saturating_add_signed(count as isize);
            }
            battle.rank(
                found,
                self.0.sort,
                &by,
                if random { MOST as usize } else { most },
            );
            if random && !found.is_empty() {
                let head = found.remove(0);
                battle.rank(
                    found,
                    sorts(14).expect("RANDOM"),
                    &by,
                    most.saturating_sub(1),
                );
                found.insert(0, head);
            }
            return;
        }
        // 2ABA9E0 removes non-enemies and filters before the ordinary sort and limit.
        if let Filter::Enemy(o) = &self.1 {
            let selector = battle.selector(own);
            let owner = selector.owner.lock(battle);
            // 2ABB12C: only a character can.
            let blocker = owner.filter(|&owner| battle.is_character(owner));
            let goal = owner.map(|owner| battle.grid(owner));
            found.retain(|&id| {
                if !enemy_matches(battle, id, o.levels, o.motion, o.way, o.none) {
                    return false;
                }
                let enemy = battle.enemy(id);
                // 2ABAC5C-2ABAC78
                let named = o.key.as_ref().is_none_or(|(_, exclude)| {
                    let key = selector.own.find::<EnemyKey>();
                    key.is_some_and(|key| battle.unit_key(id) == key.0) != *exclude
                });
                named
                    && o.mode.is_none_or(|m| m == battle.unit(id).mode as i32)
                    && o.tag.as_ref().is_none_or(|tag| enemy.tags.contains(tag))
                    && (!o.visible || enemy.state() != Some(crate::entity::EnemyState::Disappear))
                    && o.buff.as_ref().is_none_or(|(k, exclude)| {
                        battle
                            .enabled_buffs(id, k, crate::engine::By::Anyone)
                            .next()
                            .is_some()
                            != *exclude
                    })
                    && (!o.no_combat || !battle.in_combat(id))
                    && o.immune.is_none_or(|(flag, inverted)| {
                        battle.unit(id).attributes.flags.immune(flag) == inverted
                    })
                    // 2ABAD94-2ABADF4: by the motion of its data, whatever it does now.
                    && o.reach.is_none_or(|avoid| {
                        goal.is_some_and(|to| {
                            let from = battle.grid(id);
                            battle.stage().reachable(enemy.motion, from, to, avoid)
                        })
                    })
                    // 2ABB140, 2ABB1A0.
                    && (!o.can_block
                        || blocker.is_some_and(|by| {
                            battle.blockable(by, id) && battle.has_block_room(by, id)
                        }))
            });
        }
        self.0.post_filter(battle, own, found);
        // 2B1E09C: after the ordinary sort and limit.
        if let Filter::Caused {
            recorder,
            limit,
            characters,
        } = &self.1
        {
            if *characters {
                found.retain(|&id| battle.is_character(id));
            }
            let owner = battle.selector(own).owner.lock(battle);
            if let Some(owner) = owner.filter(|&id| battle.is_enemy(id)) {
                by_caused_damage(battle, owner, recorder, found, *limit, |_| false);
            }
        }
    }
}

/// Comparators 2B22A08 and 2B1E740: the damage that the buff `recorder` of the owner has noted, then taunt and
/// hatred. Without the buff there is neither an order nor a limit.
fn by_caused_damage(
    b: &BattleController,
    owner: InstanceId,
    recorder: &str,
    found: &mut Vec<InstanceId>,
    limit: usize,
    low: impl Fn(InstanceId) -> bool,
) {
    let Some(buff) = b.enabled_buffs(owner, recorder, By::Anyone).next() else {
        return;
    };
    let board = b.unit(owner).buffs.board(buff.uid);
    found.sort_by_key(|&id| {
        let damage = if b.is_character(id) {
            b.fp(board, &b.instance_uid(id).to_string(), 0.)
        } else {
            Fp::default()
        };
        (
            low(id),
            std::cmp::Reverse((damage, b.unit(id).taunt(), b.hatred(id))),
        )
    });
    found.truncate(limit);
}

// 2ABB6BC: ListSet<Entity> keeps the object itself, not an allocation UID.
#[derive(Clone, Default)]
struct Succeeded(Vec<InstanceId>);

#[derive(Debug)]
pub(in crate::parts) struct ExcludeSucceeded(pub bool);
impl ExcludeSucceeded {
    // 3141BF4: only the matching selector owns a success list.
    fn targets<'a>(
        &self,
        b: &'a mut BattleController,
        a: &AbilityRef,
    ) -> Option<&'a mut Succeeded> {
        let s = b.ability_selector(a)?;
        b.selector_mut(&s).own.find_mut()
    }
    fn clear(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(cache) = self.targets(b, a) {
            cache.0.clear();
        }
    }
}
impl crate::engine::ability::BehaviourClass for ExcludeSucceeded {
    // 3141F94: the skill's object is enabled before attachment.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, _: usize, event: AbilityEvent) {
        if event == AbilityEvent::Attached {
            self.clear(b, a);
        }
    }
    // 314201C/2074
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, _: usize) {
        if self.0 {
            self.clear(b, a);
        }
    }
    // 3142168, 2ABB664
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        _: usize,
        target: Option<InstanceId>,
    ) {
        let Some(cache) = self.targets(b, a) else {
            return;
        };
        if let Some(id) = target.filter(|id| !cache.0.contains(id)) {
            cache.0.push(id);
        }
    }
}

#[derive(Debug)]
pub(crate) struct ValidatorFilter {
    pub base: Arc<dyn SelectorClass>,
    pub settings: Vec<(crate::engine::Validator, bool, bool)>,
    pub exclude_succeeded: bool,
}
impl SelectorClass for ValidatorFilter {
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.read_board(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range()
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged()
    }
    // 2ABB574–5C4: retry the entire range search once, even if the cache was empty.
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let mut found = b.search_range(s, at)?;
        self.post_filter(b, s, &mut found);
        if self.exclude_succeeded && found.is_empty() {
            b.selector_mut(s).own.get_mut::<Succeeded>().0.clear();
            return self.base.find_targets(b, s, at);
        }
        Some(found)
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        // 2ABB490–4C4: exclude before the base sort and limit, including VerifyTarget.
        if let Some(cache) = b.selector(s).own.find::<Succeeded>() {
            found.retain(|id| !cache.0.contains(id));
        }
        self.base.post_filter(b, s, found);
    }
    /// 2B20370: Reset, not a later SetData, initializes the nested validators.
    fn bound(&self, b: &mut BattleController, s: &SelectorRef) {
        let empty = Blackboard::default();
        let board = b
            .selector(s)
            .ability
            .as_ref()
            .map_or(&empty, |a| b.board(Some(&b.ability(a).board)));
        let mut checks = crate::engine::Checks::new();
        for (v, _, _) in &self.settings {
            v.set_data(board, &mut checks);
        }
        let own = &mut b.selector_mut(s).own;
        if let Some(previous) = own.find_mut::<crate::engine::Checks>() {
            *previous = checks;
        } else {
            own.add(checks);
            // 2ABB314: Awake, not a subsequent validator Reset.
            if self.exclude_succeeded {
                own.add(Succeeded::default());
            }
        }
    }
    /// 2B20690: side bypass and expected result belong to each entry separately.
    fn validates(&self, b: &mut BattleController, s: &SelectorRef, id: InstanceId) -> bool {
        if !b.common_validates(s, id) {
            return false;
        }
        let owner = b.selector(s).owner.lock(b);
        let bind = |b: &BattleController, options| {
            Some(crate::engine::TargetOptions::bind(options, b, owner?))
        };
        let mut checks = std::mem::take(b.selector_mut(s).own.get_mut::<crate::engine::Checks>());
        let ok = self.settings.iter().all(|(v, expected, ignore)| {
            b.checks_take(v, &mut checks, &bind, owner, id, *ignore) == *expected
        });
        *b.selector_mut(s).own.get_mut() = checks;
        ok
    }
}

/// The blocked selectors validate held enemies before searching the range.
#[derive(Debug)]
struct Blocked {
    base: Advanced,
    combined: bool,
    /// `_limitedMaxTargetNumToBlockedCnt`, with the least that its block count then counts as: one, or none
    /// with `_allowZeroBlockCntLimit` (2BF911C).
    least: Option<i32>,
    rest: Option<Rest>,
    sleeping: Option<bool>,
}
#[derive(Debug)]
struct Rest {
    sort_blocked: bool,
    tag: Option<String>,
    buff: Option<String>,
    flag: Option<crate::engine::Flag>,
}

pub(in crate::parts) fn blocked_and(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Blocked {
        base: Advanced::read(f)?,
        combined: true,
        least: None,
        rest: None,
        sleeping: None,
    }))
}
pub(in crate::parts) fn blocked_and_rest(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_rest(f, true)
}
pub(in crate::parts) fn rest(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_rest(f, false)
}
fn read_rest(f: &mut dyn Fields, sort_blocked: bool) -> Result<Arc<dyn SelectorClass>> {
    let flag = if f.truth("_hasPriorAbnormalFlag")? {
        Some(
            super::options::flag(f, "_priorAbnormalFlag")?
                .ok_or_else(|| f.reject("_priorAbnormalFlag", Scope("require an abnormal flag")))?,
        )
    } else {
        f.ignore(crate::read::Unused::Native, &["_priorAbnormalFlag"]);
        None
    };
    let rest = Rest {
        sort_blocked,
        tag: f.word("_postSortTag")?,
        buff: f.word("_excludeBuffKey")?,
        flag,
    };
    read_blocked(f, Some(rest), None)
}
pub(in crate::parts) fn blocked_or_advanced(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_blocked(f, None, None)
}
pub(in crate::parts) fn sleeping_first(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    f.member(
        "_abnormalComboWithHighPriority",
        &[("SLEEPING", 0)],
        Scope("require SLEEPING"),
    )?;
    let nearby = f.truth("_selectBlockRadiusSquareWithHighPrior")?;
    read_blocked(f, None, Some(nearby))
}
fn read_blocked(
    f: &mut dyn Fields,
    rest: Option<Rest>,
    sleeping: Option<bool>,
) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f);
    let limited = f.truth("_limitedMaxTargetNumToBlockedCnt");
    let zero = f.truth("_allowZeroBlockCntLimit");
    let least = i32::from(!zero?);
    Ok(Arc::new(Blocked {
        base: base?,
        combined: false,
        least: limited?.then_some(least),
        rest,
        sleeping,
    }))
}

impl SelectorClass for Blocked {
    // 2B16AD0 calls slot 17 (2B26288), not ValidateTarget.
    fn validates_tile(
        &self,
        _: &BattleController,
        _: &Selector,
        _: crate::stage::GridPosition,
    ) -> bool {
        true
    }
    fn can_exclude(&self) -> bool {
        true
    }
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
        let limit = if self.combined || self.sleeping.is_some() {
            usize::MAX
        } else {
            most
        };
        let sort_blocked = self.rest.as_ref().is_some_and(|r| r.sort_blocked);
        let blocked = battle.alive(owner).then(|| battle.blocked_by(owner));
        for id in blocked.unwrap_or_default() {
            if !sort_blocked && battle.selector(own).taken.len() >= limit {
                break;
            }
            if self.validates(battle, own, id) {
                battle.selector_mut(own).taken.push(id);
            }
        }
        // 2AC78C4/2AC80B8: rank all valid blockees before the cap; a singleton bypasses this pass.
        if sort_blocked && battle.selector(own).taken.len() > 1 {
            let mut held = std::mem::take(&mut battle.selector_mut(own).taken);
            self.post_filter(battle, own, &mut held);
            battle.selector_mut(own).taken = held;
        }
        if self.sleeping == Some(true) && battle.is_character(owner) {
            let mut nearby = battle
                .tables()
                .of_type(true)
                .iter()
                .copied()
                .filter(|&id| {
                    battle.within_block_range(owner, id, 0.)
                        && battle.on_ground(owner) == battle.on_ground(id)
                        && super::sort::sleeping(battle, id)
                })
                .collect();
            // 2AC5BB0/67EDD30: the budget counts volume, which is zero for every entry.
            let by = battle.reference(owner);
            battle.rank(&mut nearby, sorts(29).unwrap(), &by, usize::MAX);
            for id in nearby {
                if self.validates(battle, own, id) {
                    battle.selector_mut(own).taken.push(id);
                }
            }
        }
        // 2AC66A4.
        if battle.selector(own).taken.len() < limit {
            let mut others = battle.search_range(own, at).unwrap_or_default();
            if self.rest.is_some() {
                self.post_filter(battle, own, &mut others);
            } else {
                self.base.post_filter(battle, own, &mut others);
            }
            battle.selector_mut(own).taken.extend(others);
        }
        let mut taken = std::mem::take(&mut battle.selector_mut(own).taken);
        // 2AC7374/2B14A44 then 2AC744C: rank the range, then rank its union with blockees.
        if self.combined {
            self.base.post_filter(battle, own, &mut taken);
            return Some(taken);
        }
        if self.sleeping.is_some() {
            // 2AC5474: stable across blocked, blockable and ordinary range, before truncation.
            taken.sort_by_key(|&id| !super::sort::sleeping(battle, id));
        }
        taken.truncate(most);
        Some(taken)
    }
    /// 2AC8AEC: these stable passes apply separately to each list.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let Some(rest) = &self.rest else {
            if self.combined {
                self.base.post_filter(b, s, found);
            }
            return;
        };
        let selector = b.selector(s);
        let Some(by) = b.selector_owner(selector) else {
            found.clear();
            return;
        };
        let mut most = selector.given.most;
        if let Some((id, least)) = by.id.zip(self.least) {
            most = most.min(b.block_cnt(id).max(least) as usize);
        }
        b.rank(found, self.base.sort, &by, MOST as usize);
        if let Some(tag) = &rest.tag {
            found.sort_by_key(|&id| !has_tag(b, id, tag));
        }
        if let Some(key) = &rest.buff {
            found.retain(|&id| b.enabled_buffs(id, key, By::Anyone).next().is_none());
        }
        if let Some(flag) = rest.flag {
            found.sort_by_key(|&id| !b.unit(id).has(flag));
        }
        if self.base.taunt_last {
            found.sort_by_key(|&id| -b.unit(id).taunt());
        }
        found.truncate(most);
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
pub(in crate::parts) type PreferenceReader = fn(String, String, bool, bool) -> Preference;
#[derive(Debug)]
pub(in crate::parts) enum Preference {
    /// changeableMotionMode is FLY.
    Flyer,
    /// Its applyWay has this SourceApplyWay.
    Way(u8),
    /// It has the tag `_filterTag` (slot 101).
    Tagged(String),
    Pairs(Vec<[Option<String>; 2]>),
    /// It has the buff `_buffKey`, from this source with `_filterBuffSource`, or `_withoutThisBuff` has not.
    Buffed {
        key: String,
        sourced: bool,
        without: bool,
    },
}

pub(in crate::parts) fn secondary_filter(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(read_preference(f)?))
}
fn read_preference(f: &mut dyn Fields) -> Result<Preferring> {
    let base = Advanced::read(f);
    let tile = f.word("_excludeEnemyInRootTileAtFirst")?;
    if tile.is_some_and(|key| !key.is_empty()) {
        let rule =
            Scope("require an empty string: this check of the enemies on a tile comes with P6");
        return Err(f.reject("_excludeEnemyInRootTileAtFirst", rule));
    }
    Ok(Preferring {
        base: base?,
        first: preference(f)?,
    })
}
fn preference(f: &mut dyn Fields) -> Result<Preference> {
    let number = f.whole("_secondaryFilter")?;
    let (_, read) = crate::parts::registry::SECONDARY
        .iter()
        .find(|row| row.0 == number)
        .ok_or_else(|| f.reject("_secondaryFilter", Abilities("not registered")))?;
    let mut preference = read(
        f.word("_filterTag")?.unwrap_or_default(),
        f.word("_buffKey")?.unwrap_or_default(),
        f.truth("_filterBuffSource")?,
        f.truth("_withoutThisBuff")?,
    );
    if let Preference::Pairs(pairs) = &mut preference {
        f.each("_buffKeyPairs", &mut |pair| {
            pairs.push([pair.word("ownerBuffKey")?, pair.word("targetBuffKey")?]);
            Ok(())
        })?;
    } else {
        f.ignore(crate::read::Unused::Native, &["_buffKeyPairs"]);
    }
    Ok(preference)
}

impl Preference {
    /// _CheckSecondFilter 2B19B58 / 2B1A81C.
    fn takes(&self, battle: &BattleController, owner: Option<InstanceId>, id: InstanceId) -> bool {
        match self {
            Self::Flyer => !battle.on_ground(id),
            Self::Way(way) => battle.all_apply_way(id) & way != 0,
            Self::Tagged(tag) => has_tag(battle, id, tag),
            // 2B19C24 / 2B1A8E8: an empty side imposes no condition, an empty list never wins.
            Self::Pairs(pairs) => {
                let has =
                    |id, key: &String| battle.enabled_buffs(id, key, By::Anyone).next().is_some();
                pairs.iter().any(|[own, other]| {
                    own.as_ref()
                        .is_none_or(|key| owner.is_some_and(|id| has(id, key)))
                        && other.as_ref().is_none_or(|key| has(id, key))
                })
            }
            Self::Buffed {
                key,
                sourced,
                without,
            } => {
                let by = match (sourced, owner) {
                    (false, _) => By::Anyone,
                    (true, Some(owner)) => By::Only(Some(owner)),
                    // Nobody has one from a unit that is gone.
                    (true, None) => return *without,
                };
                battle.enabled_buffs(id, key, by).next().is_some() != *without
            }
        }
    }
}

impl SelectorClass for Preferring {
    fn can_exclude(&self) -> bool {
        true
    }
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
        let (most, owner) = (selector.given.most, battle.selector_owner(selector));
        let Some(owner) = owner else {
            found.clear();
            return;
        };
        battle.rank(found, self.base.sort, &owner, MOST as usize);
        let mut passed = 0;
        for index in 0..found.len() {
            if self.first.takes(battle, owner.id, found[index]) {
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
    tag: Option<(String, bool)>,
    buff: Option<(String, bool)>,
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
    Ok(Arc::new(read_ratio(f)?))
}

pub(in crate::parts) fn tagged_ratio(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let mut own = read_ratio(f)?;
    let except = f.truth("_tagExcluded")?;
    let exclude = f.truth("_buffKeyExcluded")?;
    own.tag = f.word("_filterTag")?.map(|tag| (tag, except));
    own.buff = f.word("_buffKey")?.map(|key| (key, exclude));
    Ok(Arc::new(own))
}

fn read_ratio(f: &mut dyn Fields) -> Result<WithinHpRatio> {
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
    Ok(WithinHpRatio {
        base: base?,
        tag: None,
        buff: None,
        most: asks_most?.then_some(most),
        least: asks_least?.then_some(least),
        near: false,
    })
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
        tag: None,
        buff: None,
        most: most?,
        least: least?,
        near: true,
    }))
}

impl SelectorClass for WithinHpRatio {
    fn can_exclude(&self) -> bool {
        true
    }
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
        if let Some((tag, exclude)) = &self.tag {
            found.retain(|&id| has_tag(battle, id, tag) != *exclude);
        }
        if let Some((key, exclude)) = &self.buff {
            found.retain(|&id| {
                battle.enabled_buffs(id, key, By::Anyone).next().is_some() != *exclude
            });
        }
        self.base.post_filter(battle, own, found);
    }
}

/// LatestDeployedAllyAttackRangeSelector: the first in the attack range of its owner, and the first in that of
/// the ally that came last, while its owner has a certain buff.
#[derive(Debug)]
struct Latest {
    base: Advanced,
    key: Option<String>,
    owner: bool,
    latest: bool,
    distinct: bool,
    sort_by_ally: bool,
}
pub(in crate::parts) fn latest(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    f.truth("_excludeTokens")?; // Only operators are in the character table before token deployment.
    Ok(Arc::new(Latest {
        base: Advanced::read(f)?,
        key: f.word("_enableDualRangeBuffKey")?,
        owner: f.truth("_includeOwnerRange")?,
        latest: f.truth("_includeLatestDeployedAllyRange")?,
        distinct: f.truth("_distinctTargets")?,
        sort_by_ally: f.truth("_sortLatestAllyRangeByAlly")?,
    }))
}
impl SelectorClass for Latest {
    fn can_exclude(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let owner = b.selector(s).owner.lock(b)?;
        if b.is_enemy(owner)
            || self
                .key
                .as_ref()
                .is_none_or(|key| b.enabled_buffs(owner, key, By::Anyone).next().is_none())
        {
            let mut found = b.search_range(s, at)?;
            self.base.post_filter(b, s, &mut found);
            return Some(found);
        }
        let mut latest = None;
        if self.latest {
            for id in b.aura_units() {
                if id != owner
                    && !b.is_enemy(id)
                    && b.alive(id)
                    && b.unit(id).player_side == b.unit(owner).player_side
                    && latest.is_none_or(|last| b.unit(id).created.above(b.unit(last).created))
                {
                    latest = Some(id);
                }
            }
        }
        let mut result = Vec::new();
        for id in self.owner.then_some(owner).into_iter().chain(latest) {
            let Some(from) = b.mode_selector(id) else {
                continue;
            };
            let Some(mut found) = b.search_with_range(s, &from, b.ability_position(id)) else {
                continue;
            };
            let by = b.reference(if self.sort_by_ally { id } else { owner });
            if self.base.taunt_last {
                b.rank(&mut found, self.base.sort, &by, MOST as usize);
                found.sort_by_key(|&id| -b.unit(id).taunt());
            } else {
                b.rank(&mut found, self.base.sort, &by, 1);
            }
            if let Some(first) = found
                .first()
                .copied()
                .filter(|id| !self.distinct || !result.contains(id))
            {
                result.push(first);
            }
        }
        Some(result)
    }
}

/// RangeSelector.Reset 2B15048 uses AdvancedOptions (2B18718) even for a plain range selector.
fn range_options(f: &mut dyn Fields) -> Result<Arc<OptionsData>> {
    use super::options::{CATEGORIES, SIDES, motion};
    let mut options = basic_options(
        f.mask("_targetSide", SIDES)? as u8,
        motion(f, "_targetMotion")?,
        f.mask("_targetCategory", CATEGORIES)?,
    );
    options.advanced = true;
    options.ignore_target_free = f.truth("_ignoreTargetFree")?;
    Ok(Arc::new(options))
}
fn basic_options(side: u8, motion: (bool, bool), category: i32) -> OptionsData {
    OptionsData {
        side,
        motion,
        category,
        ignore_target_free: false,
        advanced: false,
        any_side: false,
        excluded_buffs: Vec::new(),
        unit_types: None,
        only_some: false,
        spared: Default::default(),
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: 0,
    }
}

#[derive(Debug)]
struct Empgrd {
    recorder: String,
    low: Option<String>,
    limit: usize,
}

pub(in crate::parts) fn empgrd(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Empgrd {
        recorder: f.word("_damageRecorderBuffKey")?.unwrap_or_default(),
        low: f.word("_lowPriorityBuffKey")?,
        limit: f.whole("_maxTargetNum")?.max(0) as usize,
    }))
}

impl SelectorClass for Empgrd {
    // 2B221F4–2B2238C. The cap only applies with a recorder (2B2268C).
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: MOST as usize,
            options: Some(Arc::new(basic_options(2, (true, true), 1))),
            ratios: (None, None),
        }
    }

    // 2B22390, 2B22750, 2B2288C, comparator 2B22A08.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let Some(owner) = b.selector(s).owner.lock(b) else {
            return;
        };
        if found.is_empty() {
            found.push(owner);
            return;
        }
        if !b.is_enemy(owner) {
            return;
        }
        by_caused_damage(b, owner, &self.recorder, found, self.limit, |id| {
            let key = self.low.as_ref();
            key.is_some_and(|key| b.enabled_buffs(id, key, By::Anyone).next().is_some())
        });
    }
}

/// NearestRangeSelector: those nearest to where it searches.
#[derive(Debug)]
struct Nearest {
    /// `_maxTargetNum`, if `_limitTargetNum`.
    limit: Option<i32>,
    options: Arc<OptionsData>,
}
pub(in crate::parts) fn nearest(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let (limited, most) = (f.truth("_limitTargetNum"), f.whole("_maxTargetNum"));
    let (options, most) = (range_options(f), most?);
    Ok(Arc::new(Nearest {
        limit: limited?.then_some(most),
        options: options?,
    }))
}
impl SelectorClass for Nearest {
    /// 2B11560.
    fn read_board(&self, board: &Blackboard) -> Given {
        let most = self.limit;
        let most = most.map_or(MOST, |most| board.int("max_target").unwrap_or(most));
        Given {
            most: most.max(0) as usize,
            options: Some(self.options.clone()),
            ratios: (None, None),
        }
    }
    /// 2B1163C with _CompareTarget 2B11814: by the square of the distance, then the highest hatred, then the
    /// UID.
    fn find_targets(
        &self,
        battle: &mut BattleController,
        own: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let found = battle.search_range(own, at)?.into_iter();
        let mut found: Vec<_> = found
            .map(|id| {
                let (x, y) = battle.ability_position(id);
                let far = (x - at.0) * (x - at.0) + (y - at.1) * (y - at.1);
                (far, battle.hatred(id), battle.instance_uid(id), id)
            })
            .collect();
        legacy_sort(&mut found, |a, b| {
            if a.0 < b.0 - EPS {
                Ordering::Less
            } else if a.0 > b.0 + EPS {
                Ordering::Greater
            } else if a.1.above(b.1) {
                Ordering::Less
            } else if a.1.below(b.1) {
                Ordering::Greater
            } else {
                a.2.cmp(&b.2)
            }
        });
        found.truncate(battle.selector(own).given.most);
        Some(found.into_iter().map(|(.., id)| id).collect())
    }
}

/// InputTargetOnlySelector.
#[derive(Debug)]
struct InputOnly(Arc<OptionsData>);
pub(in crate::parts) fn input_only(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(InputOnly(range_options(f)?)))
}
impl SelectorClass for InputOnly {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 1,
            options: Some(self.0.clone()),
            ratios: (None, None),
        }
    }
    /// As every RangeSelector it also finds tiles, and OnPostFilter 2B0E3E4 leaves them alone.
    fn finds_units(&self) -> bool {
        true
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    /// It extends RangeSelector, not TileSelector.
    fn is_tile_selector(&self) -> bool {
        false
    }
    /// 2B26288
    fn validates_tile(
        &self,
        _: &BattleController,
        _: &Selector,
        _: crate::stage::GridPosition,
    ) -> bool {
        true
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let own = b.selector(s);
        let input = own
            .input
            .or_else(|| own.ability.as_ref().and_then(|a| b.input_target(a)));
        found.retain(|&id| Some(id) == input);
    }
}

#[derive(Debug)]
struct Group {
    limit: Option<(String, i32)>,
    selectable: bool,
    distinct: bool,
    first: Option<Preference>,
}
#[derive(Debug)]
struct Parallel {
    limit: Option<(String, i32)>,
    again: bool,
    all: bool,
    resize: bool,
    order: bool,
    taunt: bool,
    sort: &'static Sort,
    excluded: Vec<String>,
}
pub(in crate::parts) fn parallel(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let number = f.whole("_postFilter")?;
    let sort = sorts(number.into())
        .ok_or_else(|| f.reject("_postFilter", Scope("require a registered FilterType")))?;
    let excluded = f.words("_excludedIds")?;
    f.ignore(crate::read::Unused::Native, &["_ignoreTargetFree"]);
    Ok(Arc::new(Parallel {
        limit: group_limit(f)?,
        again: f.truth("_fixParentReset")?,
        all: f.truth("_passOnlyIfSatisfyAll")?,
        resize: f.truth("_onlyResizeWhenFilter")?,
        order: f.truth("_sortAsSelectorOrder")?,
        taunt: f.truth("_sortByTauntAtLast")?,
        sort,
        excluded: if f.truth("_excludedIdAtLast")? {
            excluded
        } else {
            Vec::new()
        },
    }))
}
fn combine<T: PartialEq>(out: &mut Vec<T>, next: Vec<T>, intersection: bool) {
    if intersection {
        out.retain(|v| next.contains(v));
    } else {
        for item in next {
            if !out.contains(&item) {
                out.push(item);
            }
        }
    }
}
impl SelectorClass for Parallel {
    fn finds_units(&self) -> bool {
        true
    }
    fn finds_tiles(&self) -> bool {
        true
    }
    fn read_board(&self, board: &Blackboard) -> Given {
        group_given(&self.limit, board)
    }
    fn reset_parent(&self) -> (bool, bool) {
        (true, self.again)
    }
    fn extend(&self, b: &mut BattleController, s: &SelectorRef, amount: Fp) {
        for child in b.selector(s).children.clone() {
            b.extend_selector(&child, amount);
        }
        b.extend_own_range(s, amount);
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let mut out = Vec::new();
        let input = b.selector(s).input;
        for (i, c) in b.selector(s).children.clone().iter().enumerate() {
            let next = b.find_targets_at(c, at, input).unwrap_or_default();
            combine(&mut out, next, i != 0 && self.all);
        }
        self.post_filter(b, s, &mut out);
        Some(out)
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        if !self.excluded.is_empty() {
            found.retain(|&id| {
                let key = if b.is_enemy(id) {
                    b.enemy(id).prefab_key()
                } else {
                    &b.character_data(id).member.character
                };
                !self.excluded.iter().any(|k| k == key)
            });
        }
        let own = b.selector(s);
        let most = own.given.most;
        if !self.resize {
            found.truncate(most);
        }
        if self.order {
            return;
        }
        let Some(by) = b.selector_owner(own) else {
            found.clear();
            return;
        };
        if self.taunt {
            b.rank(found, self.sort, &by, MOST as usize);
            found.sort_by_key(|&id| -b.unit(id).taunt());
            found.truncate(most);
        } else {
            b.rank(found, self.sort, &by, most);
        }
    }
    fn tiles(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Vec<crate::stage::GridPosition> {
        let mut out = Vec::new();
        for (i, c) in b.selector(s).children.clone().iter().enumerate() {
            let next = b.find_tiles_at(c, at);
            if !next.is_empty() {
                combine(&mut out, next, i != 0 && self.all);
            }
        }
        self.post_filter_tiles(b, s, &mut out);
        out
    }
    fn post_filter_tiles(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        out: &mut Vec<crate::stage::GridPosition>,
    ) {
        if !self.resize {
            out.truncate(b.selector(s).given.most);
        }
    }
}
fn group_limit(f: &mut dyn Fields) -> Result<Option<(String, i32)>> {
    let limited = f.truth("_limitTargetNum")?;
    let key = f.word("_maxNumBlackboardKey")?.unwrap_or_default();
    Ok(limited.then_some((key, f.whole("_maxNum")?)))
}
fn group_given(limit: &Option<(String, i32)>, board: &Blackboard) -> Given {
    let most = limit
        .as_ref()
        .map_or(128, |(key, n)| board.int(key).unwrap_or(*n))
        .max(0) as usize;
    Given {
        most,
        options: None,
        ratios: (None, None),
    }
}
pub(in crate::parts) fn secondary_group(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let first = preference(f)?;
    read_group(f, Some(first))
}
pub(in crate::parts) fn group(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    read_group(f, None)
}
fn read_group(f: &mut dyn Fields, first: Option<Preference>) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Group {
        first,
        limit: group_limit(f)?,
        selectable: f.truth("_selectable")?,
        distinct: f.truth("_distinctTargets")?,
    }))
}
impl SelectorClass for Group {
    fn read_board(&self, board: &Blackboard) -> Given {
        group_given(&self.limit, board)
    }
    /// 2B0D320: itself first. The boxes that it loads switch off those of its children (2A9448C).
    fn reset_parent(&self) -> (bool, bool) {
        (true, false)
    }
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let mut found = Vec::new();
        let input = b.selector(s).input;
        for child in b.selector(s).children.clone() {
            if let Some(list) = b.find_targets_at(&child, at, input) {
                for id in list {
                    if !self.distinct || !found.contains(&id) {
                        found.push(id);
                    }
                }
                if self.selectable && !found.is_empty() {
                    break;
                }
            }
        }
        self.verify_target(b, s, &mut found);
        Some(found)
    }
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        let selector = b.selector(s);
        if let Some(first) = &self.first {
            // 2B1A694–814: stable on both sides, before GroupSelector caps the merged list.
            let owner = selector.owner.lock(b);
            found.sort_by_key(|&id| !first.takes(b, owner, id));
        }
        found.truncate(selector.given.most);
    }
    fn verify_target(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        found: &mut Vec<InstanceId>,
    ) -> bool {
        self.post_filter(b, s, found);
        !found.is_empty()
    }
}

/// SequenceGroupSelector: the first of one selector, then those that another finds around it.
#[derive(Debug)]
struct Sequence(Option<(String, i32)>);
pub(in crate::parts) fn sequence(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    Ok(Arc::new(Sequence(group_limit(f)?)))
}
impl SelectorClass for Sequence {
    /// 2B1BD44.
    fn read_board(&self, board: &Blackboard) -> Given {
        group_given(&self.0, board)
    }
    /// 2B1BEC8: without a first one the second does not look.
    fn find_targets(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let own = b.selector(s);
        let (children, input) = (own.children.clone(), own.input);
        let mut found = b
            .find_targets_at(&children[0], at, input)
            .unwrap_or_default();
        found.truncate(1);
        let Some(&first) = found.first() else {
            return Some(found);
        };
        let at = b.ability_position(first);
        let mut next = b
            .find_targets_at(&children[1], at, input)
            .unwrap_or_default();
        if let Some(i) = next.iter().position(|&id| id == first) {
            next.remove(i);
        }
        found.extend(next);
        self.post_filter(b, s, &mut found);
        Some(found)
    }
    /// 2B1C520.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        found.truncate(b.selector(s).given.most);
    }
}

/// SelfSelectorInCertainCondition 2B1B1B0.
#[derive(Debug)]
struct ConditionalSelf {
    max_hp: Option<f32>,
    buffs: Vec<String>,
    require: Option<bool>,
    stacks: Option<(super::Comparison, i32, Option<String>)>,
    exit: Option<(super::Comparison, String)>,
}

pub(in crate::parts) fn conditional_self(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    use crate::read::Unused;
    let max_hp = f
        .truth("_checkHpRatioCondition")?
        .then_some(f.real("_maxRatio")?);
    let absent = f.truth("_checkNotContainBuffs")?;
    let present = f.truth("_checkContainBuffs")?;
    let require = (absent || present).then_some(!absent);
    let buffs = f.words("_buffKeys")?;
    let stacks = if f.truth("_checkBuffStackCount")? {
        let count = u32::try_from(f.wide("_buffStackCount")?).map_err(|_| {
            f.reject(
                "_buffStackCount",
                crate::read::Rule::Data("require an unsigned count"),
            )
        })?;
        let compare = super::Comparison::read(f, "_buffStackCountCompareType")?;
        let from_board = f.truth("_buffStackCountFromBB")?;
        let key = f.word("_buffStackCountBBKey")?.filter(|_| from_board);
        Some((compare, count as i32, key))
    } else {
        f.ignore(
            Unused::Native,
            &[
                "_buffStackCount",
                "_buffStackCountCompareType",
                "_buffStackCountFromBB",
                "_buffStackCountBBKey",
            ],
        );
        None
    };
    let exit = if f.truth("_checkDistToExit")? {
        Some((
            super::Comparison::read(f, "_distToExitCompareType")?,
            f.word("_distToExitBBKey")?.unwrap_or_default(),
        ))
    } else {
        f.ignore(
            Unused::Native,
            &["_distToExitCompareType", "_distToExitBBKey"],
        );
        None
    };
    Ok(Arc::new(ConditionalSelf {
        max_hp,
        buffs,
        require,
        stacks,
        exit,
    }))
}

impl SelectorClass for ConditionalSelf {
    fn read_board(&self, board: &Blackboard) -> Given {
        let max = self
            .max_hp
            .map(|hp| Fp::from_float(board.number("max_hp_ratio").unwrap_or(hp)));
        Given {
            ratios: (None, max),
            ..Itself.read_board(board)
        }
    }

    /// 2B1B5F0: a new assignment replaces both thresholds, not the live counts.
    fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) -> Given {
        *state = Default::default();
        if let Some((_, count, key)) = &self.stacks {
            state.add(key.as_ref().and_then(|k| board.int(k)).unwrap_or(*count));
        }
        if let Some((_, key)) = &self.exit {
            state.add(Fp::from_float(board.number(key).unwrap_or_default()));
        }
        self.read_board(board)
    }

    /// 2B1B050, 2B1B794: the bound owner pointer also guards against a recycled enemy.
    fn find_targets(
        &self,
        b: &mut BattleController,
        own: &SelectorRef,
        _: Vec2,
    ) -> Option<Vec<InstanceId>> {
        let s = b.selector(own);
        let passes = |&id: &InstanceId| {
            if !b.alive(id)
                || s.given
                    .ratios
                    .1
                    .is_some_and(|max| !hp_ratio(b, id).below(max))
            {
                return false;
            }
            for key in &self.buffs {
                if self.require.is_some_and(|required| {
                    b.enabled_buffs(id, key, By::Anyone).next().is_some() != required
                }) {
                    return false;
                }
                if let Some((compare, ..)) = &self.stacks {
                    let count = b.stack_of(id, key, By::Anyone, false);
                    if !compare.test(Fp::from(count), Fp::from(*s.own.get::<i32>())) {
                        return false;
                    }
                }
            }
            if let Some((compare, _)) = &self.exit {
                if !b.is_enemy(id) {
                    return false;
                }
                let at = b.move_cursor(id);
                let distance = if b.has_cursor(at) {
                    b.cursor(at).estimate(b.stage(), b.enemy(id).map_position())
                } else {
                    0.
                };
                return compare.test(Fp::from_float(distance), *s.own.get::<Fp>());
            }
            true
        };
        Some(s.owner.lock(b).filter(passes).into_iter().collect())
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
        let owner = battle.selector_owner(battle.selector(own));
        Some(owner.and_then(|owner| owner.id).into_iter().collect())
    }
}
