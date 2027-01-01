//! Nodes that make buffs and end them.
use super::{BUFF_KEY, BuffKey, Site, Subject, User, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Blackboard, BlackboardValue, BuffId, By, Fp};
use crate::entity::{ATTRIBUTES, Attribute, BuffData, COMBOS, Operation, Terms};
use crate::parts::buff::{OPERATIONS, check, request};
use crate::read::Rule::Data;
use crate::read::{Field, Fields, Object, Result, Unused, every};
use serde_json::Value;
use std::sync::Arc;

/// FinishBuff 31AF574: the buff that runs it ends.
#[derive(Debug)]
struct FinishBuff {
    /// `_updateOverrideMap`: the next one of its group acts at once.
    updates: bool,
    /// `_decCntIfStack`: it only loses one of its stack, unless that was the last.
    unstacks: bool,
}

pub(in crate::parts) fn finish_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let unstacks = node.bool("_decCntIfStack");
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishBuff {
        updates,
        unstacks: unstacks?,
    }))
}

impl ActionNode for FinishBuff {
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
        let Some(own) = snapshot.buff else {
            return false;
        };
        if self.unstacks {
            battle.unstack_buff(own, 1, false, self.updates);
        } else {
            battle.mark_finish(own, self.updates);
        }
        true
    }
}

/// FinishDerivedBuff 31B0C64.
#[derive(Debug)]
struct FinishDerivedBuff {
    /// `_updateOverrideMap`.
    updates: bool,
}

pub(in crate::parts) fn finish_derived_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishDerivedBuff { updates }))
}

impl ActionNode for FinishDerivedBuff {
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
        let Some(own) = snapshot.buff else {
            return false;
        };
        battle.end_derived(own, self.updates);
        true
    }
}

/// ClearAllBuffs 31BFEF8.
#[derive(Debug)]
struct ClearAllBuffs {
    target: ActionTargetType,
    /// The keys that stay. Without any, every buff goes (31C003C).
    kept: Vec<String>,
    /// `_alsoRemoveDurableBuff`, else the durable ones stay with them.
    durable: bool,
}

pub(in crate::parts) fn clear_all_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let durable = node.bool("_alsoRemoveDurableBuff");
    let target = target(node, "_targetType");
    let kept = node.get("_retainedBuffsWhenClear")?;
    let mut keys = Vec::new();
    if !kept.value.is_null() {
        keys = every(kept.items()?.map(|key| key.string().map(str::to_owned)))?;
    }
    Ok(Box::new(ClearAllBuffs {
        target: target?,
        kept: keys,
        durable: durable?,
    }))
}

impl ActionNode for ClearAllBuffs {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let Some(target) = target.filter(|&id| battle.alive(id)) else {
            return false;
        };
        if self.kept.is_empty() {
            battle.clear_buffs(target);
        } else {
            battle.clear_buffs_but(target, &self.kept, self.durable);
        }
        true
    }
}

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
struct AssignToShot(Vec<String>);
pub(in crate::parts) fn to_shot(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(AssignToShot(v.words("_blackboardKeys")?)))
}
impl ActionNode for AssignToShot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31A7C10: assign existing entries to the live payload; do not replace the board.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = s.projectile.filter(|_| !self.0.is_empty()) else {
            return false;
        };
        let to = b.shot(id).payload.board.clone();
        for key in &self.0 {
            if let Some(value) = b.board(board).get(key).cloned() {
                b.write(Some(&to), key, value);
            }
        }
        true
    }
}

#[derive(Debug)]
struct AssignFromShot(String, String, bool);
pub(in crate::parts) fn from_shot(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(Unused::Native, &["_targetType"]);
    Ok(Box::new(AssignFromShot(
        v.string("_blackboardKey")?.into(),
        v.string("_targetBlackboardKey")?.into(),
        v.bool("_useSnapshotProjectile")?,
    )))
}
impl ActionNode for AssignFromShot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.0.is_empty() || self.1.is_empty() {
            return false;
        }
        let id = if self.2 {
            s.projectile
        } else {
            s.buff
                .and_then(|buff| b.buff_projectile(buff))
                .and_then(|p| p.lock(b))
        };
        let Some(id) = id else {
            return false;
        };
        let value = b.fp(Some(&b.shot(id).payload.board), &self.0, 0.);
        b.write(board, &self.1, BlackboardValue::Number(value.as_float()));
        true
    }
}

/// 31BDEC8 → 27B85D0 → 2753708. The last trigger publishes false before its actions.
#[derive(Debug)]
struct CheckTriggerableBuffsByKeys {
    target: ActionTargetType,
    exclude: bool,
    keys: Vec<String>,
}
pub(in crate::parts) fn triggerable_keys(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(CheckTriggerableBuffsByKeys {
        target: target(v, "_targetType")?,
        exclude: v.bool("_excludeThisBuff")?,
        keys: v.words("_buffKeys")?,
    }))
}
impl ActionNode for CheckTriggerableBuffsByKeys {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        let buffs = &b.unit(target).buffs;
        !self.keys.is_empty()
            && buffs.listed().any(|uid| {
                (!self.exclude || s.buff != Some(BuffId { target, uid }))
                    && buffs.acts(uid)
                    && buffs.state(uid).is_some_and(|state| {
                        state.triggerable && self.keys.contains(&state.data.key)
                    })
            })
    }
}

#[derive(Debug)]
struct CheckTriggerable;
pub(in crate::parts) fn triggerable(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(CheckTriggerable))
}
impl ActionNode for CheckTriggerable {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        s.buff
            .and_then(|f| b.any_unit(f.target)?.buffs.state(f.uid))
            .is_some_and(|f| f.triggerable)
    }
}

#[derive(Debug)]
struct Combo {
    target: ActionTargetType,
    mask: u64,
    unset: bool,
    strict: Option<bool>,
}
/// The bit of the `_abnormalCombo`.
pub(super) fn combo_bit(v: &mut Object<'_>) -> Result<u64> {
    let field = v.get("_abnormalCombo")?;
    let key = field.string()?;
    let index = COMBOS.iter().position(|(name, _)| *name == key);
    let index = index.ok_or_else(|| field.reject(Data("require an AbnormalCombo")))?;
    Ok(1 << index)
}
pub(in crate::parts) fn combo(v: &mut Object<'_>, immune: bool) -> Node {
    let mask = combo_bit(v)?;
    Ok(Box::new(Combo {
        target: target(v, "_targetType")?,
        mask,
        unset: v.bool("_isUnset")?,
        strict: (!immune).then(|| v.bool("_strictCombo")).transpose()?,
    }))
}
impl ActionNode for Combo {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        let flags = &b.unit(id).attributes.flags;
        self.unset
            != match self.strict {
                Some(strict) => flags.combo(self.mask, strict),
                None => flags.combo_immune(self.mask),
            }
    }
}

#[derive(Debug)]
struct AtkToHpRecovery(ActionTargetType);
pub(in crate::parts) fn recovery(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let from = if v.bool("_getAtkFromTarget")? {
        v.ignore(Unused::Native, &["_getAtkTargetType"]);
        ActionTargetType::Target
    } else {
        target(v, "_getAtkTargetType")?
    };
    Ok(Box::new(AtkToHpRecovery(from)))
}
impl ActionNode for AtkToHpRecovery {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(f), Some(id)) = (s.buff, b.action_target(s, self.0)) else {
            return false;
        };
        let ratio = b.fp(board, "atk_to_hp_recovery_ratio", 0.);
        if ratio.above(Fp::default()) {
            let addition = b.unit(id).atk() * ratio;
            b.update_terms(f, Attribute::HpRecovery, |terms| {
                *terms = Terms {
                    addition,
                    ..Terms::default()
                }
            });
        }
        true
    }
}

pub(super) fn attribute(n: &mut Object<'_>) -> Result<Attribute> {
    let field = n.get("_attributeType")?;
    let name = field.string()?;
    ATTRIBUTES
        .iter()
        .find(|row| row.name.eq_ignore_ascii_case(name))
        .map(|row| row.attribute)
        .ok_or_else(|| field.reject(Data("require an attribute")))
}

// 27426CC replaces all four terms, unlike the single-slot overload 274327C.
pub(super) fn replace_terms(
    b: &mut BattleController,
    own: BuffId,
    attr: Attribute,
    op: Operation,
    value: Fp,
) {
    b.update_terms(own, attr, |terms| {
        *terms = Terms::default();
        *terms.of(op) = value;
    });
}

#[derive(Debug)]
struct ByBoard {
    target: ActionTargetType,
    attribute: Attribute,
    operation: Operation,
    key: Option<String>,
}

pub(in crate::parts) fn by_board(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(ByBoard {
        target: target(n, "_targetType")?,
        attribute: attribute(n)?,
        operation: super::one_of(
            n,
            "_formulaType",
            &OPERATIONS,
            Data("require a FormulaItemType"),
        )?,
        key: super::optional_key(n, "_valueKey")?,
    }))
}

impl ActionNode for ByBoard {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    // 321A8E0: the target only gates the write to the running buff.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(own), Some(_), Some(key)) = (s.buff, b.action_target(s, self.target), &self.key)
        else {
            return false;
        };
        let value = b.fp(board, key, 0.);
        replace_terms(b, own, self.attribute, self.operation, value);
        true
    }
}

/// AttributeModifierWithCertainBuffCount.Execute 31BE674.
#[derive(Debug)]
struct ByCount {
    target: ActionTargetType,
    attribute: Attribute,
    operation: Operation,
    key: Option<String>,
    max: i32,
    min_one: bool,
    output: Option<String>,
}

pub(in crate::parts) fn by_count(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let output = if n.bool("_writeModifyValueToBB")? {
        super::optional_key(n, "_writeToBBKey")?
    } else {
        n.ignore(Unused::Native, &["_writeToBBKey"]);
        None
    };
    Ok(Box::new(ByCount {
        target: target(n, "_targetType")?,
        attribute: attribute(n)?,
        operation: super::one_of(
            n,
            "_formulaType",
            &OPERATIONS,
            Data("require a FormulaItemType"),
        )?,
        key: super::optional_key(n, "_buffKey")?,
        max: n.int("_maxCnt")?,
        min_one: n.bool("_useOneAsMinCnt")?,
        output,
    }))
}
impl ActionNode for ByCount {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(own) = s.buff else { return false };
        let id = b.action_target(s, self.target);
        let Some(bb) = b.unit(own.target).buffs.board(own.uid) else {
            return false;
        };
        let bb = b.board(Some(bb));
        let max = bb.int("max_stack_cnt");
        let base = bb.number(self.attribute.row().name);
        // 31BE788 stores the last limit on the template node, not on its individual buff.
        let slot = me.value(b, Fp::from(self.max));
        if let Some(max) = max {
            *slot = Fp::from(max);
        }
        let max = *slot;
        let (Some(id), Some(key), Some(base)) = (id, &self.key, base) else {
            return false;
        };
        if max < Fp::from(1) {
            return false;
        }
        let count = b.stack_of(id, key, By::Anyone, false);
        let count = if self.min_one && count == 0 { 1 } else { count };
        let value =
            (Fp::from(count) / max).clamp(Fp::default(), Fp::from(1)) * Fp::from_float(base);
        replace_terms(b, own, self.attribute, self.operation, value);
        if let (Some(board), Some(key)) = (board, &self.output) {
            b.write(Some(board), key, BlackboardValue::Number(value.as_float()));
        }
        true
    }
}

/// CreateBuff 31B13F0.
#[derive(Debug)]
struct CreateBuff {
    owner: ActionTargetType,
    /// `_specialBuffSource`, if it counts. Any other new buff has the source of the one that runs the
    /// node (31B14FC).
    source: Option<ActionTargetType>,
    /// `_finishDerivedBuffIfParentFinish` of one with `_isDerivedBuff`, which ends with the one that
    /// runs the node.
    derived: Option<bool>,
    inherit_shot: bool,
    data: Grant,
    count: Option<Count>,
    fail_if_not_added: bool,
}

#[derive(Debug)]
struct Count {
    key: Option<String>,
    count: i32,
    peeling: i32,
}

#[derive(Debug)]
struct AttachDerived {
    source: ActionTargetType,
    key: String,
    host: bool,
    ends: bool,
    orphan: bool,
}

pub(in crate::parts) fn attach_derived(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = BuffKey::read(n, "_buffKey", "_loadFromBlackboard")?;
    // Unlike CreateBuffById, 31C43F4 keeps the selected key for the next execution.
    if key.from_board {
        return Err(n.reject(
            "_loadFromBlackboard",
            Data("require a static parent buff key"),
        ));
    }
    Ok(Box::new(AttachDerived {
        source: target(n, "_sourceType")?,
        key: key
            .own
            .ok_or_else(|| n.reject("_buffKey", Data("require a parent buff key")))?,
        host: n.bool("_attachToSourceHost")?,
        ends: n.bool("_finishDerivedBuffIfParentFinish")?,
        orphan: n.bool("_finishDerivedBuffIfNoParent")?,
    }))
}
impl ActionNode for AttachDerived {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(mut id) = b
            .action_target(s, self.source)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        if self.host {
            let Some(host) = b.host_of(id) else {
                return false;
            };
            id = host;
        }
        let parent = b.enabled_buffs(id, &self.key, By::Anyone).next();
        if let Some(child) = s.buff {
            if let Some(parent) = parent {
                b.derive(child, parent, self.ends);
            } else if self.orphan {
                b.mark_finish(child, true);
            }
        }
        true
    }
}

/// AttachAsDerivedBuff 31C45EC / Buff.AddDerivedBuffSafe 2743B60.
#[derive(Debug)]
struct AttachAsDerived {
    source_type: ActionTargetType,
    key: BuffKey,
    finish_if_parent: bool,
    buff: Arc<BuffData>,
    use_snapshot_source: bool,
    filter_by_source: bool,
    buff_source_type: ActionTargetType,
    use_parent_source: bool,
    parent_source: ActionTargetType,
    create_by_source: bool,
    create_source: ActionTargetType,
}

pub(in crate::parts) fn attach_as_derived(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source_type = target(n, "_sourceType")?;
    let key = BuffKey::read(n, "_buffKey", "_loadFromBlackboard")?;
    let finish_if_parent = n.bool("_finishDerivedBuffIfParentFinish")?;
    let buff = n.get("_buff")?.object()?;
    let buff = new_buff(n, buff, source_type, site)?;
    let use_snapshot_source = n.bool("_useSnapshotSource")?;
    let filter_by_source = n.bool("_filterBuffBySource")?;
    let buff_source_type = target(n, "_buffSourceType")?;
    let use_parent_source = n.bool("_useParentBuffSource")?;
    let parent_source = target(n, "_parentBuffSource")?;
    let create_by_source = n.bool("_createBuffBySource")?;
    let create_source = target(n, "_createBuffSource")?;
    Ok(Box::new(AttachAsDerived {
        source_type,
        key,
        finish_if_parent,
        buff,
        use_snapshot_source,
        filter_by_source,
        buff_source_type,
        use_parent_source,
        parent_source,
        create_by_source,
        create_source,
    }))
}

impl ActionNode for AttachAsDerived {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b
            .action_target(s, self.source_type)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        if self.use_snapshot_source && s.buff.is_none() {
            return false;
        }
        let filter_src = b.action_target(s, self.buff_source_type);
        if self.filter_by_source && filter_src.is_none() {
            return false;
        }
        let parent_holder = if self.use_parent_source {
            let Some(h) = b
                .action_target(s, self.parent_source)
                .filter(|&id| b.any_unit(id).is_some())
            else {
                return false;
            };
            h
        } else {
            owner
        };
        let key = self.key.get(b, board).unwrap_or_default();
        let by = if self.filter_by_source {
            By::Only(filter_src)
        } else {
            By::Anyone
        };
        let Some(parent) = b.enabled_buffs(parent_holder, &key, by).next() else {
            return true;
        };
        let child_source = if self.create_by_source {
            b.action_target(s, self.create_source)
        } else if self.use_snapshot_source {
            s.buff
                .and_then(|bf| b.any_unit(bf.target)?.buffs.source(bf.uid)?.lock(b))
        } else {
            None
        };
        let given = crate::entity::AbilityBuff {
            data: Arc::clone(&self.buff),
            board: Arc::new(b.board(board).clone()),
        };
        if let Some(child) = b.new_buff(owner, child_source, &given, None) {
            b.derive(child, parent, self.finish_if_parent);
        }
        true
    }
}

pub(super) fn derived(n: &mut Object<'_>) -> Result<Option<bool>> {
    let enabled = n.bool("_isDerivedBuff")?;
    if enabled {
        Ok(Some(n.bool("_finishDerivedBuffIfParentFinish")?))
    } else {
        n.ignore(Unused::Native, &["_finishDerivedBuffIfParentFinish"]);
        Ok(None)
    }
}

/// CreateBuffs.Execute 31B3DBC.
pub(in crate::parts) fn multiple(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let owner = target(n, "_buffOwner")?;
    let mut pair = n.get("_buffPair")?.object()?;
    let count = Count {
        key: pair.bool("useBlackboard")?.then(|| "times".into()),
        count: pair.int("count")?,
        peeling: pair.int("peeling")?,
    };
    let buff = pair.get("buff")?.object()?;
    let data = new_buff(&pair, buff, owner, site);
    pair.close();
    Ok(Box::new(CreateBuff {
        owner,
        source: None,
        inherit_shot: false,
        derived: derived(n)?,
        data: Grant::Fixed(data?),
        count: Some(count),
        fail_if_not_added: false,
    }))
}

/// 31BC568 tests the request before AddBuff resolves a database entry.
pub(in crate::parts) fn stacked(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let owner = target(n, "_buffOwner")?;
    let count = Count {
        key: super::optional_key(n, "_stackCntKey")?,
        count: n.int("_stackCnt")?,
        peeling: 0,
    };
    let buff = n.get("_buff")?;
    let mut raw = buff.clone().object()?;
    let kind = crate::read::Fields::member(
        &mut raw,
        "overrideType",
        crate::parts::buff::OVERRIDE_TYPE,
        Data("require an OverrideType"),
    )?;
    let disabled = n.bool("_isDisableOverrideBuff")? && raw.bool("disableOverride")?;
    Ok(Box::new(CreateBuff {
        owner,
        source: None,
        inherit_shot: false,
        derived: derived(n)?,
        data: Grant::Fixed(new_buff(n, buff.object()?, owner, site)?),
        count: (kind == 1 || disabled).then_some(count),
        fail_if_not_added: false,
    }))
}

#[derive(Debug)]
struct Random(Vec<CreateBuff>);

pub(in crate::parts) fn random(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if n.bool("_buffWithWeight")? {
        return Err(n.reject(
            "_buffWithWeight",
            Data("weighted pairs retain mutable weights between draws"),
        ));
    }
    let derived = derived(n)?;
    let pairs = every(n.get("_datas")?.indexed()?.map(|field| {
        let mut pair = field.object()?;
        pair.ignore(Unused::Native, &["weight", "weightKey"]);
        let owner = target(&mut pair, "buffOwner")?;
        let buff = pair.get("buff")?.object()?;
        let data = new_buff(&pair, buff, owner, site)?;
        pair.close();
        Ok(CreateBuff {
            owner,
            source: None,
            derived,
            inherit_shot: false,
            data: Grant::Fixed(data),
            count: None,
            fail_if_not_added: false,
        })
    }))?;
    Ok(Box::new(Random(pairs)))
}

impl ActionNode for Random {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    // 31B2BE4: choose before resolving the owner, never retry a refused grant.
    fn execute(
        &self,
        b: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(pick) = b.random_imp().uniform(&self.0) else {
            return false;
        };
        pick.execute(b, me, board, source, s)
    }
}

// A string copied from a live board could select an entry that loading has never seen.
pub(super) fn check_key_write(n: &Object<'_>, class: &str) -> Result<()> {
    let v = n.field.value;
    let key = |value: &Value| {
        value
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(BUFF_KEY))
    };
    let field = match class {
        "AssignBuffBlackboardFromOthers" | "AssignGlobalBuffBlackboardToBB" => "_blackboardKey",
        "AssignBuffBlackboardFromAbility" => "_assignedBlackboardKey",
        "AssignValueToBB"
            if v["_assignString"] == true
                && v["_keySource"] == "CONSTANT"
                && v["_blackboardSource"] == "CURRENT" =>
        {
            "_blackboardKey"
        }
        "AssignBuffBlackboard" | "AssignGlobalBlackboardToBlackboard"
            if v["_assignString"] == true =>
        {
            "_blackboardKey"
        }
        "ModifyAbilityBlackboard" if v["_assignString"] == true => "_blackboardKeys",
        "AssignUidToBuffBlackBoard" => "_blackBoardKey",
        "AssignCardUIDToBlackBoard"
            if v["_assignAsString"] == true && v["_assignAsKey"] == false =>
        {
            "_blackBoardKey"
        }
        "TriggerAbilityMergeBB"
            if v["_assignBBKeys"]
                .as_array()
                .is_some_and(|ks| ks.iter().any(key)) =>
        {
            return Err(n.reject(
                "_assignBBKeys",
                Data("cannot copy a runtime buff_key to an ability"),
            ));
        }
        "Loop" if v["_useMappingList"] == true => {
            for row in v["_keyMappingList"].as_array().into_iter().flatten() {
                for pair in row["mapping"].as_array().into_iter().flatten() {
                    if key(&pair["target"]) {
                        return Err(n.reject(
                            "_keyMappingList",
                            Data("cannot map a runtime value to buff_key"),
                        ));
                    }
                }
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    if key(&v[field]) {
        return Err(n.reject(field, Data("cannot write an unbounded string to buff_key")));
    }
    Ok(())
}

// EnsureBlackboardDefaultValue may write a literal from any event, including a nested branch.
pub(super) fn defaults<'a>(v: &'a Value, key: &str, ids: &mut Vec<&'a str>) {
    match v {
        Value::Array(values) => values.iter().for_each(|v| defaults(v, key, ids)),
        Value::Object(fields) => {
            if v["$type"].as_str().map(super::node_name) == Some("EnsureBlackboardDefaultValue") {
                for entry in v["_defaultSettings"].as_array().into_iter().flatten() {
                    if entry["key"]
                        .as_str()
                        .is_some_and(|k| k.eq_ignore_ascii_case(key))
                    {
                        ids.extend(entry["valStr"].as_str());
                    }
                }
            }
            fields.values().for_each(|v| defaults(v, key, ids));
        }
        _ => {}
    }
}

#[derive(Debug)]
enum Grant {
    Fixed(Arc<BuffData>),
    ById {
        key: BuffKey,
        literal: Option<Arc<BuffData>>,
    },
    /// The key is `_overrideBuffKeyFormat`, which takes that of the buff that runs the node.
    Named(Arc<BuffData>),
}

/// CreateBuffById.Execute 31B44B8, Entity.AddBuffById 27B7B64.
pub(in crate::parts) fn by_id(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let key = BuffKey::read(n, "_buffKey", "_loadFromBlackboard")?;
    let owner = target(n, "_buffOwner")?;
    let load = |site: &mut Site<'_, '_>, id: &str, field: &str| {
        let path = format!("{}.{field}", n.field.path);
        let user = User {
            path: &path,
            ..site.user
        };
        let data = site
            .t
            .buffs
            .entry(user, id, &Blackboard::default(), |_, _| {})?;
        let board = data.join(site.board);
        n.judge(|f| check(f, &data, &board))?;
        created_template(n, data, board, Some(owner), field, site)
    };
    let literal = key
        .own
        .as_deref()
        .map(|id| load(site, id, "_buffKey"))
        .transpose()?;
    let data = if key.from_board {
        let mut ids = Vec::new();
        for (name, value) in site.board.entries() {
            let BlackboardValue::String(id) = value else {
                continue;
            };
            if name.eq_ignore_ascii_case(BUFF_KEY) {
                ids.push(id.as_str());
            }
        }
        for (name, _) in site.names {
            defaults(&site.t.raw[*name]["eventToActions"], BUFF_KEY, &mut ids);
        }
        for id in ids {
            if id.is_empty() || Some(id) == key.own.as_deref() {
                continue;
            }
            // All users share the node. Keep board alternatives in the run's buff-table index,
            // without satisfying the separate preflight of an element break.
            if site
                .t
                .rows
                .values()
                .any(|row| row.buffs.iter().any(|k| k == id))
            {
                return Err(n.reject(
                    "blackboard[buff_key]",
                    Data("require a buff outside the element break table"),
                ));
            }
            let data = load(site, id, "blackboard[buff_key]")?;
            site.t.breaks.insert(id.into(), data);
        }
        Grant::ById { key, literal }
    } else {
        Grant::Fixed(literal.ok_or_else(|| n.reject("_buffKey", Data("require a fixed buff ID")))?)
    };
    Ok(Box::new(CreateBuff {
        owner,
        source: None,
        inherit_shot: false,
        data,
        derived: derived(n)?,
        count: None,
        fail_if_not_added: n.bool("_failIfNotAdded")?,
    }))
}

/// CheckContainsDerviedBuff.Execute 32D75E8; 2744C44/2744D70 test object validity, not enablement.
#[derive(Debug)]
struct ContainsDerived(Option<String>);

pub(in crate::parts) fn contains_derived(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(ContainsDerived(super::optional_key(
        n,
        "_derviedBuffKey",
    )?)))
}
impl ActionNode for ContainsDerived {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(parent) = s.buff else { return false };
        let buffs = &b.unit(parent.target).buffs;
        (0..)
            .map_while(|i| buffs.derived(parent.uid, i))
            .any(|child| {
                b.any_unit(child.target)
                    .and_then(|u| u.buffs.data(child.uid))
                    .is_some_and(|data| self.0.as_ref().is_none_or(|key| *key == data.key))
            })
    }
}

/// CreateBuffToToken.Execute 31B9AC4, GatherBuffs 31BA040.
#[derive(Debug)]
struct BuffToToken {
    source: ActionTargetType,
    target: ActionTargetType,
    exclude_target: bool,
    exclude_key: Option<String>,
    first: bool,
    derived: Option<bool>,
    data: Arc<BuffData>,
}

pub(in crate::parts) fn to_token(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let exclude_key = if n.bool("_excludeByBuffKey")? {
        Some(n.string("_excludeBuffKey")?.into())
    } else {
        n.ignore(Unused::Native, &["_excludeBuffKey"]);
        None
    };
    let child = n.get("_buffData")?.object()?;
    let source = target(n, "_sourceType")?;
    // Of a token itself token_or_host would give the host.
    let host = site.t.instance_owner.is_none() && site.owns(source);
    Ok(Box::new(BuffToToken {
        source,
        target: target(n, "_targetType")?,
        exclude_target: n.bool("_excludeTarget")?,
        exclude_key,
        first: n.bool("_onlyToFirstTarget")?,
        derived: derived(n)?,
        data: buff_for(n, child, None, host, site)?,
    }))
}

impl ActionNode for BuffToToken {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.operator(s, self.source) else {
            return false;
        };
        let target = b.action_target(s, self.target);
        let tokens: Vec<_> = b.token_or_host(source).take(128).collect();
        for id in tokens {
            if self
                .exclude_key
                .as_ref()
                .is_some_and(|key| b.enabled_buffs(id, key, By::Anyone).next().is_some())
                || self.exclude_target && target == Some(id)
            {
                continue;
            }
            // 31B9D88: copy after exclusions, once per token (an earlier addition may reenter).
            let given = self.data.join(b.board(board));
            let ability = s.buff.and_then(|parent| b.buff_ability(parent));
            let new = b.create_buff(
                (id, Some(source)),
                &self.data,
                given,
                ability.as_ref(),
                None,
            );
            if let (Some(new), Some(parent), Some(ends)) = (new, s.buff, self.derived) {
                b.derive(new, parent, ends);
            }
            if self.first {
                break;
            }
        }
        true
    }
}

pub(in crate::parts) fn create_buff(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(read_create(node, site, None)?))
}

/// CreateBuffUseOverrideBuffKey.Execute 31B1960.
pub(in crate::parts) fn create_named(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let field = "_overrideBuffKeyFormat";
    let format: String = node.string(field)?.into();
    if format.replace("{0}", "").contains(['{', '}']) {
        return Err(node.reject(field, Data("require no other placeholder than {0}")));
    }
    Ok(Box::new(read_create(node, site, Some(format))?))
}

fn read_create(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    named: Option<String>,
) -> Result<CreateBuff> {
    let owner = target(node, "_buffOwner");
    let special = target(node, "_specialBuffSource");
    let source = match node.bool("_useSpecialBuffSource")? {
        true => Some(special?),
        false => None,
    };
    let inherit_shot = node.bool("_inherateSourceProjectileFromParentBuff")?;
    node.ignore(Unused::Battle, &["_hookEffectKeyFromSourceProjectile"]);
    let owner = owner?;
    let derived = node.bool("_isDerivedBuff");
    let ends = node.bool("_finishDerivedBuffIfParentFinish");
    let new = node.get("_buff")?;
    let data = if let Some(format) = named {
        // 31B1A5C gives the clone its key before anybody reads it.
        let mut raw = new.dict()?.clone();
        raw.insert("buffKey".into(), format.into());
        let raw = raw.into();
        let new = Field { value: &raw, ..new };
        Grant::Named(new_buff(node, new.object()?, owner, site)?)
    } else {
        Grant::Fixed(new_buff(node, new.object()?, owner, site)?)
    };
    Ok(CreateBuff {
        owner,
        source,
        inherit_shot,
        count: None,
        fail_if_not_added: false,
        derived: if derived? { Some(ends?) } else { None },
        data,
    })
}

impl ActionNode for CreateBuff {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(owner) = battle.action_target(snapshot, self.owner) else {
            return false;
        };
        let selected;
        let data = match &self.data {
            Grant::Fixed(data) => data,
            // 31B19F4, 31B1A5C
            Grant::Named(data) => {
                let own = snapshot.buff;
                let Some(own) = own.and_then(|own| battle.unit(own.target).buffs.data(own.uid))
                else {
                    return false;
                };
                let mut named = BuffData::clone(data);
                named.key = data.key.replace("{0}", &own.key);
                selected = Arc::new(named);
                &selected
            }
            Grant::ById { key, literal } => {
                let Some(id) = key.get(battle, board).filter(|id| !id.is_empty()) else {
                    return false;
                };
                if Some(&id) == key.own.as_ref() {
                    literal.as_ref().expect("literal checked at load")
                } else {
                    let Some(entry) = battle.game().and_then(|g| g.run.breaks.get(&id)) else {
                        // 27B7C4C throws; report the missing data in the recipient's active mode.
                        let error = crate::read::Log::load::<()>(|log| {
                            Err(log.refuse(
                                "buff_table.json".as_ref(),
                                id,
                                Data("CreateBuffById selected a buff that was not loaded"),
                            ))
                        })
                        .unwrap_err();
                        battle.refuse_mode(
                            owner,
                            battle.unit(owner).mode,
                            crate::entity::Refusal(Arc::new(error)),
                        );
                        return false;
                    };
                    selected = entry.clone();
                    &selected
                }
            }
        };
        let source = self.source.unwrap_or(ActionTargetType::BuffSource);
        let times = self.count.as_ref().map_or(1, |count| {
            let base = count
                .key
                .as_ref()
                .and_then(|key| battle.board(board).int(key))
                .unwrap_or(count.count);
            base.wrapping_add(count.peeling)
        });
        // 31B410C: one copy before the loop, even if a child re-enters the parent.
        let mut copy = data.join(battle.board(board));
        for i in 0..times {
            let source = battle.action_target(snapshot, source);
            let ability = snapshot.buff.and_then(|buff| battle.buff_ability(buff));
            let shot = snapshot
                .buff
                .filter(|_| self.inherit_shot)
                .and_then(|buff| battle.buff_projectile(buff));
            let given = if i + 1 == times {
                std::mem::take(&mut copy)
            } else {
                copy.clone()
            };
            let new = battle.create_buff((owner, source), data, given, ability.as_ref(), shot);
            if let (Some(new), Some(parent), Some(ends)) = (new, snapshot.buff, self.derived) {
                battle.derive(new, parent, ends);
            }
            if self.fail_if_not_added
                && new.is_none_or(|f| battle.unit(f.target).buffs.is_finished(f.uid))
            {
                return false;
            }
        }
        true
    }
}

/// The BuffData `new` that `node` gives this `owner`, with the nodes of its template.
pub(super) fn new_buff(
    node: &Object<'_>,
    new: Object<'_>,
    owner: impl Into<Option<ActionTargetType>>,
    site: &mut Site<'_, '_>,
) -> Result<Arc<BuffData>> {
    buff_for(node, new, owner.into(), false, site)
}

/// `token`: whether only the tokens of the operator that is being read get it.
fn buff_for(
    node: &Object<'_>,
    mut new: Object<'_>,
    owner: Option<ActionTargetType>,
    token: bool,
    site: &mut Site<'_, '_>,
) -> Result<Arc<BuffData>> {
    let user = User {
        path: &new.field.path.clone(),
        ..site.user
    };
    let request = request(&mut new, |_, _| ());
    let data = request.and_then(|request| site.t.buffs.resolve(user, &request));
    let data = data.map(|data| {
        // With the board that it has as far as loading knows.
        let board = data.join(site.board);
        let checked = new.judge(|f| check(f, &data, &board));
        (data, board, checked)
    });
    new.close();
    let (mut data, board, checked) = data?;
    checked?;
    // 31B224C overwrites the serialized key before AddBuff. The node checks its actual key separately.
    if node.field.value["$type"].as_str().map(super::node_name)
        == Some("CreateBuffWithOverrideEffect")
    {
        Arc::make_mut(&mut data).override_effect = None;
    }
    let outer = std::mem::replace(&mut site.t.on_token, token);
    let data = created_template(node, data, board, owner, "_buff.templateKey", site);
    site.t.on_token = outer;
    data
}

fn created_template(
    node: &Object<'_>,
    data: Arc<BuffData>,
    board: Blackboard,
    owner: Option<ActionTargetType>,
    field: &str,
    site: &mut Site<'_, '_>,
) -> Result<Arc<BuffData>> {
    let next = site
        .t
        .buff_template(&data, site.user)
        .expect("one that is read has it");
    if !site.t.has(next) {
        if !site.t.launching.is_empty() {
            // BuffDB.TryGetTemplate returns false for a projectile's absent template; the buff still exists, but has no event actions.
            return Ok(data);
        }
        let field = format!("{field} {next}");
        return Err(node.reject(&field, Data("require a template of this name")));
    }
    let to = Subject {
        own: owner.is_some_and(|owner| site.owns(owner)),
    };
    // One that creates itself is known from here on.
    if !site.names.contains(&(next, to)) {
        let names = [site.names, &[(next, to)]].concat();
        site.t.read(&names, &board, site.user)?;
    }
    Ok(data)
}
