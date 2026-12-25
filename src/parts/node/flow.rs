//! Nodes that only decide which nodes run after them.
use super::{Site, list, one_of, optional_key, require, target, wants};
use crate::engine::action::{
    ALL, ActionList, ActionNode, BUFF, BoardRef, ExecuteCondition, NodeRef, SourceType,
};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, InstanceId};
use crate::entity::{Flag, Spared, TargetSide};
use crate::read::Rule::{Data, Targets};
use crate::read::{Object, Result, Unused};

/// AlwaysNext 32E2C0C.
#[derive(Debug)]
struct AlwaysNext;

pub(in crate::parts) fn always_next(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AlwaysNext))
}

impl ActionNode for AlwaysNext {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 32E2BA8.
    fn execute_condition(&self) -> ExecuteCondition {
        ExecuteCondition::Always
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        true
    }
}

/// IfNot 32E3D50.
#[derive(Debug)]
struct IfNot;

pub(in crate::parts) fn if_not(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(IfNot))
}

impl ActionNode for IfNot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 32E3CE8.
    fn execute_condition(&self) -> ExecuteCondition {
        ExecuteCondition::PreviousFailed
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        true
    }
}

/// IfElse 32E3520.
#[derive(Debug)]
struct IfElse {
    /// One node, or none, without which neither branch runs (32E35A4).
    condition: ActionList,
    then: ActionList,
    otherwise: ActionList,
}

pub(in crate::parts) fn if_else(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let condition = node.get("_conditionNode").and_then(|condition| {
        if condition.value.is_null() {
            return Ok(Vec::new());
        }
        Ok(vec![super::node(condition, site)?])
    });
    let mut branch = |name| list(node.get(name)?, site);
    let (then, otherwise) = (branch("_succeedNodes"), branch("_failNodes"));
    Ok(Box::new(IfElse {
        condition: ActionList::new(condition?),
        then: then?,
        otherwise: otherwise?,
    }))
}

impl ActionNode for IfElse {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        if self.condition.is_empty() {
            return false;
        }
        let holds = self
            .condition
            .node(0)
            .execute(battle, board, source, snapshot);
        let branch = if holds { &self.then } else { &self.otherwise };
        battle.run_actions(branch, board, source, snapshot)
    }
}

/// CheckUnitCurrentMode 32F3D04.
#[derive(Debug)]
struct CheckUnitCurrentMode {
    target: ActionTargetType,
    index: i32,
    /// The entry that replaces `index`.
    key: Option<String>,
}

pub(in crate::parts) fn check_mode(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, index) = (target(node, "_targetType"), node.int("_checkCurModeIndex"));
    let key = optional_key(node, "_loadCurModeBbKey");
    Ok(Box::new(CheckUnitCurrentMode {
        target: target?,
        index: index?,
        key: key?,
    }))
}

impl ActionNode for CheckUnitCurrentMode {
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
        let written = self
            .key
            .as_ref()
            .and_then(|key| battle.board(board).int(key));
        let index = written.unwrap_or(self.index);
        let target = battle.action_target(snapshot, self.target);
        target.is_some_and(|id| i32::try_from(battle.unit(id).mode_index()) == Ok(index))
    }
}

/// IfTarget 32E4734.
#[derive(Debug)]
struct IfTarget {
    target: ActionTargetType,
    /// Whether it takes a unit that walks, and one that flies (32E483C).
    motion: (bool, bool),
    free: bool,
    /// `_checkMotionTargetFree`.
    motion_free: bool,
    alive: bool,
    /// Whether it asks for an enemy, or for an operator.
    enemy: Option<bool>,
}

pub(in crate::parts) fn if_target(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let rule = "require ALL, WALK_ONLY, FLY_ONLY or NONE";
    let motions = [
        ("ALL", (true, true)),
        ("WALK_ONLY", (true, false)),
        ("FLY_ONLY", (false, true)),
        ("NONE", (false, false)),
    ];
    let motion = one_of(node, "_motionMask", &motions, Data(rule));
    let target = target(node, "_targetType");
    let (alive, free) = (
        node.bool("_checkTargetAlive"),
        node.bool("_checkTargetFree"),
    );
    let motion_free = node.bool("_checkMotionTargetFree");
    let wants = wants! {
        // No unit here has an applyWay that a node can ask for.
        "_checkApplyWay": "false",
    };
    require(node, Targets, wants);
    node.ignore(Unused::Native, &["_applyWay"]);
    let units = [("ENEMY", true), ("CHARACTER", false)];
    let unit = one_of(
        node,
        "_unitType",
        &units,
        Targets("require ENEMY or CHARACTER"),
    );
    let enemy = match node.bool("_checkTargetUnitType")? {
        true => Some(unit?),
        false => None,
    };
    Ok(Box::new(IfTarget {
        target: target?,
        motion: motion?,
        free: free?,
        motion_free: motion_free?,
        alive: alive?,
        enemy,
    }))
}

impl ActionNode for IfTarget {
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
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let (walks, flies) = self.motion;
        let moves = if battle.on_ground(id) { walks } else { flies };
        let unit = battle.unit(id);
        moves
            && !(self.free && unit.is_target_free(Spared::NONE))
            && !(self.motion_free && unit.has(Flag::MotionTargetFree))
            && (!self.alive || battle.alive(id))
            && self.enemy.is_none_or(|enemy| enemy == battle.is_enemy(id))
    }
}

/// CheckBlocked 32EFBF8.
#[derive(Debug)]
struct CheckBlocked {
    target: ActionTargetType,
    /// Whom it asks for with `_checkBlockedBySource`.
    source: Option<ActionTargetType>,
    /// `_checkBlockedCount`.
    counts: bool,
}

pub(in crate::parts) fn check_blocked(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, source) = (target(node, "_targetType"), target(node, "_sourceType"));
    // No operator has a token.
    require(
        node,
        Targets,
        wants! { "_checkBlockedBySourceToken": "false" },
    );
    let counts = node.bool("_checkBlockedCount");
    let source = match node.bool("_checkBlockedBySource")? {
        true => Some(source?),
        false => None,
    };
    Ok(Box::new(CheckBlocked {
        target: target?,
        source,
        counts: counts?,
    }))
}

impl ActionNode for CheckBlocked {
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
        // isInCombat 2B7BBE8 and 2B5AB7C. An enemy holds no one.
        let (blocker, held) = if battle.is_enemy(target) {
            (battle.enemy(target).blocker, &[][..])
        } else {
            (None, &battle.character(target).blocked[..])
        };
        if blocker.is_none() && held.is_empty() {
            return false;
        }
        if let Some(source) = self.source {
            let source = battle.action_target(snapshot, source);
            let holds = |id| blocker == Some(id) || held.contains(&id);
            if !source.is_some_and(holds) {
                return false;
            }
        }
        if !self.counts {
            return true;
        }
        // 32F0400-0554. Every operator can block (2B5C8C4).
        let count = held.len() as i32;
        let board = battle.board(board);
        let (least, most) = (board.int("min_cnt"), board.int("max_cnt"));
        let within = most.is_none_or(|most| most < 0 || count <= most);
        !battle.is_enemy(target) && count >= least.unwrap_or(1) && within
    }
}

/// VertifyTarget 32F6DDC.
#[derive(Debug)]
struct VerifyTarget {
    source: ActionTargetType,
    target: ActionTargetType,
    options: TargetOptions,
}

pub(in crate::parts) fn verify_target(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (source, target) = (target(node, "_source"), target(node, "_target"));
    let options = TargetOptions::read(node)?;
    Ok(Box::new(VerifyTarget {
        source: source?,
        target: target?,
        options,
    }))
}

impl ActionNode for VerifyTarget {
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
        let source = battle.action_target(snapshot, self.source);
        let both = source.zip(battle.action_target(snapshot, self.target));
        both.is_some_and(|(source, target)| self.options.verify(battle, source, target))
    }
}

/// The part of TargetOptions (cs 1090240) that a node can ask for.
#[derive(Debug)]
pub(super) struct TargetOptions {
    pub side: TargetSide,
    /// Whether it takes a unit that walks, and one that flies.
    pub motion: (bool, bool),
    /// `enableAdvancedOptions`, without which nothing hides a target (2B255AC).
    advanced: bool,
}

impl TargetOptions {
    pub fn read(node: &mut Object<'_>) -> Result<Self> {
        let mut options = node.get("_targetOptions")?.object()?;
        let sides = [("ENEMY", TargetSide::Opposite), ("ALLY", TargetSide::Same)];
        let rule = Targets("require ENEMY or ALLY");
        let side = one_of(&mut options, "targetSide", &sides, rule);
        let motions = [
            ("ALL", (true, true)),
            ("WALK_ONLY", (true, false)),
            ("FLY_ONLY", (false, true)),
        ];
        let rule = Targets("require ALL, WALK_ONLY or FLY_ONLY");
        let motion = one_of(&mut options, "targetMotion", &motions, rule);
        let advanced = options.bool("enableAdvancedOptions");
        let wants = wants! {
            "targetCategory": "\"DEFAULT\"",
            "ignoreTargetFree": "false",
            "onlyIgnoreSomeOfTargetFreeCase": "false",
            "ignoreAllyTargetFree": "false",
            "ignoreHealFree": "false",
            "ignoreMotionMode": "false",
            "ignoreTargetSide": "false",
            "excludeSomeAbnormalFlags": "false",
            "containSomeAbnormalFlags": "false",
            "excludedBuffKeys": "null",
            "purposeMask": "\"NONE\"",
            "professionMask": "\"NONE\"",
            "checkUnitType": "false",
        };
        require(&mut options, Targets, wants);
        // Each only under its flag above (2B256B8, 2B25754, 2B25610).
        let unused = &[
            "abnormalFlag",
            "abnormalCombo",
            "excludeAbnormalFlag",
            "containAbnormalFlag",
            "unitTypeMask",
        ];
        options.ignore(Unused::Native, unused);
        options.close();
        Ok(Self {
            side: side?,
            motion: motion?,
            advanced: advanced?,
        })
    }

    /// VerifyTarget 2B18F14 after Init for `source`, and _VerifyAdvanced 2B25538.
    fn verify(&self, battle: &BattleController, source: InstanceId, target: InstanceId) -> bool {
        let (from, to) = (battle.unit(source).side, battle.unit(target).side);
        let (walks, flies) = self.motion;
        let moves = if battle.on_ground(target) {
            walks
        } else {
            flies
        };
        // isTargetFree hides it from another side (2B25650-60), isAllyTargetFree from its own.
        let hidden = || match from == to {
            true => battle.unit(target).has(Flag::AllyTargetFree),
            false => {
                battle.unit(target).is_target_free(Spared::NONE)
                    || battle.is_motion_target_free(target, Spared::NONE, battle.on_ground(source))
            }
        };
        self.side.admits(from, to) && moves && !(self.advanced && hidden())
    }
}
