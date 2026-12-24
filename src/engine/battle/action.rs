use super::BattleController;
use crate::engine::{Fp, InstanceId};
use crate::entity::{BUFF, BuffEvent, Cancel, DamageType, Flag, Node, SourceType};

/// Context.Snapshot, as far as a run reads it. It lives on the stack of its event, so one that comes
/// within a node has another and leaves this one alone.
pub(super) struct Snapshot<'a> {
    /// The unit that hears of the event: the owner and the source of the buff.
    pub owner: InstanceId,
    /// +8.
    pub target: InstanceId,
    pub operand: Operand<'a>,
}

/// What an event lets its nodes change. Each finds it as the one before has left it, also one of
/// another buff.
pub(super) enum Operand<'a> {
    None,
    /// AttackInfo.atkScale.
    Scale(&'a mut Fp),
    Hit(&'a mut HpChange),
}

/// Modifier: a change of the HP of a unit.
pub(super) struct HpChange {
    /// `None` is a unit that is no object any more.
    pub source: Option<InstanceId>,
    pub damage: DamageType,
    pub change: Fp,
    pub cancelled: Option<Cancel>,
}

impl BattleController {
    /// The buffs of `owner` hear of `event`: 27614C8, 2762CA0, 2764230 and 2763964. The walk goes over
    /// a copy of the list and asks each buff again whether it acts, as a node can end or bring others
    /// (27616EC, 2762EC4, 276446C, 2763BAC). What a list returns is dropped (2749CB0). Those that have
    /// ended finish after the walk, also if none has nodes for the event (2761588, 2762D60, 27642F8,
    /// 2763A38).
    ///
    /// Native stops a buff that hears of an event within its own nodes for the same event twice
    /// (274B2E8). No node brings a hit or a kill, so here none does.
    pub(super) fn raise(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        target: InstanceId,
        operand: Operand<'_>,
    ) {
        let mut snapshot = Snapshot {
            owner,
            target,
            operand,
        };
        for buff in self.unit(owner).buffs.listening(event) {
            if let Some(lists) = self.unit(owner).buffs.lists(buff) {
                self.run_actions(&lists[&event], BUFF, &mut snapshot);
            }
        }
        self.finish_buffs(owner);
    }

    /// ActionUtil.RunActions 3377290. A node that may not run ends the list with false, whatever comes
    /// after it: for want of a bit of `source`, which native also logs (33774C0-33775AC), or by its
    /// condition (33774D4). One that runs and returns false does not end it, and the last result
    /// counts (3377504).
    pub(super) fn run_actions(
        &mut self,
        nodes: &[Node],
        source: SourceType,
        snapshot: &mut Snapshot<'_>,
    ) -> bool {
        let mut previous = true;
        for node in nodes {
            if source & !node.allowed_source() != 0 || !node.runs_after(previous) {
                return false;
            }
            previous = self.run_node(node, snapshot);
        }
        previous
    }

    /// ActionNode.Execute.
    fn run_node(&mut self, node: &Node, snapshot: &mut Snapshot<'_>) -> bool {
        let Snapshot { owner, target, .. } = *snapshot;
        match (node, &mut snapshot.operand) {
            (Node::AlwaysNext | Node::IfNot, _) => true,
            (
                Node::Evade {
                    physical,
                    arts,
                    probability,
                },
                Operand::Hit(hit),
            ) => {
                let hears = match hit.damage {
                    DamageType::Physical => *physical,
                    DamageType::Arts => *arts,
                    DamageType::Heal => false,
                };
                // It draws nothing for a hit that is cancelled (31D8CDC).
                let evades =
                    hit.cancelled.is_none() && hears && self.dice(probability.as_float(), "evade");
                if evades {
                    hit.cancelled = Some(Cancel::Miss);
                }
                evades
            }
            // VerifyTarget 2B25538 passes over a source that is a free target (2B2565C). Only
            // enemies hit an operator, so its side needs no question.
            (Node::VerifyTarget, Operand::Hit(hit)) => {
                let source = hit.source;
                source.is_some_and(|id| !self.unit(id).has(Flag::Invincible))
            }
            // 31B14E4. The source of the new buff is that of this one (2749B78).
            (Node::CreateBuff(passive), Operand::Hit(hit)) => {
                let Some(source) = hit.source else {
                    return false;
                };
                self.new_buff(source, Some(owner), passive.clone());
                true
            }
            (Node::IfFlies, _) => !self.on_ground(target),
            (Node::IfBlocked, _) => self.is_enemy(target) && self.enemy(target).blocker.is_some(),
            // BattleUtil.MergeScale 2BF7F8C.
            (Node::AtkScaleUp(by), Operand::Scale(scale)) => {
                **scale = (**scale * *by).max(Fp::from(0));
                true
            }
            // Native scales the amount, which is positive, and rounds it down.
            (Node::DamageScale(by), Operand::Hit(hit)) => {
                hit.change = -(-hit.change * *by);
                true
            }
            (Node::ModifyCost(cost), _) => {
                self.modify_cost(owner, *cost);
                true
            }
            (
                Node::Evade { .. }
                | Node::VerifyTarget
                | Node::CreateBuff(_)
                | Node::AtkScaleUp(_)
                | Node::DamageScale(_),
                _,
            ) => unreachable!("loading admits a node only in an event with its operand"),
        }
    }
}
