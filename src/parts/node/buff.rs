//! Nodes that make buffs and end them.
use super::{Site, Subject, User, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::buff_event::Aims;
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, BlackboardValue, Fp};
use crate::entity::{Attribute, BuffData, COMBOS, Terms};
use crate::parts::buff::{check, request};
use crate::read::Rule::Data;
use crate::read::{Field, Object, Result, Unused, every};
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
pub(in crate::parts) fn combo(v: &mut Object<'_>, immune: bool) -> Node {
    let field = v.get("_abnormalCombo")?;
    let key = field.string()?;
    let index = COMBOS
        .iter()
        .position(|(name, _)| *name == key)
        .ok_or_else(|| field.reject(Data("require an AbnormalCombo")))?;
    Ok(Box::new(Combo {
        target: target(v, "_targetType")?,
        mask: 1 << index,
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
    data: Arc<BuffData>,
}

pub(in crate::parts) fn create_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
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
    let new = node.get("_buff").and_then(Field::object);
    let data = new_buff(node, new?, owner, site)?;
    Ok(Box::new(CreateBuff {
        owner,
        source,
        inherit_shot,
        derived: if derived? { Some(ends?) } else { None },
        data,
    }))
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
        let source = self.source.unwrap_or(ActionTargetType::BuffSource);
        let source = battle.action_target(snapshot, source);
        // 31B15B4: with a copy of the board as it is now.
        let copy = self.data.join(battle.board(board));
        let ability = snapshot.buff.and_then(|buff| battle.buff_ability(buff));
        let shot = snapshot
            .buff
            .filter(|_| self.inherit_shot)
            .and_then(|buff| battle.buff_projectile(buff));
        let new = battle.create_buff((owner, source), &self.data, copy, ability.as_ref(), shot);
        if let (Some(new), Some(parent), Some(ends)) = (new, snapshot.buff, self.derived) {
            battle.derive(new, parent, ends);
        }
        true
    }
}

/// The BuffData `new` that `node` gives this `owner`, with the nodes of its template.
pub(super) fn new_buff(
    node: &Object<'_>,
    mut new: Object<'_>,
    owner: ActionTargetType,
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
    let (data, board, checked) = data?;
    checked?;
    let next = data.template.as_deref().expect("one that is read has it");
    if !site.t.has(next) {
        let field = format!("_buff.templateKey {next}");
        return Err(node.reject(&field, Data("require a template of this name")));
    }
    let to = Subject {
        own: site.to.own
            && match owner {
                ActionTargetType::BuffOwner => true,
                ActionTargetType::Target => site.event.row().aims == Aims::Owner,
                _ => false,
            },
    };
    // One that creates itself is known from here on.
    if !site.names.contains(&(next, to)) {
        let names = [site.names, &[(next, to)]].concat();
        site.t.read(&names, &board, site.user)?;
    }
    Ok(data)
}
