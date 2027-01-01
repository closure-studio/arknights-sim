#![allow(dead_code)]
//! Actions used by dream enemies.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, TargetOptions};
use crate::read::{Fields, Object, Result};

pub(in crate::parts) fn proxy(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56Call {
        target: target(o, "_proxyType")?,
        kind: Call::ProxyDamage,
    }))
}
#[derive(Debug)]
enum Call {
    ProxyDamage,
    Create,
    Finish,
    Refresh,
    Burst,
    Healing,
}
#[derive(Debug)]
struct Act56Call {
    target: ActionTargetType,
    kind: Call,
}
impl ActionNode for Act56Call {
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
        match self.kind {
            Call::ProxyDamage => crate::parts::env::dream::handle_proxy_damage(
                b,
                id,
                &mut s.modifier,
            ),
            Call::Create => crate::parts::env::dream::create_proxy_for_character(b, id),
            Call::Finish => crate::parts::env::dream::finish_proxy_for_character(b, id),
            Call::Refresh => crate::parts::env::dream::refresh_character_state(b, id),
            Call::Burst => crate::parts::env::dream::apply_skill_start_burst(b, id),
            Call::Healing => crate::parts::env::dream::handle_healing(b, id, &s.modifier),
        }
    }
}
const KEY: &str = "env_056_act56side_dreamkeeper_manager_iter2";

pub(in crate::parts) fn manager_read(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56State(
        target(o, "_characterType")?,
        o.bool("_isDreamkeeper")?,
    )))
}
fn call(o: &mut Object<'_>, name: &'static str, kind: Call) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Act56Call {
        target: target(o, name)?,
        kind,
    }))
}
pub(in crate::parts) fn iter2_create(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", Call::Create)
}
pub(in crate::parts) fn iter2_finish(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", Call::Finish)
}
pub(in crate::parts) fn iter2_refresh(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", Call::Refresh)
}
pub(in crate::parts) fn iter2_burst(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    call(o, "_characterType", Call::Burst)
}
pub(in crate::parts) fn iter2_heal(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    call(o, "_targetType", Call::Healing)
}

#[derive(Debug)]
struct Act56State(ActionTargetType, bool);
impl ActionNode for Act56State {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        if !b.is_character(id) {
            return false;
        }
        if b.env(KEY).is_none() {
            return false;
        }
        crate::parts::env::dream::set_dreamkeeper_state(b, id, self.1)
    }
}

pub(in crate::parts) fn compensation(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Noop))
}
#[derive(Debug)]
struct Noop;
impl ActionNode for Noop {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        false
    }
}

pub(in crate::parts) fn check_can_use(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(CheckCanUse(target(o, "_targetType")?)))
}
#[derive(Debug)]
struct CheckCanUse(ActionTargetType);
impl ActionNode for CheckCanUse {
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
        b.action_target(s, self.0)
            .is_some_and(|id| b.unit(id).can_use_ability())
    }
}

pub(in crate::parts) fn assign_all(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignAll {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default().into(),
        filter_source: o.bool("_filterBuffSource")?,
        snapshot: o.bool("_writeToSnapshotBuffBlackboard")?,
        execute: o.bool("_writeToExecuteBlackboard")?,
    }))
}
#[derive(Debug)]
struct AssignAll {
    target: ActionTargetType,
    source: ActionTargetType,
    buff: String,
    filter_source: bool,
    snapshot: bool,
    execute: bool,
}
impl ActionNode for AssignAll {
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
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.buff.is_empty() {
            return false;
        }
        let by = if self.filter_source {
            let Some(source) = b.action_target(s, self.source) else {
                return false;
            };
            By::Only(Some(source))
        } else {
            By::Anyone
        };
        let Some(found) = b.enabled_buffs(id, &self.buff, by).next() else {
            return false;
        };
        let Some(from) = b.unit(id).buffs.board(found.uid).cloned() else {
            return false;
        };
        if self.snapshot {
            if let Some(buff) = s.buff {
                if let Some(to) = b.unit(buff.target).buffs.board(buff.uid).cloned() {
                    b.extend_board(&to, &b.board(Some(&from)).clone());
                }
            }
        }
        if self.execute {
            if let Some(to) = board {
                b.extend_board(to, &b.board(Some(&from)).clone());
            }
        }
        true
    }
}
use crate::engine::By;

pub(in crate::parts) fn create_uid(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = target(o, "_buffSource")?;
    let buff = o.get("_buff")?.object()?;
    Ok(Box::new(CreateUid {
        source,
        uid: o.word("_uidKey")?.unwrap_or_default().into(),
        string: o.bool("_getStrInsteadOfInt")?,
        enemy: o.bool("_getFromEnemy")?,
        data: super::buff::new_buff(o, buff, source, site)?,
    }))
}
#[derive(Debug)]
struct CreateUid {
    source: ActionTargetType,
    uid: String,
    string: bool,
    enemy: bool,
    data: std::sync::Arc<crate::entity::BuffData>,
}
impl ActionNode for CreateUid {
    fn allowed_source(&self) -> SourceType {
        crate::engine::action::BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let Some(board) = board else { return false };
        let uid = if self.string {
            b.board(Some(board))
                .text(&self.uid)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        } else {
            b.board(Some(board)).int(&self.uid).unwrap_or(0) as u32
        };
        if uid == 0 {
            return false;
        }
        let Some((id, _)) = b
            .units()
            .find(|&(id, _)| b.instance_uid(id) == uid && b.is_enemy(id) == self.enemy)
        else {
            return false;
        };
        let ability = s.buff.and_then(|buff| b.buff_ability(buff));
        b.new_buff_from_boards(id, Some(source), &self.data, board, None, ability.as_ref());
        // 31B3458: an immediate buff can finish inside AddBuff.
        true
    }
}

pub(in crate::parts) fn face_more(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(o, "_ownerType")?;
    let mut options = None;
    o.below("_targetOptions", &mut |f| {
        options = Some(crate::parts::target::options::target_options(f)?);
        Ok(())
    })?;
    Ok(Box::new(FaceMore {
        owner,
        options: std::sync::Arc::new(options.expect("target options")),
    }))
}
#[derive(Debug)]
struct FaceMore {
    owner: ActionTargetType,
    options: std::sync::Arc<crate::engine::OptionsData>,
}
impl ActionNode for FaceMore {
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
        let Some(id) = b.action_target(s, self.owner) else {
            return false;
        };
        let x = b.grid(id).col;
        let options = TargetOptions::bind(self.options.clone(), b, id);
        let mut delta = 0;
        for (other, _) in b.units() {
            if options.verify(b, other) {
                delta += x.cmp(&b.grid(other).col) as i32;
            }
        }
        if delta == 0 || (delta > 0) == b.unit(id).left {
            return false;
        }
        b.set_body_and_face_direction(
            id,
            crate::math::DIRECTIONS[if delta > 0 { 3 } else { 1 }],
            false,
        );
        true
    }
}
