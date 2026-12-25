//! Nodes that change a hit or a heal, or make one.
use super::flow::TargetOptions;
use super::{Site, key, one_of, optional_key, require, target, wants, written_key};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{
    BattleController, BlackboardValue, BuffEvent, BuffId, CancelReason, Fp, Modifier, ObjectPtr,
    TargetType,
};
use crate::entity::{Base, Content, DamageType, Flag, Limit, Rules, Selector, TargetSide};
use crate::parts::sorts;
use crate::parts::target::tiles;
use crate::read::Rule::{Abilities, Data, Projectiles, Targets};
use crate::read::{Object, Result, Unused};
use std::sync::Arc;

/// DamageTypeMask (cs 426162).
const MASKS: [(&str, u32); 9] = [
    ("NONE", 0),
    ("PHYSICAL", 2),
    ("MAGICAL", 4),
    ("PHYSICAL_AND_MAGICAL", 6),
    ("PURE", 8),
    ("ANY_ATTACK_EXCEPT_ELEMENT", 14),
    ("HEAL", 16),
    ("ELEMENT", 32),
    ("ANY_ATTACK", 46),
];
const MASK: &str = "require a member of DamageTypeMask";

/// Whether the DamageType of a modifier is in `mask`.
fn within(mask: u32, damage: Option<DamageType>) -> bool {
    mask & DamageType::mask(damage) != 0
}

/// Evade 31D8BF4: a share of the damage of these types misses.
#[derive(Debug)]
struct Evade {
    mask: u32,
}

pub(in crate::parts) fn evade(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    // A hit does not know its applyWay before T8.
    require(node, Abilities, wants! { "_applyWayFilter": "\"ALL\"" });
    Ok(Box::new(Evade { mask: mask? }))
}

impl ActionNode for Evade {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        // It draws nothing for one that is cancelled (31D8CDC), no damage or of another type (31D8CFC).
        if hit.is_cancelled() || !hit.is_damage() || !within(self.mask, hit.damage) {
            return false;
        }
        let share = battle.fp(board, "prob", 0.);
        if !battle.dice(share.as_float(), "evade") {
            return false;
        }
        // 31D8E68: a hit that ignores its misses goes on, and nobody hears of one.
        if !hit.cancel(CancelReason::Miss) {
            return false;
        }
        if let Some(target) = snapshot.target {
            battle.raise_modifier(BuffEvent::EvadeDamage, target, hit);
        }
        true
    }
}

/// AtkScaleUp 32285D8.
#[derive(Debug)]
struct AtkScaleUp {
    /// Without one it does nothing (3228680).
    key: Option<String>,
    absent: f32,
    /// `_cancelIfAtkScaleZero`.
    cancels: bool,
    /// `_overwriteAtkScale`.
    overwrites: bool,
}

pub(in crate::parts) fn atk_scale_up(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    require(node, Abilities, wants! { "_filterApplyWay": "false" });
    require(node, Projectiles, wants! { "_filterProjectileKey": "\"\"" });
    // Only under `_filterApplyWay`.
    node.ignore(Unused::Native, &["_applyWay", "_filterNoneApplyWay"]);
    let (key, absent) = (
        optional_key(node, "_atkScaleKey"),
        node.float("_defaultValue"),
    );
    let (cancels, overwrites) = (
        node.bool("_cancelIfAtkScaleZero"),
        node.bool("_overwriteAtkScale"),
    );
    Ok(Box::new(AtkScaleUp {
        key: key?,
        absent: absent?,
        cancels: cancels?,
        overwrites: overwrites?,
    }))
}

impl ActionNode for AtkScaleUp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(key) = &self.key else {
            return false;
        };
        let info = &mut snapshot.atk_info;
        if self.cancels && info.atk_scale == Fp::from(0) {
            return false;
        }
        let by = battle.fp(board, key, self.absent);
        info.atk_scale = if self.overwrites {
            by
        } else {
            // BattleUtil.MergeScale 2BF7F8C.
            (info.atk_scale * by).max(Fp::from(0))
        };
        true
    }
}

/// DamageScale 322C0B4.
#[derive(Debug)]
struct DamageScale {
    /// `_damageMask`, if it filters.
    mask: Option<u32>,
    one_minus: bool,
    /// `_isValidStackCnt` of one with `_isStackable`, which counts as often as the stack of its buff says.
    valid: Option<bool>,
    key: Option<String>,
    /// `_cachedDeltaValueToBBKey`: the entry that adds up what it has changed.
    cached: Option<String>,
}

pub(in crate::parts) fn damage_scale(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    let mask = match node.bool("_filterDamageType")? {
        true => Some(mask?),
        false => None,
    };
    // Both filters come with the applyWay (T8): one without a list of keys throws there (322C294).
    let wants = wants! {
        "_filterApplyWay": "false",
        "_filterModifierKey": "false",
    };
    require(node, Abilities, wants);
    // Each only under its flag above.
    node.ignore(Unused::Native, &["_applyWayFilter", "_modifierKey"]);
    let stacks = node.bool("_isStackable");
    let valid = node.bool("_isValidStackCnt");
    let one_minus = node.bool("_isOneMinus");
    let (key, cached) = (
        optional_key(node, "_customKey"),
        written_key(node, "_cachedDeltaValueToBBKey"),
    );
    Ok(Box::new(DamageScale {
        mask,
        one_minus: one_minus?,
        valid: if stacks? { Some(valid?) } else { None },
        key: key?,
        cached: cached?,
    }))
}

impl ActionNode for DamageScale {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        // 322C1DC-1FC: one that is cancelled goes on if it is no damage.
        let gone = hit.is_cancelled() && hit.is_damage();
        if gone || self.mask.is_some_and(|mask| !within(mask, hit.damage)) {
            return false;
        }
        let stack = |valid: bool| {
            let BuffId { target, uid } = snapshot.buff?;
            battle.unit(target).buffs.stack(uid, valid)
        };
        let count = match self.valid.map(stack) {
            None => 1,
            Some(Some(count)) => count,
            // 322C2BC.
            Some(None) => return false,
        };
        let own = if self.one_minus { ONE_MINUS } else { SCALE };
        let by = battle.fp(board, self.key.as_deref().unwrap_or(own), 1.);
        let (zero, one, count) = (Fp::from(0), Fp::from(1), Fp::from(count));
        let scale = match self.valid {
            _ if self.one_minus => (one - by * count).max(zero),
            Some(_) => by.max(zero) * count + one,
            None => by,
        };
        let before = hit.value();
        hit.set_value(before * scale);
        if let Some(key) = &self.cached {
            let sum = hit.value() - before + battle.fp(board, key, 0.);
            battle.write(board, key, BlackboardValue::Number(sum.as_float()));
        }
        true
    }
}

/// The entries that DamageScale reads without `_customKey` (322C360).
const SCALE: &str = "damage_scale";
const ONE_MINUS: &str = "damage_resistance";

/// BlockDamage 322A580: takes a hit away, or what a shield has left of it.
#[derive(Debug)]
struct BlockDamage {
    /// `_damageMask`, if it filters.
    mask: Option<u32>,
    /// The entry that says how much it can take: `dynamic` with `_useDynamicVar`, or `value` with
    /// `_useFixedValue`. It takes everything without either.
    most: Option<&'static str>,
    /// `_allowNegativeDynamicVar`: what it could not take also counts as used.
    below_zero: bool,
    /// By `_showDamageNumber`.
    reason: CancelReason,
}

/// The entry of what a shield has left, which one with a `value` writes as well (322A9B4).
const DYNAMIC: &str = "dynamic";

pub(in crate::parts) fn block_damage(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(node, "_damageMask", &MASKS, Data(MASK));
    let filters = node.bool("_filterDamageType");
    require(node, Abilities, wants! { "_filterApplyWay": "false" });
    // Only under the flag above.
    node.ignore(Unused::Native, &["_applyWayFilter"]);
    // An effect and where it starts.
    let shown = &["_specifyBlockEffect", "_useSource", "_sourceType"];
    node.ignore(Unused::Battle, shown);
    // Whether FilterByShieldValue 32D1B0C counts it, like the bar over the unit (2741078).
    node.ignore(Unused::P6, &["_showShieldUI"]);
    let (dynamic, fixed) = (node.bool("_useDynamicVar"), node.bool("_useFixedValue"));
    let below_zero = node.bool("_allowNegativeDynamicVar");
    let numbered = node.bool("_showDamageNumber");
    let (mask, dynamic, fixed) = (mask?, dynamic?, fixed?);
    Ok(Box::new(BlockDamage {
        mask: filters?.then_some(mask),
        most: match () {
            () if dynamic => Some(DYNAMIC),
            () if fixed => Some("value"),
            () => None,
        },
        below_zero: below_zero?,
        reason: match numbered? {
            true => CancelReason::BlockedWithDamageNumber,
            false => CancelReason::Blocked,
        },
    }))
}

impl ActionNode for BlockDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let hit = &mut snapshot.modifier;
        let other = |mask| !within(mask, hit.damage);
        if hit.is_cancelled()
            || !hit.is_damage()
            || self.mask.is_some_and(other)
            || hit.ignores(self.reason)
        {
            return false;
        }
        let zero = Fp::from(0);
        let mut taken = hit.value().max(zero);
        if let Some(key) = self.most {
            let most = battle.fp(board, key, 0.);
            taken = taken.min(most);
            let used = if self.below_zero { hit.value() } else { taken };
            let left = BlackboardValue::Number((most - used).as_float());
            battle.write(board, DYNAMIC, left);
        }
        let mut rest = hit.value() - taken;
        if rest.at_most(zero) {
            rest = zero;
            // 322AB0C and 322AB84. Only the buffs hear of it (27C206C).
            let target = hit.target.and_then(|target| target.lock(battle));
            let target = target.filter(|_| hit.cancel(self.reason));
            if let Some(target) = target {
                battle.raise_modifier(BuffEvent::BlockDamage, target, hit);
            }
        }
        hit.set_value(rest);
        true
    }
}

/// ConsumeTrySetHpZeroModifier 3279838.
#[derive(Debug)]
struct ConsumeTrySetHpZeroModifier {
    /// `_blockThisHpSet`: the HP stay as they are.
    blocks: bool,
    /// `_dontConsumeWhenUndeadable`.
    spares: bool,
}

pub(in crate::parts) fn consume(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (blocks, spares) = (
        node.bool("_blockThisHpSet"),
        node.bool("_dontConsumeWhenUndeadable"),
    );
    Ok(Box::new(ConsumeTrySetHpZeroModifier {
        blocks: blocks?,
        spares: spares?,
    }))
}

impl ActionNode for ConsumeTrySetHpZeroModifier {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let owner = battle.action_target(snapshot, ActionTargetType::BuffOwner);
        let undeadable = owner.is_some_and(|id| battle.unit(id).has(Flag::Undeadable));
        let attempt = &mut snapshot.modifier;
        if attempt.target_type() != TargetType::TrySetHpZero
            || attempt.is_cancelled()
            || self.spares && undeadable
        {
            return false;
        }
        attempt.real_delta = if self.blocks {
            Fp::from(0)
        } else {
            attempt.final_delta()
        };
        attempt.cancel(CancelReason::None)
    }
}

/// IsConsumerOfTrySetHpZeroModifier 32796BC.
#[derive(Debug)]
struct IsConsumer;

pub(in crate::parts) fn is_consumer(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(IsConsumer))
}

impl ActionNode for IsConsumer {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        snapshot.buff.is_some() && snapshot.main_buff == snapshot.buff
    }
}

/// HealViaMaxHpRatio 3260210.
#[derive(Debug)]
struct HealViaMaxHpRatio {
    target: ActionTargetType,
    /// `_getMaxHpFromTarget`: the share is one of the maximum of the source of the list (3260338).
    of_source: bool,
    /// `_skipModifierEvent`.
    silent: bool,
    /// `_ignoreHealFree`.
    forced: bool,
}

pub(in crate::parts) fn heal(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_healTarget");
    let (of_source, silent) = (
        node.bool("_getMaxHpFromTarget"),
        node.bool("_skipModifierEvent"),
    );
    let forced = node.bool("_ignoreHealFree");
    Ok(Box::new(HealViaMaxHpRatio {
        target: target?,
        of_source: of_source?,
        silent: silent?,
        forced: forced?,
    }))
}

impl ActionNode for HealViaMaxHpRatio {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let of = if self.of_source {
            snapshot.source
        } else {
            Some(target)
        };
        let Some(of) = of else {
            return false;
        };
        let amount = battle.fp(board, "hp_ratio", 0.) * battle.unit(of).max_hp();
        let source = snapshot.source.map(|id| ObjectPtr::new(battle, id));
        let mut heal = Modifier::heal(amount, source, ObjectPtr::new(battle, target));
        if self.silent {
            heal.flags |= Modifier::SKIP_MODIFIER_EVENT;
        }
        battle.apply_modifier(target, &mut heal, self.forced)
    }
}

/// CheckModifierContainsKey 3279518.
#[derive(Debug)]
struct CheckModifierContainsKey(String);

pub(in crate::parts) fn check_key(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = node.get("_customKey")?.string()?.to_owned();
    Ok(Box::new(CheckModifierContainsKey(key)))
}

impl ActionNode for CheckModifierContainsKey {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        snapshot.modifier.has_key(&self.0)
    }
}

/// Gives a modifier the key of its node, then that of the board (BattleUtil.AddCustomKeyFromBlackboard
/// 2BF900C).
fn add_keys(
    modifier: &mut Modifier,
    own: Option<&str>,
    battle: &BattleController,
    board: Option<&BoardRef>,
) {
    let written = battle.board(board).text("modifier_custom_key");
    let keys = own.into_iter().chain(written);
    keys.filter(|key| !key.is_empty())
        .for_each(|key| modifier.add_key(key));
}

/// SpType (cs 1043748).
const SP_TYPES: [(&str, i32); 6] = [
    ("NONE", 0),
    ("INCREASE_WITH_TIME", 1),
    ("INCREASE_WHEN_ATTACK", 2),
    ("INCREASE_WHEN_TAKEN_DAMAGE", 4),
    ("ATTACK_OR_DAMAGE", 6),
    ("ALL", 7),
];

/// What a [`ModifySp`] changes the SP by, in the order in which it asks (31D6898-AF8).
#[derive(Clone, Copy, Debug)]
enum SpAmount {
    /// `_modifyByRatio`: `_modifyRatio` of the maximum.
    OfMax(f32),
    /// `_modifyByRatioBasedOnCurSP`: a share of what there is.
    OfCurrent,
    /// `_modifyBySpCost`: the cost of the skill, whatever the board has.
    Cost,
    /// `_modifyValue`.
    Fixed(i32),
}

/// ModifySp 31D6738.
#[derive(Debug)]
struct ModifySp {
    target: ActionTargetType,
    amount: SpAmount,
    /// `_spString`: the entry that comes before the amount of the node.
    key: Option<String>,
    /// `_spMask`, which a unit has to meet unless `_dontCheckSpType`.
    kinds: Option<i32>,
    /// `_isMinis`.
    minus: bool,
    /// `_forceFlag`, unless the board has another.
    force: bool,
    /// `_dontShowSpUI`.
    hidden: bool,
    /// `_customModifierKey`.
    custom: Option<String>,
}

pub(in crate::parts) fn modify_sp(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let (of_max, of_current, cost) = (
        node.bool("_modifyByRatio"),
        node.bool("_modifyByRatioBasedOnCurSP"),
        node.bool("_modifyBySpCost"),
    );
    let (ratio, fixed) = (node.float("_modifyRatio"), node.int("_modifyValue"));
    let any = node.bool("_dontCheckSpType");
    let rule = Data("require a member of SpType");
    let kinds = one_of(node, "_spMask", &SP_TYPES, rule);
    let (key, custom) = (
        optional_key(node, "_spString"),
        optional_key(node, "_customModifierKey"),
    );
    let (minus, force) = (node.bool("_isMinis"), node.bool("_forceFlag"));
    let hidden = node.bool("_dontShowSpUI");
    let (of_max, of_current, cost) = (of_max?, of_current?, cost?);
    let (ratio, fixed) = (ratio?, fixed?);
    let kinds = kinds?;
    Ok(Box::new(ModifySp {
        target: target?,
        amount: match () {
            () if of_max => SpAmount::OfMax(ratio),
            () if of_current => SpAmount::OfCurrent,
            () if cost => SpAmount::Cost,
            () => SpAmount::Fixed(fixed),
        },
        key: key?,
        kinds: (!any?).then_some(kinds),
        minus: minus?,
        force: force?,
        hidden: hidden?,
        custom: custom?,
    }))
}

impl ActionNode for ModifySp {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let sp = &battle.unit(id).sp;
        if self.kinds.is_some_and(|kinds| kinds & sp.kinds == 0) {
            return false;
        }
        let entries = battle.board(board);
        let share = |whole: Fp, absent| {
            let written = self.key.as_ref().and_then(|key| entries.number(key));
            (whole * Fp::from_float(written.unwrap_or(absent)))
                .round()
                .as_int()
        };
        let amount = match self.amount {
            SpAmount::OfMax(ratio) => share(Fp::from(sp.max), ratio),
            SpAmount::OfCurrent => share(sp.value(), 0.),
            SpAmount::Cost => sp.cost,
            SpAmount::Fixed(fixed) => {
                let written = self.key.as_ref().and_then(|key| entries.int(key));
                written.unwrap_or(fixed)
            }
        };
        let force = entries.truth("force_flag").unwrap_or(self.force);
        let change = Fp::from(if self.minus { -amount } else { amount });
        let source = snapshot.source.map(|id| ObjectPtr::new(battle, id));
        let mut modifier = Modifier::sp(change, source, ObjectPtr::new(battle, id));
        if self.hidden {
            modifier.flags |= Modifier::FORCE_NOT_TO_DISPLAY_SP;
        }
        add_keys(&mut modifier, self.custom.as_deref(), battle, board);
        battle.apply_modifier(id, &mut modifier, force)
    }
}

/// AOEDamage 322E594: a hit of the operator on every enemy on the ground in the box around itself
/// (322EE34).
#[derive(Debug)]
struct AoeDamage {
    selector: Selector,
    /// `_damageScale`.
    key: String,
    /// `_modifierKey`.
    custom: Option<String>,
}

pub(in crate::parts) fn aoe_damage(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // The box turns with the operator that is being read (322EDAC).
    if !site.to.own {
        node.reject("$type", Targets("require a buff on the operator itself"));
    }
    let wants = wants! {
        "_useAbilitySourceSide": "true",
        "_sourceType": "\"BUFF_SOURCE\"",
        "_targetType": "\"BUFF_OWNER\"",
        "_damageType": "\"MAGICAL\"",
        "_sourceApplyWay": "\"MELEE\"",
        "_excludeTarget": "false",
        "_useRadius": "false",
        "_useAbilitySelector": "false",
        "_buffs": "[]",
        "_attackType": "\"NORMAL\"",
        "_useDamageFromBB": "false",
        "_isNoSourceDamage": "false",
        "_checkTargetAlive": "false",
        "_maxTargetCountKey": "\"\"",
        "_filterType": "\"ALL\"",
    };
    require(node, Targets, wants);
    // Each only under its flag above.
    let unused = &[
        "_abilityName",
        "_damageKey",
        "_radius",
        "_useDynamicTreeForRadius",
    ];
    node.ignore(Unused::Native, unused);
    let effects = &[
        "_createEffect",
        "_hitEffectKey",
        "_hitEffectUseSourceFaceTo",
    ];
    node.ignore(Unused::Battle, effects);
    let options = TargetOptions::read(node).and_then(|options| {
        let known = matches!(options.side, TargetSide::Opposite) && options.motion == (true, false);
        let rule = Targets("require ENEMY and WALK_ONLY");
        node.judge(|f| {
            f.check(known, "_targetOptions", rule);
            Ok(())
        })
    });
    let reach = key(node, "_rangeId").and_then(|range| {
        let rule = Data("require a range with grids");
        tiles(site.t.ranges, range).ok_or_else(|| node.reject("_rangeId", rule))
    });
    let key = key(node, "_damageScale");
    let custom = optional_key(node, "_modifierKey");
    // 322ED98.
    if site.board.text("range_id").is_some() {
        node.reject("blackboard[range_id]", Targets("require none"));
    }
    options?;
    let rules = Rules {
        blocked_first: false,
        side: TargetSide::Opposite,
        ground_only: true,
        first: None,
        sort: sorts(0).expect("ALL is a kind"),
        limit: Limit::Most(128),
    };
    Ok(Box::new(AoeDamage {
        selector: Selector {
            rules,
            reach: reach?,
        },
        key: key?.to_owned(),
        custom: custom?,
    }))
}

impl ActionNode for AoeDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, ActionTargetType::BuffSource);
        let around = battle.action_target(snapshot, ActionTargetType::BuffOwner);
        let Some((source, around)) = source.zip(around) else {
            return false;
        };
        let content = Content {
            damage: DamageType::Arts,
            base: Base::Current,
            scale: battle.fp(board, &self.key, 1.),
            buffs: Arc::new([]),
        };
        for target in battle.select(around, &self.selector) {
            let atk = battle.unit(source).atk();
            let mut hit = battle.hit(Some(source), target, atk, &content);
            // 322F34C, then 322F360.
            add_keys(&mut hit, self.custom.as_deref(), battle, board);
            battle.apply_modifier(target, &mut hit, false);
        }
        true
    }
}
