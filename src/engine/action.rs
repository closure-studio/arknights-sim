use super::context::Snapshot;
use super::heap::Handle;
use super::{BattleController, Blackboard, BlackboardValue, Fp};
use crate::trace::{Event, NodeClass};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// A blackboard at run time. Whoever has the same handle shares it.
pub(crate) type BoardRef = Handle<Blackboard>;

/// ActionNode.SourceType (cs 152553): what runs a list, as bits.
pub(crate) type SourceType = u32;
/// FROM_BUFF.
pub(crate) const BUFF: SourceType = 1;
pub(crate) const FROM_ABILITY: SourceType = 2;
pub(crate) const FROM_PROJECTILE: SourceType = 4;
/// Everything that can run a list.
pub(crate) const FROM_BATTLE_AVG: SourceType = 8;
pub(crate) const FROM_ENVIRONMENT: SourceType = 16;
pub(crate) const ALL: SourceType = 63;

/// ActionNode.ExecuteCondition: which result of the node before it lets a node run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExecuteCondition {
    Always,
    PreviousSucceed,
    PreviousFailed,
}

/// ActionNode (cs 152553). A node has the fields of the data and no state: the buffs of one template
/// share it, and what it reads by a key it reads each time that it runs.
pub(crate) trait ActionNode: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// What may run it.
    fn allowed_source(&self) -> SourceType;
    fn shield_mask(&self) -> Option<u32> {
        None
    }
    /// An ApplyDamage already bound in the event list (29D7828–7878).
    fn damage_hit(&self) -> Option<&crate::entity::HitRef> {
        None
    }
    /// Bind an instance-local projectile node; immutable nodes stay in the shared list.
    fn bind_hit(
        &self,
        _: &mut BattleController,
        _: &mut Option<crate::entity::HitRef>,
    ) -> Option<Arc<dyn ActionNode>> {
        None
    }
    fn prepare_shot(&self, _: &mut BattleController, _: Option<super::InstanceId>) {}
    fn purpose(&self) -> u8 {
        0
    }

    /// 315C9FC.
    fn execute_condition(&self) -> ExecuteCondition {
        ExecuteCondition::PreviousSucceed
    }

    /// Does all of its work at once. `me` is its place, `board` that of whatever runs the list, and
    /// `snapshot` what the nodes of the list share.
    fn execute(
        &self,
        battle: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool;
}

/// The nodes of one event, or of one branch of a node.
#[derive(Clone, Debug, Default)]
pub(crate) struct ActionList(Arc<[Arc<dyn ActionNode>]>);

impl ActionList {
    pub fn new(nodes: Vec<Box<dyn ActionNode>>) -> Self {
        Self(nodes.into_iter().map(Arc::from).collect())
    }
    /// Its nodes and then those of `more`, the same objects.
    pub fn joined(&self, more: &Self) -> Self {
        Self(self.0.iter().chain(more.0.iter()).cloned().collect())
    }
    pub fn shared(&self, index: usize) -> Arc<dyn ActionNode> {
        self.0[index].clone()
    }
    /// The same with `new` wherever the very object `old` is.
    pub fn with(&self, old: &Arc<dyn ActionNode>, new: Arc<dyn ActionNode>) -> Self {
        let nodes = self.0.iter().map(|node| match Arc::ptr_eq(node, old) {
            true => new.clone(),
            false => node.clone(),
        });
        Self(nodes.collect())
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn nodes(&self) -> impl Iterator<Item = &dyn ActionNode> {
        self.0.iter().map(Arc::as_ref)
    }
    pub(crate) fn purpose(&self) -> u8 {
        self.nodes().fold(0, |mask, node| mask | node.purpose())
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The node at `index`, which is there.
    pub fn node(&self, index: usize) -> NodeRef<'_> {
        NodeRef { list: self, index }
    }
}

/// One node by its place in its list, which is what tells it from an equal one.
#[derive(Clone, Copy)]
pub(crate) struct NodeRef<'a> {
    list: &'a ActionList,
    index: usize,
}

impl NodeRef<'_> {
    pub(crate) fn value(self, b: &mut BattleController, initial: Fp) -> &mut Fp {
        let values = &mut b.running_game().node_values;
        let node = &self.list.0[self.index];
        let index = values
            .iter()
            .position(|(n, _)| Arc::ptr_eq(n, node))
            .unwrap_or_else(|| {
                values.push((node.clone(), initial));
                values.len() - 1
            });
        &mut values[index].1
    }
    /// Runs the node as a condition of another one: nothing asks for its source or its condition.
    pub fn execute(
        self,
        battle: &mut BattleController,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        self.list.0[self.index].execute(battle, self, board, source, snapshot)
    }
}

impl BattleController {
    /// The board of the list that runs. Native lists with a node that reads always have one.
    pub(crate) fn board(&self, board: Option<&BoardRef>) -> &Blackboard {
        self.boards
            .get(board.expect("a node that reads has a board"))
    }

    /// Blackboard.GetFpOrDefault: the number under `key`.
    pub(crate) fn fp(&self, board: Option<&BoardRef>, key: &str, absent: f32) -> Fp {
        Fp::from_float(self.board(board).number(key).unwrap_or(absent))
    }

    pub(crate) fn remove_board_key(&mut self, board: &BoardRef, key: &str) {
        self.boards.get_mut(board).remove(key);
    }
    pub(crate) fn write(&mut self, board: Option<&BoardRef>, key: &str, value: BlackboardValue) {
        let board = board.expect("a node that writes has a board");
        self.boards.get_mut(board).put(key, value);
    }

    /// ActionUtil.RunActions 3377290, for every source. A node that may not run ends the list with
    /// false, whatever comes after it: for want of a bit of `source`, which native also logs
    /// (33774C0-33775AC), or by its condition (CheckExecute 33771BC, 33774D4). One that runs and returns
    /// false does not end it, and the last result counts (3377504).
    pub(crate) fn run_actions(
        &mut self,
        list: &ActionList,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let mut previous = true;
        for index in 0..list.len() {
            match self.run_node(list, index, previous, board, source, snapshot) {
                Some(result) => previous = result,
                None => return false,
            }
        }
        previous
    }
    /// The node at `index` after one that returned `previous`, or `None` if it may not run.
    pub(crate) fn run_node(
        &mut self,
        list: &ActionList,
        index: usize,
        previous: bool,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> Option<bool> {
        let node = &list.0[index];
        let runs = match node.execute_condition() {
            ExecuteCondition::Always => true,
            ExecuteCondition::PreviousSucceed => previous,
            ExecuteCondition::PreviousFailed => !previous,
        };
        if source & !node.allowed_source() != 0 || !runs {
            return None;
        }
        if self.trace().is_none() {
            return Some(list.node(index).execute(self, board, source, snapshot));
        }
        let depth = self.node_depth;
        self.node_depth += 1;
        let before = board.map(|board| self.boards.get(board).clone());
        let result = list.node(index).execute(self, board, source, snapshot);
        self.node_depth = depth;
        let changes = match (board, before) {
            (Some(board), Some(before)) => before.changes(self.boards.get(board)),
            _ => "-".into(),
        };
        self.record(Event::Node {
            depth,
            index: index as u32,
            source,
            class: NodeClass::of(node),
            result: result.into(),
            changes,
        });
        Some(result)
    }
}
