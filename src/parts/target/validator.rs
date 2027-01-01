//! The classes of validator that a run executes (appendix B of P5_BATTLE_FRAMEWORK.md).
use super::options::target_options;
use crate::engine::{
    BattleController, Blackboard, By, Fp, InstanceId, ObjectPtr, Validator, ValidatorClass,
};
use crate::entity::{COMBOS, ELEMENTS, Element, States};
use crate::read::{Fields, Result};
use crate::stage::map::MotionMode;
use std::sync::Arc;

/// Reads the fields of its class.
pub(crate) type ValidatorReader = fn(&mut dyn Fields) -> Result<Validator>;

/// TargetValidator 2B4B840: the conditions of its options alone.
#[derive(Debug)]
struct Plain;

impl ValidatorClass for Plain {}

fn options(f: &mut dyn Fields, class: Arc<dyn ValidatorClass>) -> Result<Validator> {
    let mut options = None;
    f.below("_targetOptions", &mut |f| {
        options = Some(target_options(f)?);
        Ok(())
    })?;
    Ok(Validator {
        class,
        children: Vec::new(),
        options: Arc::new(options.expect("it has been read")),
    })
}

/// FilterAbnormalComboTargetValidator.Validate 2B4E15C.
#[derive(Debug)]
struct FilterAbnormalCombo {
    combos: u64,
    immune: bool,
    excluded: bool,
}
impl ValidatorClass for FilterAbnormalCombo {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        if self.combos == 0 {
            return true;
        }
        let has = if self.immune {
            b.unit(id).attributes.flags.combo_immune(self.combos)
        } else {
            b.unit(id).attributes.flags.combo(self.combos, true)
        };
        has ^ self.excluded
    }
}
pub(in crate::parts) fn filter_abnormal_combo(f: &mut dyn Fields) -> Result<Validator> {
    let combos = f
        .numbers("_abnormalCombos")?
        .into_iter()
        .filter_map(|n| u32::try_from(n).ok())
        .filter(|&n| (n as usize) < COMBOS.len())
        .fold(0, |mask, n| mask | (1u64 << n));
    let excluded = f.truth("_abnormalComboExcluded")?;
    let immune = f.truth("_filterAbnormalComboImmune")?;
    options(
        f,
        Arc::new(FilterAbnormalCombo {
            combos,
            immune,
            excluded,
        }),
    )
}

#[derive(Debug)]
struct SelfOnly;

impl ValidatorClass for SelfOnly {
    fn uses_options(&self) -> bool {
        false
    }
    fn check(
        &self,
        _: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        owner == Some(id)
    }
}

pub(in crate::parts) fn self_only(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(SelfOnly))
}

#[derive(Debug)]
struct FilterBuff {
    keys: Vec<String>,
    exclude: bool,
    from_owner: bool,
    host: bool,
}

pub(in crate::parts) fn filter_buff(f: &mut dyn Fields) -> Result<Validator> {
    let filter = FilterBuff {
        keys: f.words("_buffs")?,
        exclude: f.truth("_excludeKey")?,
        from_owner: f.truth("_filterBuffSource")?,
        host: f.truth("_hostAsTarget")?,
    };
    options(f, Arc::new(filter))
}

impl ValidatorClass for FilterBuff {
    /// 2B4E36C: options test the original candidate; only the key lookup is inverted.
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let target = if self.host { b.host_of(id) } else { Some(id) };
        let Some(target) = target else { return false };
        let by = if self.from_owner {
            By::Only(owner)
        } else {
            By::Anyone
        };
        self.keys
            .iter()
            .any(|key| b.enabled_buffs(target, key, by).next().is_some())
            != self.exclude
    }
}

/// BlockedByTargetWithBuffValidator
#[derive(Debug)]
struct BlockerBuff {
    keys: Vec<String>,
    exclude: bool,
    from_owner: bool,
}
pub(in crate::parts) fn blocker_buff(f: &mut dyn Fields) -> Result<Validator> {
    let filter = BlockerBuff {
        keys: f.words("_buffs")?,
        exclude: f.truth("_excludeKey")?,
        from_owner: f.truth("_filterBuffSource")?,
    };
    options(f, Arc::new(filter))
}
impl ValidatorClass for BlockerBuff {
    /// 2B4CCFC
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        // 2B4CE14: outside the inversion, unlike an enemy that nobody blocks.
        if !b.is_enemy(id) {
            return false;
        }
        let by = if self.from_owner {
            By::Only(owner)
        } else {
            By::Anyone
        };
        b.blocker(id).is_some_and(|blocker| {
            let mut keys = self.keys.iter();
            keys.any(|key| b.enabled_buffs(blocker, key, by).next().is_some())
        }) != self.exclude
    }
}

/// 2B4DFF8: the absent manager is a hard failure, outside the inversion.
#[derive(Debug)]
struct Fever(String, bool);
impl ValidatorClass for Fever {
    fn validates(&self, b: &BattleController, _: InstanceId) -> bool {
        b.fever(&self.0)
            .is_some_and(|(full, active)| (full || active) != self.1)
    }
}
pub(in crate::parts) fn fever(f: &mut dyn Fields) -> Result<Validator> {
    let class = Fever(
        f.word("_feverKey")?.unwrap_or_default(),
        f.truth("_invertResult")?,
    );
    options(f, Arc::new(class))
}

pub(in crate::parts) fn target(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(Plain))
}

#[derive(Debug)]
struct SkillDuration(Vec<i32>);

pub(in crate::parts) fn skill_duration(f: &mut dyn Fields) -> Result<Validator> {
    let types = f.members(
        "_checkTypes",
        &[("NONE", 0), ("AMMO", 1)],
        crate::read::Rule::Data("require NONE or AMMO"),
    )?;
    options(f, Arc::new(SkillDuration(types)))
}
impl ValidatorClass for SkillDuration {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        b.has_skill(id) && self.0.contains(&b.skill(id).duration_type)
    }
}

#[derive(Debug)]
struct GridInFront {
    include_line: bool,
    offset: i32,
}

pub(in crate::parts) fn grid_in_front(f: &mut dyn Fields) -> Result<Validator> {
    let filter = GridInFront {
        include_line: f.truth("_includeSameLine")?,
        offset: f.whole("_offset")?,
    };
    options(f, Arc::new(filter))
}

impl ValidatorClass for GridInFront {
    // 2B4F744: only the perpendicular axis is limited by _offset.
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner.filter(|&o| b.is_character(o)) else {
            return false;
        };
        let (a, t) = (b.grid(owner), b.grid(id));
        let (row, col) = (t.row - a.row, t.col - a.col);
        let (dy, dx) = crate::stage::map::FOUR[b.unit(owner).direction as usize];
        let dot = row * dy + col * dx;
        let lateral = if dx == 0 { col } else { row };
        (dot > 0 || self.include_line && dot == 0) && lateral.abs() <= self.offset
    }
}

#[derive(Debug)]
struct InAttackRange;

pub(in crate::parts) fn in_attack_range(f: &mut dyn Fields) -> Result<Validator> {
    let validator = options(f, Arc::new(InAttackRange))?;
    if validator.options.category != 2 {
        return Err(f.reject(
            "_targetOptions.targetCategory",
            crate::read::Rule::Scope(
                "require TRAP_OR_ITEM; multi-tile enemies need root sub-tiles",
            ),
        ));
    }
    Ok(validator)
}
impl ValidatorClass for InAttackRange {
    // 2B4FE8C → 2BD1D88: mode zero, even when a different attack is active.
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner.filter(|&o| b.is_character(o)) else {
            return false;
        };
        let unit = b.unit(owner);
        let key = b.mode_range_id(owner, 0).map(|key| &**key);
        let Some(key) = key.filter(|k| b.game().is_some_and(|g| g.run.ranges.contains_key(*k)))
        else {
            return false;
        };
        b.footprint(key, b.grid(owner), unit.direction)
            .contains(&b.grid(id))
    }
}

/// 2B4F054: these are filter tags, not the profession or group tags of an operator.
#[derive(Debug)]
struct Tags {
    tags: Vec<String>,
    all: bool,
    unset: bool,
}
impl ValidatorClass for Tags {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        let has = |tag: &String| super::selector::has_tag(b, id, tag);
        let matched = if self.all {
            self.tags.iter().all(has)
        } else {
            self.tags.iter().any(has)
        };
        matched != self.unset
    }
}
pub(in crate::parts) fn filter_tag(f: &mut dyn Fields) -> Result<Validator> {
    let tags = Tags {
        tags: f.words("_tags")?,
        all: f.truth("_isAnd")?,
        unset: f.truth("_isUnset")?,
    };
    options(f, Arc::new(tags))
}

/// 2B53AFC: test the current root, not every tile overlapped by a collider.
impl ValidatorClass for super::tile::Options {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        b.root_tile(id).is_some_and(|at| self.accepts(b, at))
    }
}
pub(in crate::parts) fn root_tile(f: &mut dyn Fields) -> Result<Validator> {
    let mut tile = None;
    f.below("_tileOptions", &mut |raw| {
        tile = Some(super::tile::Options::read(raw)?);
        Ok(())
    })?;
    options(f, Arc::new(tile.expect("tile options read")))
}

#[derive(Debug)]
struct Enemy {
    levels: i32,
    motion: i32,
    way: i32,
    none: bool,
    blocked: bool,
}
pub(in crate::parts) fn enemy(f: &mut dyn Fields) -> Result<Validator> {
    let filter = Enemy {
        levels: f.mask(
            "_enemyLevelMask",
            &[("NORMAL", 1), ("ELITE", 2), ("BOSS", 4)],
        )?,
        motion: f.mask("_motionMask", super::options::MOTIONS)?,
        way: f.mask("_applyWay", &[("MELEE", 1), ("RANGED", 2)])?,
        none: f.truth("_allowNoneApplyWay")?,
        blocked: f.truth("_checkIsBlockedByOwner")?,
    };
    options(f, Arc::new(filter))
}
impl ValidatorClass for Enemy {
    /// 2B4C09C: both motion and blocker are live at validation time.
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        super::selector::enemy_matches(b, id, self.levels, self.motion, self.way, self.none)
            && (!self.blocked || owner.is_some() && b.blocker(id) == owner)
    }
}

/// IsEnemyBlockerValidator 2B50B54: who blocks the enemy that asks.
#[derive(Debug)]
struct EnemyBlocker;
pub(in crate::parts) fn enemy_blocker(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(EnemyBlocker))
}
impl ValidatorClass for EnemyBlocker {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        owner.is_some_and(|own| b.is_enemy(own) && b.blocker(own) == Some(id))
    }
}

/// TargetBlockModeValidator 2B53578 does not ask TargetValidator.Validate.
#[derive(Debug)]
struct BlockMode(MotionMode);
pub(in crate::parts) fn block_mode(f: &mut dyn Fields) -> Result<Validator> {
    let mode = f.member(
        "_blockMode",
        &[("WALK", 0), ("FLY", 1)],
        crate::read::Rule::Data("require WALK or FLY"),
    )?;
    let mode = [MotionMode::Walk, MotionMode::Fly][mode as usize];
    options(f, Arc::new(BlockMode(mode)))
}
impl ValidatorClass for BlockMode {
    fn uses_options(&self) -> bool {
        false
    }
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        b.is_character(id) && b.block_mode(id) == self.0
    }
}

/// IsCharacterBlockingValidator 2B5097C.
#[derive(Debug)]
struct Blocking;
pub(in crate::parts) fn blocking(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(Blocking))
}
impl ValidatorClass for Blocking {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        b.is_character(id) && !b.unit(id).block.list.is_empty()
    }
}

/// CharacterSharedBlackboardValueValidator 2B4D058.
#[derive(Debug)]
struct SharedValue {
    key: String,
    value: f32,
    value_key: String,
    op: super::Comparison,
}
#[derive(Clone)]
struct ToCompare(Fp);
pub(in crate::parts) fn shared_value(f: &mut dyn Fields) -> Result<Validator> {
    let class = SharedValue {
        key: f.word("_blackboardKey")?.unwrap_or_default(),
        value: f.real("_valueToCompare")?,
        value_key: f.word("_valueToCompareKey")?.unwrap_or_default(),
        op: super::Comparison::read(f, "_condType")?,
    };
    options(f, Arc::new(class))
}
impl ValidatorClass for SharedValue {
    /// 2B4CF48.
    fn set_data(&self, board: &Blackboard, state: &mut States) {
        let value = board.number(&self.value_key).unwrap_or(self.value);
        state.add(ToCompare(Fp::from_float(value)));
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        // 2B4D188, 2B4D1BC.
        if !b.is_character(id) || self.key.is_empty() {
            return false;
        }
        let value = b.shared_data(id).number(&self.key).unwrap_or(0.);
        self.op
            .test(Fp::from_float(value), state.get::<ToCompare>().0)
    }
}

#[derive(Debug)]
struct CharacterFilter {
    build: i32,
    position: Option<i32>,
    rarity: i32,
    affecting: Option<bool>,
    has_skill: Option<bool>,
    skill_type: Option<(i32, bool)>,
    block: bool,
}
pub(in crate::parts) fn character(f: &mut dyn Fields) -> Result<Validator> {
    use super::options::{BUILDABLE, RARITIES};
    let position = f.truth("_checkDeployPosition")?;
    let affecting = f.truth("_checkSkillAffecting")?;
    let has = f.truth("_checkHasSkill")?;
    let kind = f.truth("_checkSkillType")?;
    let filter = CharacterFilter {
        build: f.mask("_buildableType", BUILDABLE)?,
        position: position.then_some(f.mask("_deployPositionFromData", BUILDABLE)?),
        rarity: f.mask("_rarityMask", RARITIES)?,
        affecting: affecting.then_some(f.truth("_skillAffecting")?),
        has_skill: has.then_some(f.truth("_hasSkill")?),
        skill_type: kind.then_some((
            f.member(
                "_skillType",
                &[("PASSIVE", 0), ("MANUAL", 1), ("AUTO", 2)],
                crate::read::Rule::Data("require a SkillType"),
            )?,
            f.truth("_excludeSkillType")?,
        )),
        block: f.truth("_checkBlock")?,
    };
    options(f, Arc::new(filter))
}
impl ValidatorClass for CharacterFilter {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        if !b.is_character(id) {
            return false;
        }
        let data = b.character_data(id);
        let has = b.has_skill(id);
        self.build & b.character(id).build_condition.buildable != 0
            && self.position.is_none_or(|p| p & data.position != 0)
            && self.rarity & (1 << data.rarity) != 0
            && self
                .affecting
                .is_none_or(|on| has && b.skill_affecting(id) == on)
            && self.has_skill.is_none_or(|on| on == has)
            && self
                .skill_type
                .is_none_or(|(kind, except)| has && (b.skill(id).kind as i32 == kind) != except)
            && (!self.block || !b.unit(id).block.list.is_empty())
    }
}

/// TokenOrHostTargetValidator 2B53F34: whether the owner is the host of the target.
#[derive(Debug)]
enum Related {
    /// Two operators by the card that the data link; a same-host check compares both links.
    Cards {
        same: bool,
    },
    /// An enemy or an operator by the UID of its host (2BF8554, 2BF8454), which for an operator is an enemy.
    Enemy,
    OfEnemy,
}
pub(in crate::parts) fn related(f: &mut dyn Fields) -> Result<Validator> {
    let (target, owner) = (f.truth("_isTargetEnemy")?, f.truth("_isOwnerEnemy")?);
    let same = f.truth("_checkIsSameHost")?;
    let class = match (target, owner) {
        (true, _) => Related::Enemy,
        (false, true) => Related::OfEnemy,
        (false, false) => Related::Cards { same },
    };
    options(f, Arc::new(class))
}
impl ValidatorClass for Related {
    fn uses_options(&self) -> bool {
        false
    }
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        match self {
            Self::Enemy => b.is_enemy(id) && b.enemy(id).host_uid == b.instance_uid(owner),
            Self::OfEnemy => {
                b.is_character(id)
                    && b.is_enemy(owner)
                    && b.character_data(id).linked == b.instance_uid(owner)
            }
            Self::Cards { same } => {
                b.is_character(id)
                    && b.is_character(owner)
                    && b.character_data(id).linked
                        == if *same {
                            b.character_data(owner).linked
                        } else {
                            b.character(owner).card_uid
                        }
            }
        }
    }
}
#[derive(Debug)]
struct InToken;
pub(in crate::parts) fn in_token_range(f: &mut dyn Fields) -> Result<Validator> {
    options(f, Arc::new(InToken))
}
impl ValidatorClass for InToken {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner.filter(|&o| b.is_character(o)) else {
            return false;
        };
        let Some(tile) = b.root_tile(id) else {
            return false;
        };
        let linked: Vec<_> = b.token_or_host(owner).collect();
        linked
            .into_iter()
            .any(|other| b.attack_range_tiles(other, false).contains(&tile))
    }
}
#[derive(Debug)]
struct SingleId {
    key: String,
    board: bool,
    reverse: bool,
}
pub(in crate::parts) fn single_id(f: &mut dyn Fields) -> Result<Validator> {
    let key = f.word("_targetId")?.unwrap_or_default();
    let board = f.truth("_loadFromBlackboard")?;
    let reverse = f.truth("_reverse")?;
    options(
        f,
        Arc::new(SingleId {
            key,
            board,
            reverse,
        }),
    )
}
impl ValidatorClass for SingleId {
    fn uses_options(&self) -> bool {
        false
    }
    // 2B53358: failed TryGetString retains the component value.
    fn set_data(&self, b: &Blackboard, s: &mut States) {
        s.add(
            b.text("target")
                .filter(|_| self.board)
                .unwrap_or(&self.key)
                .to_owned(),
        );
    }
    fn check(
        &self,
        b: &mut BattleController,
        s: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let name = if b.is_enemy(id) {
            b.enemy(id).prefab_key()
        } else {
            b.character_data(id).member.character.as_str()
        };
        (name == s.get::<String>()) != self.reverse
    }
}
#[derive(Debug)]
struct Cost(String, i32);
#[derive(Clone)]
struct Threshold(i32);
pub(in crate::parts) fn cost(f: &mut dyn Fields) -> Result<Validator> {
    let prefix = f.word("_blackboardPrefix")?.unwrap_or_default();
    let op = f.member(
        "_compareType",
        &[("LT", 0), ("LE", 1), ("GT", 2), ("GE", 3), ("EQUALS", 4)],
        crate::read::Rule::Data("require a CompareType"),
    )?;
    options(f, Arc::new(Cost(format!("{prefix}cost"), op)))
}
impl ValidatorClass for Cost {
    fn set_data(&self, board: &Blackboard, state: &mut States) {
        state.add(Threshold(board.int(&self.0).unwrap_or_default()));
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(c) = b.card_of(id) else {
            return false;
        };
        let n = b.card(c).origin_cost;
        let threshold = state.get::<Threshold>().0;
        match self.1 {
            0 => n < threshold,
            1 => n <= threshold,
            2 => n > threshold,
            3 => n >= threshold,
            _ => n == threshold,
        }
    }
}

/// FilterGroupTagTargetValidator 2B4E5F0: an operator that has one of the `_tags` as its groupTag (307F5E4).
#[derive(Debug)]
struct Tagged(Vec<String>);

impl ValidatorClass for Tagged {
    fn validates(&self, battle: &BattleController, id: InstanceId) -> bool {
        battle.has_group_tag(id, &self.0)
    }
}

pub(in crate::parts) fn group_tag(f: &mut dyn Fields) -> Result<Validator> {
    let tags = f.words("_tags")?;
    options(f, Arc::new(Tagged(tags)))
}

#[derive(Debug)]
struct Multi(bool);
impl ValidatorClass for Multi {
    fn combine(&self) -> Option<bool> {
        Some(self.0)
    }
}
pub(in crate::parts) fn multi(f: &mut dyn Fields) -> Result<Validator> {
    let and = f.truth("_isAnd")?;
    options(f, Arc::new(Multi(and)))
}

#[derive(Debug)]
struct Cooldown(Fp);
type Expiry = Vec<(ObjectPtr, Fp)>;
impl ValidatorClass for Cooldown {
    fn set_data(&self, _: &Blackboard, state: &mut States) {
        state.add(Expiry::new());
    }
    fn tick(&self, b: &BattleController, state: &mut States, _: Fp) {
        state
            .get_mut::<Expiry>()
            .retain(|(p, _)| p.lock(b).is_some_and(|id| b.alive(id)));
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let times = state.get_mut::<Expiry>();
        let target = ObjectPtr::new(b, id);
        let now = b.fixed_play_time();
        if let Some((_, until)) = times.iter_mut().find(|(p, _)| *p == target) {
            if now.below(*until) {
                return false;
            }
            *until = now + self.0;
        } else {
            times.push((target, now + self.0));
        }
        true
    }
}
pub(in crate::parts) fn cooldown(f: &mut dyn Fields) -> Result<Validator> {
    let period = Fp::from_float(f.real("_cooldown")?);
    options(f, Arc::new(Cooldown(period)))
}

/// SelfConditionalValidator 2B53100: whoever is asked about, the buffs are those of its owner.
#[derive(Debug)]
struct SelfConditional {
    keys: Vec<String>,
    exclude: bool,
}
impl ValidatorClass for SelfConditional {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        _: InstanceId,
    ) -> bool {
        owner.is_some_and(|own| {
            self.keys
                .iter()
                .any(|key| b.enabled_buffs(own, key, By::Anyone).next().is_some())
                != self.exclude
        })
    }
}
pub(in crate::parts) fn self_conditional(f: &mut dyn Fields) -> Result<Validator> {
    let class = SelfConditional {
        keys: f.words("_buffs")?,
        exclude: f.truth("_excludeKey")?,
    };
    options(f, Arc::new(class))
}

/// EnemyMassLevelTargetValidator 2B4DB9C, 2B4DC94.
#[derive(Debug)]
struct EnemyMass {
    compare: super::Comparison,
    level: i32,
    key: String,
}
impl ValidatorClass for EnemyMass {
    fn set_data(&self, board: &Blackboard, state: &mut States) {
        state.add(board.int(&self.key).unwrap_or(self.level));
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        b.is_enemy(id)
            && self.compare.test(
                Fp::from(b.unit(id).mass_level()),
                Fp::from(*state.get::<i32>()),
            )
    }
}
pub(in crate::parts) fn enemy_mass(f: &mut dyn Fields) -> Result<Validator> {
    let class = EnemyMass {
        compare: super::Comparison::read(f, "_compareType")?,
        level: f.whole("_massLevel")?,
        key: f
            .word("_massLevelBlackboardKey")?
            .filter(|key| !key.is_empty())
            .unwrap_or_else(|| "mass_level".into()),
    };
    options(f, Arc::new(class))
}

#[derive(Debug)]
struct Mode(i32, Option<String>);
impl ValidatorClass for Mode {
    fn set_data(&self, board: &Blackboard, state: &mut States) {
        state.add(
            self.1
                .as_deref()
                .and_then(|k| board.int(k))
                .unwrap_or(self.0),
        );
    }
    fn check(
        &self,
        b: &mut BattleController,
        state: &mut States,
        _: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        b.unit(id).mode_index() as i32 == *state.get::<i32>()
    }
}
pub(in crate::parts) fn mode(f: &mut dyn Fields) -> Result<Validator> {
    let mode = Mode(f.whole("_targetModeIndex")?, f.word("_loadCurModeBbKey")?);
    options(f, Arc::new(mode))
}

#[derive(Debug)]
struct Overlap {
    tags: Vec<String>,
    exclude: bool,
}
impl ValidatorClass for Overlap {
    fn check(
        &self,
        b: &mut BattleController,
        _: &mut States,
        owner: Option<InstanceId>,
        id: InstanceId,
    ) -> bool {
        let Some(owner) = owner else {
            return false;
        };
        if b.is_enemy(owner)
            || b.is_enemy(id)
            || self.exclude && owner == id
            || !b.has_group_tag(id, &self.tags)
        {
            return false;
        }
        let first = b.attack_range_tiles(owner, true);
        b.attack_range_tiles(id, true)
            .iter()
            .any(|tile| first.contains(tile))
    }
}
pub(in crate::parts) fn overlap(f: &mut dyn Fields) -> Result<Validator> {
    let class = Overlap {
        tags: f.words("_tags")?,
        exclude: f.truth("_excludeSelf")?,
    };
    options(f, Arc::new(class))
}

#[derive(Debug)]
struct EpBreakRecovery {
    filter: bool,
    element: Option<Element>,
}
/// 2B4E9FC: FilterIsInEpBreakRecoveryValidator::Validate.
impl ValidatorClass for EpBreakRecovery {
    fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
        let ep = &b.unit(id).ep;
        ep.recovering && (!self.filter || ep.element == self.element)
    }
}
pub(in crate::parts) fn ep_break_recovery(f: &mut dyn Fields) -> Result<Validator> {
    let filter = f.truth("_filterElementDamageType")?;
    let code = f.member(
        "_elementType",
        &[
            ("NONE", 0),
            ("SANITY", 1),
            ("WATER", 2),
            ("FIRE", 3),
            ("DARK", 4),
            ("ANGER", 5),
        ],
        crate::read::Rule::Data("require an ElementType"),
    )?;
    let element = (code > 0).then(|| ELEMENTS[(code - 1) as usize]);
    options(f, Arc::new(EpBreakRecovery { filter, element }))
}
