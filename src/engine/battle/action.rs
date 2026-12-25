use super::BattleController;
use crate::engine::{Fp, InstanceId};
use crate::entity::{BUFF, BuffEvent, Cancel, DamageType, Flag, Lists, Node, Receiver, SourceType};
use crate::trace::Event;

/// Context.Snapshot, as far as a run reads it. It lives on the stack of its event, so one that comes
/// within a node has another and leaves this one alone.
pub(super) struct Snapshot<'a> {
    /// +10: the buff whose nodes run, by its UID.
    pub buff: u32,
    /// The unit that hears of the event.
    pub owner: InstanceId,
    /// +0: whoever has put the buff on. `None` is a unit that is no object any more.
    pub source: Option<InstanceId>,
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
    Attempt(&'a mut Attempt),
    /// [`Attempt::consumer`], after the write (+F8).
    Consumer(u32),
}

/// Modifier.NewTrySetHpZero 29D258C: an attempt to leave a unit no HP.
pub(super) struct Attempt {
    /// finalDelta: what it would change the HP by.
    pub change: Fp,
    /// isCancelled 29CEE7C, which holds from the start for a `change` within the tolerance.
    pub cancelled: bool,
    /// realDelta: what it changes the HP by if it is cancelled. Only a node sets it (32799F0).
    pub delta: Fp,
    /// The first buff of the walk at whose turn it is cancelled (276BB90-A0), by its UID.
    pub consumer: Option<u32>,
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
    /// The buffs of `owner` hear of `event`: 27614C8, 2762CA0, 2764230, 2763964, 276B8F8 and 276BDF4.
    /// The walk goes over a copy of the list and asks each buff again whether it acts, as a node can end
    /// or bring others (27616EC, 2762EC4, 276446C, 2763BAC, 276BB40, 276C038). What a list returns is
    /// dropped (2749CB0). Those that have ended finish after the walk, also if none that acts has nodes
    /// for the event (2761588, 2762D60, 27642F8, 2763A38, 276B9DC), but for the last event (276BEC4).
    /// A buff does not hear of an event too deep within its own nodes for it ([`BuffEvent::depth`]).
    ///
    /// The source of each buff is taken for `owner`: loading lets no node ask for that of another.
    pub(super) fn raise(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        target: InstanceId,
        operand: Operand<'_>,
    ) {
        let mut snapshot = Snapshot {
            buff: 0,
            owner,
            source: Some(owner),
            target,
            operand,
        };
        let buffs = &self.unit(owner).buffs;
        let sweeps = event != BuffEvent::PostTrySetHpZero || buffs.hears(event);
        for buff in buffs.listening(event) {
            if let Some(lists) = self.unit_mut(owner).buffs.enter(buff, event) {
                snapshot.buff = buff;
                self.run_actions(&lists[&event], BUFF, &mut snapshot);
                self.unit_mut(owner).buffs.leave(buff);
            }
        }
        if sweeps {
            self.finish_buffs(owner);
        }
    }

    /// Runs what a buff has in its `lists` for its own start (27444B4) or finish (27445B4), about which
    /// nothing asks whether it acts.
    pub(super) fn run_own(
        &mut self,
        event: BuffEvent,
        lists: &Lists,
        (owner, buff): (InstanceId, u32),
        source: Option<InstanceId>,
    ) {
        if let Some(nodes) = lists.get(&event) {
            let mut snapshot = Snapshot {
                buff,
                owner,
                source,
                target: owner,
                operand: Operand::None,
            };
            self.run_actions(nodes, BUFF, &mut snapshot);
        }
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
            previous = self.run_node(node, source, snapshot);
        }
        previous
    }

    /// ActionNode.Execute.
    fn run_node(&mut self, node: &Node, by: SourceType, snapshot: &mut Snapshot<'_>) -> bool {
        let Snapshot {
            buff,
            owner,
            source,
            target,
            ..
        } = *snapshot;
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
            (Node::CreateBuff(Receiver::HitSource, passive), Operand::Hit(hit)) => {
                let Some(receiver) = hit.source else {
                    return false;
                };
                self.new_buff(receiver, source, passive.clone());
                true
            }
            (Node::CreateBuff(Receiver::BuffOwner, passive), _) => {
                self.new_buff(owner, source, passive.clone());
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
            (Node::SwitchMode { mode, restart }, _) => {
                let mode = mode.unwrap_or(self.unit(target).default_mode);
                if self.unit(target).other_mode(mode).is_some() {
                    self.change_mode(target, mode);
                    if *restart && self.on_field(target) {
                        self.restart_state(target);
                    }
                }
                true
            }
            (Node::Knockback(force), _) => {
                source.is_some_and(|source| self.push(source, target, *force))
            }
            // The flag of `_skipModifierEvent` takes the heal past every event of ApplyModifier
            // (27AA080-90): HEAL_FREE does not cancel it, and no buff finishes for it. The two events
            // that remain, 275F0A8 and 275F9B0, finish some only after an action, which none has.
            (Node::HealViaMaxHpRatio(share), _) => {
                let unit = self.unit(owner);
                if !unit.has_hp() {
                    return false;
                }
                let (before, heal) = (unit.hp, unit.max_hp() * *share);
                let hit = HpChange {
                    source,
                    damage: DamageType::Heal,
                    change: heal,
                    cancelled: heal.near(Fp::from(0)).then_some(Cancel::None),
                };
                self.apply(owner, before, heal, &hit);
                hit.cancelled.is_none()
            }
            (Node::ConsumeTrySetHpZeroModifier, Operand::Attempt(attempt)) => {
                let consumes = !attempt.cancelled && !self.unit(owner).has(Flag::Undeadable);
                if consumes {
                    attempt.cancelled = true;
                    attempt.delta = attempt.change;
                    attempt.consumer = Some(buff);
                }
                consumes
            }
            (Node::IsConsumerOfTrySetHpZeroModifier, Operand::Consumer(consumer)) => {
                *consumer == buff
            }
            // Buff.MarkFinish 274199C leaves one that has ended alone.
            (Node::FinishBuff, _) => {
                self.end_buff(owner, buff);
                true
            }
            (
                Node::IfMode {
                    mode,
                    then,
                    otherwise,
                },
                _,
            ) => {
                let holds = self.unit(owner).mode_index() == *mode;
                self.run_actions(if holds { then } else { otherwise }, by, snapshot)
            }
            (Node::CreateDerivedBuff(passive), _) => {
                let derived = self.new_buff(owner, source, passive.clone());
                self.unit_mut(owner).buffs.derive(derived, buff);
                true
            }
            (Node::FinishDerivedBuff, _) => {
                self.end_derived(owner, buff, true);
                true
            }
            // CastToTarget 268D79C asks whether the ability is ready (268D9C0) before it cleans up after
            // the last cast, CastDirectly 268DC1C does not. A refused cast does not count without
            // `_useCastResult`.
            (&Node::TriggerAbility { ability, directly }, _) => {
                let ready = directly || self.unit(owner).ready(ability);
                if ready && self.cast_directly(owner, ability, true, None) && !directly {
                    let uid = self.instance_uid(owner);
                    self.record(Event::Cast {
                        uid,
                        target: uid,
                        cooldown: self.unit(owner).abilities[ability.0]
                            .cooldown
                            .remaining
                            .raw_value(),
                    });
                }
                true
            }
            (Node::ClearAllBuffs(kept), _) => {
                let alive = self.valid_target(target);
                if alive {
                    self.clear_but(target, kept);
                }
                alive
            }
            (Node::InterruptCharacterSkill, _) => {
                self.interrupt_skill(owner);
                true
            }
            (Node::OnRallyPointLikeReborn, _) => {
                self.rejoin_auras(target);
                true
            }
            (Node::ClearCharacterSp, _) => {
                self.clear_sp(owner);
                true
            }
            (Node::SpShowBuff, _) => true,
            (Node::AoeDamage(area), _) => {
                let Some(source) = source else {
                    return false;
                };
                let (selector, content) = &**area;
                for target in self.select(owner, selector) {
                    if self.valid_target(target) {
                        self.deal(Some(source), target, self.unit(source).atk(), content);
                    }
                }
                true
            }
            (
                Node::Evade { .. }
                | Node::VerifyTarget
                | Node::CreateBuff(Receiver::HitSource, _)
                | Node::AtkScaleUp(_)
                | Node::DamageScale(_)
                | Node::ConsumeTrySetHpZeroModifier
                | Node::IsConsumerOfTrySetHpZeroModifier,
                _,
            ) => unreachable!("loading admits a node only in an event with its operand"),
        }
    }
}
