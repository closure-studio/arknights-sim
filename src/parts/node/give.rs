//! Buff creation outside the parent buff's own unit.
use super::{Site, buff, flow, target};
use crate::engine::{
    BattleController, OptionsData, TargetOptions,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::BuffData;
use crate::read::{Object, Result, Rule::Data};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

// 31B1188 overrides only allowedSource, not CreateBuff's collection or execution.
#[derive(Debug)]
struct AllowAll(Box<dyn ActionNode>);

pub(in crate::parts) fn allow_all(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    for key in [
        "_hookEffectKeyFromSourceProjectile",
        "_inherateSourceProjectileFromParentBuff",
    ] {
        if o.field.value.get(key).is_some_and(|v| v != false) {
            return Err(o.reject(key, Data("require false outside a parent buff")));
        }
    }
    Ok(Box::new(AllowAll(buff::create_buff(o, site)?)))
}

impl ActionNode for AllowAll {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        from: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        self.0.execute(b, me, board, from, s)
    }
}

/// CreateBuffToCastedTargets 31BB284: snapshot the board once, even if a child writes to it.
#[derive(Debug)]
struct Casted {
    source: ActionTargetType,
    data: Arc<BuffData>,
    derived: Option<bool>,
}
pub(in crate::parts) fn casted(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let new = o.get("_buff")?.object()?;
    Ok(Box::new(Casted {
        source: target(o, "_buffSource")?,
        data: buff::new_buff(o, new, None, site)?,
        derived: buff::derived(o)?,
    }))
}
impl ActionNode for Casted {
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
        let (Some(source), Some(parent)) = (b.action_target(s, self.source), s.buff) else {
            return false;
        };
        let Some(ptr) = b.buff_ability(parent) else {
            return false;
        };
        let Some(a) = ptr.lock(b).filter(|a| b.damage_node(a).is_some()) else {
            return false;
        };
        let targets = &b.ability(a).cast.targets;
        if targets.is_empty() {
            return false;
        }
        let given = crate::entity::AbilityBuff {
            data: self.data.clone(),
            board: Arc::new(b.board(board).clone()),
        };
        for p in targets.clone() {
            let Some(to) = p.lock(b) else { continue };
            let child = b.new_buff(to, Some(source), &given, Some(&ptr));
            if let (Some(child), Some(ends)) = (child, self.derived) {
                b.derive(child, parent, ends);
            }
        }
        false
    }
}

#[derive(Debug)]
struct Layer {
    source: ActionTargetType,
    options: Arc<OptionsData>,
    data: Arc<BuffData>,
}

pub(in crate::parts) fn layer(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let data = o.get("_buff")?.object()?;
    Ok(Box::new(Layer {
        source: target(o, "_source")?,
        options: flow::options(o)?,
        data: buff::new_buff(o, data, None, site)?,
    }))
}
impl ActionNode for Layer {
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
        let (Some(source), Some(parent)) = (b.action_target(s, self.source), s.buff) else {
            return false;
        };
        let options = TargetOptions::bind(self.options.clone(), b, source);
        // 8DB7CB0 / 8DB7CC4: the enumerator counts down from the initial size.
        for i in (0..b.tables().all().len()).rev() {
            let Some(&to) = b.tables().all().get(i) else {
                continue;
            };
            if b.unit(to).map_layer == b.unit(source).map_layer && options.verify(b, to) {
                b.create_buff(
                    (to, Some(source)),
                    &self.data,
                    self.data.join(b.board(board)),
                    b.buff_ability(parent).as_ref(),
                    None,
                );
            }
        }
        true
    }
}
