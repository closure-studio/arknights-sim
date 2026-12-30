//! Nodes that only decide which nodes run after them.
use super::{Site, list, one_of, optional_key, target};
use crate::engine::action::{
    ALL, ActionList, ActionNode, BUFF, BoardRef, ExecuteCondition, NodeRef, SourceType,
};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, ObjectPtr, OptionsData, TargetOptions};
use crate::entity::{BattleSide, Flag, Spared};
use crate::parts::target::options::target_options;
use crate::read::Rule::{Abilities, Data};
use crate::read::{Object, Result, Unused};
use std::sync::Arc;

/// AlwaysNext 32E2C0C.
#[derive(Debug)]
pub(crate) struct AlwaysNext;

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

#[derive(Debug)]
struct AlwaysExecute {
    groups: Vec<ActionList>,
    require_all: bool,
}

pub(in crate::parts) fn always_execute(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mut site = site.nested(false);
    let groups = crate::read::every(
        o.get("_nodes")?
            .indexed()?
            .map(|group| list(group, &mut site)),
    )?;
    Ok(Box::new(AlwaysExecute {
        groups,
        require_all: o.bool("_failWhenOneFail")?,
    }))
}

impl ActionNode for AlwaysExecute {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 32E28E8: even when failure matters, it never skips the later lists.
        let mut passed = true;
        for group in &self.groups {
            passed &= b.run_actions(group, board, source, s);
        }
        passed || !self.require_all
    }
}

/// Loop 32E5294.
#[derive(Debug)]
struct Loop {
    turns: Turns,
    body: ActionList,
    /// `_stopWhenPreviousSucceed`: what the body returns for it to end there.
    until: bool,
}
#[derive(Debug)]
enum Turns {
    /// One for each of these, after its pairs have copied one entry of the board to another.
    Mapped(Vec<Vec<(String, String)>>),
    Counted(Option<String>, i32),
}

pub(in crate::parts) fn repeat(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mut site = site.nested(false);
    let body = o.get("_loopBody").and_then(|body| list(body, &mut site));
    let turns = if o.bool("_useMappingList")? {
        o.ignore(Unused::Native, &["_loopCnt", "_loopCntKey"]);
        let turn = |row: crate::read::Field<'_>| {
            let mut row = row.object()?;
            let pairs = row.get("mapping")?.indexed()?.map(|pair| {
                let mut pair = pair.object()?;
                let names = (pair.string("source")?.into(), pair.string("target")?.into());
                pair.close();
                Ok(names)
            });
            let pairs = crate::read::every(pairs);
            row.close();
            pairs
        };
        let rows = o.get("_keyMappingList")?.indexed()?.map(turn);
        Turns::Mapped(crate::read::every(rows)?)
    } else {
        o.ignore(Unused::Native, &["_keyMappingList"]);
        Turns::Counted(optional_key(o, "_loopCntKey")?, o.int("_loopCnt")?)
    };
    Ok(Box::new(Loop {
        turns,
        body: body?,
        until: o.bool("_stopWhenPreviousSucceed")?,
    }))
}

impl ActionNode for Loop {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 32E5590.
        let mut turn =
            |b: &mut BattleController| b.run_actions(&self.body, board, source, s) != self.until;
        match &self.turns {
            Turns::Mapped(rows) => rows.iter().all(|pairs| {
                for (from, to) in pairs {
                    if let Some(value) = b.board(board).get(from).cloned() {
                        b.write(board, to, value);
                    }
                }
                turn(b)
            }),
            Turns::Counted(key, own) => {
                let written = key.as_deref().and_then(|key| b.board(board).int(key));
                (0..written.unwrap_or(*own)).all(|_| turn(b))
            }
        }
    }
}

/// RandomAction 3286C68, GatherActionNodes 3286E7C.
#[derive(Debug)]
struct RandomAction {
    probability: String,
    actions: ActionList,
    otherwise: ActionList,
}

pub(in crate::parts) fn random_action(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let site = &mut site.nested(false);
    let probability = node.string("_probKey")?.into();
    let actions = list(node.get("_actions")?, site);
    let otherwise = list(node.get("_otherwiseActions")?, site);
    Ok(Box::new(RandomAction {
        probability,
        actions: actions?,
        otherwise: otherwise?,
    }))
}

impl ActionNode for RandomAction {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let branch = if b.dice(b.fp(board, &self.probability, 0.).as_float()) {
            &self.actions
        } else {
            &self.otherwise
        };
        b.run_actions(branch, board, source, snapshot)
    }
}

/// IfElse 32E3520.
#[derive(Debug)]
struct IfElse {
    condition: ActionList,
    and: bool,
    then: ActionList,
    otherwise: ActionList,
}

pub(in crate::parts) fn if_else(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // 32E3624 runs the selected branch without preprocessing it.
    let site = &mut site.nested(false);
    let condition = node.get("_conditionNode").and_then(|condition| {
        if condition.value.is_null() {
            return Ok(Vec::new());
        }
        Ok(vec![super::node(condition, site)?])
    });
    let condition = condition.map(ActionList::new);
    branches(node, site, condition, false)
}

pub(in crate::parts) fn if_conditions(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let site = &mut site.nested(false);
    let condition = node.get("_conditionsNode").and_then(|v| list(v, site));
    let and = node.bool("_isAnd")?;
    branches(node, site, condition, and)
}

fn branches(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    condition: Result<ActionList>,
    and: bool,
) -> Result<Box<dyn ActionNode>> {
    let mut branch = |name| list(node.get(name)?, site);
    let (then, otherwise) = (branch("_succeedNodes"), branch("_failNodes"));
    Ok(Box::new(IfElse {
        condition: condition?,
        and,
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
        // 32E2F9C: conditions execute directly, sharing writes and the snapshot.
        let mut holds = false;
        for i in 0..self.condition.len() {
            holds = self
                .condition
                .node(i)
                .execute(battle, board, source, snapshot);
            if holds != self.and {
                break;
            }
        }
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
    way: u8,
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
    let way = if node.bool("_checkApplyWay")? {
        super::modifier::way(node, "_applyWay")?
    } else {
        node.ignore(Unused::Native, &["_applyWay"]);
        0
    };
    let units = [("ENEMY", true), ("CHARACTER", false)];
    let unit = one_of(
        node,
        "_unitType",
        &units,
        Abilities("require ENEMY or CHARACTER"),
    );
    let enemy = match node.bool("_checkTargetUnitType")? {
        true => Some(unit?),
        false => None,
    };
    Ok(Box::new(IfTarget {
        way,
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
            && self.way & !battle.all_apply_way(id) == 0
            && !(self.free && unit.is_target_free(Spared::NONE))
            && !(self.motion_free && unit.has(Flag::MotionTargetFree))
            && (!self.alive || battle.alive(id))
            && self.enemy.is_none_or(|enemy| enemy == battle.is_enemy(id))
    }
}

/// CheckBlocked 32EFBF8.
#[derive(Debug)]
struct CheckBlocked {
    related: Option<ActionTargetType>,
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
    let related = node.bool("_checkBlockedBySourceToken")?.then_some(source?);
    let counts = node.bool("_checkBlockedCount");
    let source = match node.bool("_checkBlockedBySource")? {
        true => Some(source?),
        false => None,
    };
    Ok(Box::new(CheckBlocked {
        related,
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
        // isInCombat 2B7BBE8 and 2B5AB7C.
        let enemy = battle.is_enemy(target);
        let blocker = enemy.then(|| battle.blocker(target)).flatten();
        let held = battle.blocked_by(target);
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
        if let Some(source) = self.related {
            let Some(id) = battle
                .action_target(snapshot, source)
                .filter(|&id| battle.is_character(id))
            else {
                return false;
            };
            if !battle
                .token_or_host(id)
                .take(128)
                .any(|other| blocker == Some(other) || held.contains(&other))
            {
                return false;
            }
        }
        if !self.counts {
            return true;
        }
        // 32F0400-0554, of one that can block (slot 73).
        let count = held.len() as i32;
        let board = battle.board(board);
        let (least, most) = (board.int("min_cnt"), board.int("max_cnt"));
        let within = most.is_none_or(|most| most < 0 || count <= most);
        battle.can_block(target) && count >= least.unwrap_or(1) && within
    }
}

/// The `_targetOptions` of a node.
pub(super) fn options(node: &mut Object<'_>) -> Result<Arc<OptionsData>> {
    let mut options = node.get("_targetOptions")?.object()?;
    let read = target_options(&mut options);
    options.close();
    read.map(Arc::new)
}

#[derive(Debug)]
enum VerifySource {
    Entity(ActionTargetType),
    Side(BattleSide),
}

/// VertifyTarget 32F6DDC and VerifyTargetWithCertainSource 32F6BCC.
#[derive(Debug)]
struct VerifyTarget {
    source: VerifySource,
    target: ActionTargetType,
    options: Arc<OptionsData>,
}

pub(in crate::parts) fn verify_target(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (source, target) = (target(node, "_source"), target(node, "_target"));
    let options = options(node)?;
    Ok(Box::new(VerifyTarget {
        source: VerifySource::Entity(source?),
        target: target?,
        options,
    }))
}

pub(in crate::parts) fn verify_side(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let side = one_of(
        node,
        "_sourceType",
        &super::unit::SIDES,
        Data("require one side"),
    )?;
    Ok(Box::new(VerifyTarget {
        source: VerifySource::Side(side),
        target: target(node, "_target")?,
        options: options(node)?,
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
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let options = match self.source {
            VerifySource::Entity(who) => {
                let Some(source) = battle.action_target(snapshot, who) else {
                    return false;
                };
                TargetOptions::bind(self.options.clone(), battle, source)
            }
            // 32F6CC0–CDC converts the side index but does not bind a caster.
            VerifySource::Side(side) => {
                TargetOptions::bind_from(self.options.clone(), battle, side, ObjectPtr::NULL)
            }
        };
        options.verify(battle, target)
    }
}
