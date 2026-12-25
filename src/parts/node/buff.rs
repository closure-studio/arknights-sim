//! Nodes that make buffs and end them.
use super::{Comes, Created, Site, Subject, require, target, wants};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, BuffEvent, BuffId};
use crate::entity::{AbilityBuff, BuffData, Flag};
use crate::parts::buff::{check, gives, read};
use crate::read::Rule::{Buffs, Data, Projectiles};
use crate::read::{Field, Object, Result, Unused, every};
use std::sync::Arc;

/// FinishBuff 31AF574: the buff that runs it ends.
#[derive(Debug)]
struct FinishBuff {
    /// `_updateOverrideMap`: the next one of its group acts at once.
    updates: bool,
}

pub(in crate::parts) fn finish_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // Without a stack its one count goes to zero, which ends it just so (27421A8-220C).
    node.ignore(Unused::Native, &["_decCntIfStack"]);
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishBuff { updates }))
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
        let Some(BuffId { target, uid }) = snapshot.buff else {
            return false;
        };
        battle.mark_finish(target, uid, self.updates);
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
        let Some(BuffId { target, uid }) = snapshot.buff else {
            return false;
        };
        battle.end_derived(target, uid, self.updates);
        true
    }
}

/// ClearAllBuffs 31BFEF8.
#[derive(Debug)]
struct ClearAllBuffs {
    target: ActionTargetType,
    /// The keys that stay.
    kept: Vec<String>,
}

pub(in crate::parts) fn clear_all_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // No buff here is durable.
    node.ignore(Unused::Native, &["_alsoRemoveDurableBuff"]);
    let target = target(node, "_targetType");
    let kept = node.get("_retainedBuffsWhenClear")?;
    let mut keys = Vec::new();
    if !kept.value.is_null() {
        keys = every(kept.items()?.map(|key| key.string().map(str::to_owned)))?;
    }
    Ok(Box::new(ClearAllBuffs {
        target: target?,
        kept: keys,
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
        let Some(target) = target.filter(|&id| battle.valid_target(id)) else {
            return false;
        };
        battle.clear_but(target, &self.kept);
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
    let wants = wants! { "_inherateSourceProjectileFromParentBuff": "false" };
    require(node, Projectiles, wants);
    node.ignore(Unused::Battle, &["_hookEffectKeyFromSourceProjectile"]);
    let owner = owner?;
    let derived = node.get("_isDerivedBuff").and_then(|derived| {
        let flag = derived.bool()?;
        // Those of one buff are on its own unit.
        let rule = Buffs("require false for a buff on another unit");
        derived.check(!flag || owner == ActionTargetType::BuffOwner, rule);
        Ok(flag)
    });
    let ends = node.bool("_finishDerivedBuffIfParentFinish");
    // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
    if site.event == BuffEvent::BuffStart && site.to.grouped {
        let rule = "require no CreateBuff in the start of a buff that shares its key";
        node.reject("$type", Buffs(rule));
    }
    let new = node.get("_buff").and_then(Field::object);
    let data = new_buff(node, new?, owner, site)?;
    Ok(Box::new(CreateBuff {
        owner,
        source,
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
        let given = AbilityBuff {
            data: Arc::clone(&self.data),
            board: battle.board(board).clone().into(),
        };
        let uid = battle.new_buff(owner, source, &given);
        if let Some((parent, ends)) = snapshot.buff.zip(self.derived) {
            battle.derive(BuffId { target: owner, uid }, parent, ends);
        }
        true
    }
}

/// The BuffData `new` that `node` gives this `owner`, for which `site` learns what a run can create.
fn new_buff(
    node: &Object<'_>,
    mut new: Object<'_>,
    owner: ActionTargetType,
    site: &mut Site<'_, '_>,
) -> Result<Arc<BuffData>> {
    let data = read(&mut new, &[gives(6, Flag::Undeadable)]).map(|data| {
        // With the board that it has as far as loading knows.
        let board = data.join(site.board);
        let checked = new.judge(|f| check(f, &data, &board));
        (Arc::new(data), board, checked)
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
        comes: match site.to.comes {
            Comes::Own => Comes::Given,
            comes => comes,
        },
        whose: site.to.whose.of(owner, site.event),
        grouped: !data.alone,
    };
    site.t.created.push(Created {
        whose: to.whose,
        given: AbilityBuff {
            data: Arc::clone(&data),
            board: site.board.clone().into(),
        },
    });
    // One that creates itself is known from here on.
    if !site.names.contains(&(next, to)) {
        let names = [site.names, &[(next, to)]].concat();
        site.t.read(&names, &board, site.user)?;
    }
    Ok(data)
}
