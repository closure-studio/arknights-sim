use super::BattleController;
use super::lifecycle::Reason;
use crate::engine::buff_event::{Aims, Returns, Sweeps};
use crate::engine::context::{AttackInfo, HpChange, Layer, Modification, Snapshot};
use crate::engine::{BuffEvent, BuffId, Fp, InstanceId, ObjectPtr};
use crate::entity::{BUFF, Cancel, DamageType, Flag, Node, Receiver, SourceType};
use crate::trace::Event;

/// What an event leaves for whoever has raised it.
pub(in crate::engine) struct Raised {
    pub modifier: Option<Modification>,
    pub atk_info: Option<AttackInfo>,
    /// The first buff of the walk at whose turn the attempt to leave no HP is cancelled (276BB90-A0).
    pub consumer: Option<BuffId>,
}

impl BattleController {
    /// The buffs of `owner` hear of `event`, as its row says (27614C8). It pushes what the row names of
    /// `given`. Each buff finds the modifier or the attack as the one before has left it, and what its
    /// list returns is dropped (2749CB0). Those that have ended finish after the walk, for most events
    /// also if there was none.
    pub(in crate::engine) fn raise(
        &mut self,
        event: BuffEvent,
        owner: InstanceId,
        given: Layer,
    ) -> Raised {
        let row = event.row();
        let mut raised = Raised {
            modifier: given.modifier,
            atk_info: given.atk_info,
            consumer: None,
        };
        let heard = !row.entry.asks || self.unit(owner).buffs.hears(event);
        if heard {
            let push = |top: &mut Layer| {
                for field in row.pushes {
                    field.push(top, &given);
                }
            };
            let visit = |battle: &mut Self, uid| {
                if row.entry.filters && !battle.unit(owner).buffs.acts(uid) {
                    return;
                }
                let buff = BuffId { target: owner, uid };
                let top = &mut battle.context.0.top;
                match row.returns {
                    Returns::Nothing => {}
                    Returns::Modifier => top.modifier = raised.modifier,
                    Returns::AtkInfo => top.atk_info = raised.atk_info,
                }
                if let Some(after) = battle.run_buff(event, buff) {
                    match row.returns {
                        Returns::Nothing => {}
                        Returns::Modifier => raised.modifier = after.modifier,
                        Returns::AtkInfo => raised.atk_info = after.atk_info,
                    }
                }
                let modifier = &raised.modifier;
                if matches!(modifier, Some(Modification::ZeroHp(attempt)) if attempt.cancelled) {
                    raised.consumer.get_or_insert(buff);
                }
            };
            self.within(push, |battle| battle.walk(owner, false, visit));
        }
        if row.entry.sweeps == Sweeps::Always || heard && row.entry.sweeps == Sweeps::Heard {
            self.finish_buffs(owner);
        }
        raised
    }

    /// OnOwnerFinish 275D778: each buff hears of all its events before the next one does, whatever its
    /// state.
    pub(super) fn raise_finish(
        &mut self,
        owner: InstanceId,
        reason: Reason,
        killer: Option<InstanceId>,
    ) {
        use BuffEvent::{OwnerFinish, OwnerKilled, OwnerKilledByMainTarget, OwnerReachExit};
        let events: &[_] = match (reason, killer) {
            (Reason::Death, Some(_)) => &[OwnerKilled, OwnerKilledByMainTarget, OwnerFinish],
            (Reason::Death, None) => &[OwnerKilled, OwnerFinish],
            (Reason::ReachExit, _) => &[OwnerReachExit, OwnerFinish],
            (Reason::Withdraw, _) => &[OwnerFinish],
        };
        self.within(
            |top| top.main_target = killer,
            |battle| {
                battle.walk(owner, false, |battle, uid| {
                    for &event in events {
                        battle.run_buff(event, BuffId { target: owner, uid });
                    }
                });
            },
        );
        self.finish_buffs(owner);
    }

    /// Entity.OnOtherBuffStart 27C2D38 and 27C2D48: the other buffs hear of `new`, which has just had its
    /// start, until one of them has ended it.
    pub(super) fn raise_other_start(&mut self, new: BuffId) {
        use BuffEvent::{OtherBuffStart, OtherResistableBuffStart};
        let BuffId { target: owner, uid } = new;
        let Some(unit) = self.any_unit(owner) else {
            return;
        };
        let events: &[_] = if unit.buffs.resistable(uid) {
            &[OtherBuffStart, OtherResistableBuffStart]
        } else {
            &[OtherBuffStart]
        };
        if !events.iter().any(|&event| unit.buffs.hears(event)) {
            return;
        }
        let visit = |battle: &mut Self, other| {
            for &event in events {
                let buffs = &battle.unit(owner).buffs;
                if other != uid && buffs.acts(other) && !buffs.is_finished(uid) {
                    let other = BuffId {
                        target: owner,
                        uid: other,
                    };
                    battle.run_buff(event, other);
                }
            }
        };
        let push = |top: &mut Layer| top.main_buff = Some(new);
        self.within(push, |battle| battle.walk(owner, false, visit));
        self.finish_buffs(owner);
    }

    /// Goes over the buffs of `owner`, or over those that the walk around this one has found. What they
    /// are by now is for `visit` to ask.
    pub(super) fn walk(
        &mut self,
        owner: InstanceId,
        reversed: bool,
        mut visit: impl FnMut(&mut Self, u32),
    ) {
        let copy = self.unit_mut(owner).buffs.begin_walk();
        // The layer keeps the unit until the walk is over.
        let walk = |battle: &mut Self| {
            battle.scoped(
                |battle| {
                    if reversed {
                        copy.iter().rev().for_each(|&uid| visit(battle, uid));
                    } else {
                        copy.iter().for_each(|&uid| visit(battle, uid));
                    }
                },
                |battle| battle.unit_mut(owner).buffs.end_walk(),
            );
        };
        self.within(|_| {}, walk);
    }

    /// Buff._RunActions 2741B44 and _RunActionsCore 2749A8C: `buff` itself runs its nodes for `event`.
    /// Returns the snapshot that they have left, or `None` if none has run.
    pub(super) fn run_buff(&mut self, event: BuffEvent, buff: BuffId) -> Option<Snapshot> {
        let BuffId { target: owner, uid } = buff;
        let lists = self.unit_mut(owner).buffs.enter(uid, event)?;
        let source = self.unit(owner).buffs.source(uid);
        let own = ObjectPtr::new(self, owner);
        // 2749BEC: one that is not alive leaves the tile of the layer outside.
        let tile = self.valid_target(owner).then(|| self.root_tile(owner));
        let push = |top: &mut Layer| {
            top.buff = Some(buff);
            top.source = source;
            top.tile = tile.or(top.tile);
            if event.row().aims == Aims::Owner {
                top.target = Some(own);
            }
        };
        let run = |battle: &mut Self| {
            let mut snapshot = battle.snapshot();
            battle.run_actions(&lists[&event], BUFF, &mut snapshot);
            snapshot
        };
        let leave = |battle: &mut Self| battle.unit_mut(owner).buffs.leave(uid);
        Some(self.within(push, |battle| battle.scoped(run, leave)))
    }

    /// ActionUtil.RunActions 3377290. A node that may not run ends the list with false, whatever comes
    /// after it: for want of a bit of `source`, which native also logs (33774C0-33775AC), or by its
    /// condition (33774D4). One that runs and returns false does not end it, and the last result
    /// counts (3377504).
    pub(super) fn run_actions(
        &mut self,
        nodes: &[Node],
        source: SourceType,
        snapshot: &mut Snapshot,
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
    fn run_node(&mut self, node: &Node, by: SourceType, snapshot: &mut Snapshot) -> bool {
        if let Node::AlwaysNext | Node::IfNot = node {
            return true;
        }
        let (Some(own), source) = (snapshot.buff, snapshot.source) else {
            return false;
        };
        let BuffId {
            target: owner,
            uid: buff,
        } = own;
        match node {
            Node::AlwaysNext | Node::IfNot | Node::SpShowBuff => true,
            Node::Evade {
                physical,
                arts,
                probability,
            } => {
                let Some(Modification::Hp(mut hit)) = snapshot.modifier else {
                    return false;
                };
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
                    // 31D8EAC.
                    if let Some(target) = snapshot.target {
                        self.raise_hit(BuffEvent::EvadeDamage, target, &mut hit);
                    }
                    snapshot.modifier = Some(Modification::Hp(hit));
                }
                evades
            }
            // VerifyTarget 2B25538 passes over a source that is a free target (2B2565C). Only
            // enemies hit an operator, so its side needs no question.
            Node::VerifyTarget => {
                let source = snapshot.hit().and_then(|hit| hit.source);
                source.is_some_and(|id| !self.unit(id).has(Flag::Invincible))
            }
            // 31B14E4. The source of the new buff is that of this one (31B14FC).
            Node::CreateBuff(receiver, passive) => {
                let receiver = match receiver {
                    Receiver::BuffOwner => Some(owner),
                    Receiver::HitSource => snapshot.hit().and_then(|hit| hit.source),
                };
                let Some(receiver) = receiver else {
                    return false;
                };
                self.new_buff(receiver, source, passive.clone());
                true
            }
            Node::IfFlies => snapshot.target.is_some_and(|id| !self.on_ground(id)),
            Node::IfBlocked => {
                let enemy = snapshot.target.filter(|&id| self.is_enemy(id));
                enemy.is_some_and(|id| self.enemy(id).blocker.is_some())
            }
            // BattleUtil.MergeScale 2BF7F8C.
            Node::AtkScaleUp(by) => {
                let Some(info) = &mut snapshot.atk_info else {
                    return false;
                };
                info.atk_scale = (info.atk_scale * *by).max(Fp::from(0));
                true
            }
            // Native scales the amount, which is positive, and rounds it down.
            Node::DamageScale(by) => {
                let Some(Modification::Hp(hit)) = &mut snapshot.modifier else {
                    return false;
                };
                hit.change = -(-hit.change * *by);
                true
            }
            Node::ModifyCost(cost) => {
                self.modify_cost(owner, *cost);
                true
            }
            Node::SwitchMode { mode, restart } => {
                let Some(target) = snapshot.target else {
                    return false;
                };
                let mode = mode.unwrap_or(self.unit(target).default_mode);
                if self.unit(target).other_mode(mode).is_some() {
                    self.change_mode(target, mode);
                    if *restart && self.on_field(target) {
                        self.restart_state(target);
                    }
                }
                true
            }
            Node::Knockback(force) => {
                let both = source.zip(snapshot.target);
                both.is_some_and(|(source, target)| self.push(source, target, *force))
            }
            // The flag of `_skipModifierEvent` takes the heal past every event of ApplyModifier
            // (27AA080-90): HEAL_FREE does not cancel it, and no buff finishes for it. The two events
            // that remain, 275F0A8 and 275F9B0, finish some only after an action, which none has.
            Node::HealViaMaxHpRatio(share) => {
                let unit = self.unit(owner);
                if !unit.has_hp() {
                    return false;
                }
                let (before, heal) = (unit.hp, unit.max_hp() * *share);
                let hit = HpChange {
                    source,
                    target: owner,
                    damage: DamageType::Heal,
                    change: heal,
                    cancelled: heal.near(Fp::from(0)).then_some(Cancel::None),
                };
                self.apply(owner, before, heal, &hit);
                hit.cancelled.is_none()
            }
            Node::ConsumeTrySetHpZeroModifier => {
                let undeadable = self.unit(owner).has(Flag::Undeadable);
                let Some(Modification::ZeroHp(attempt)) = &mut snapshot.modifier else {
                    return false;
                };
                let consumes = !attempt.cancelled && !undeadable;
                if consumes {
                    attempt.cancelled = true;
                    attempt.delta = attempt.change;
                }
                consumes
            }
            Node::IsConsumerOfTrySetHpZeroModifier => snapshot.main_buff == Some(own),
            // Buff.MarkFinish 274199C leaves one that has ended alone.
            Node::FinishBuff => {
                self.end_buff(owner, buff);
                true
            }
            Node::IfMode {
                mode,
                then,
                otherwise,
            } => {
                let holds = self.unit(owner).mode_index() == *mode;
                self.run_actions(if holds { then } else { otherwise }, by, snapshot)
            }
            Node::CreateDerivedBuff(passive) => {
                let derived = self.new_buff(owner, source, passive.clone());
                self.unit_mut(owner).buffs.derive(derived, buff);
                true
            }
            Node::FinishDerivedBuff => {
                self.end_derived(owner, buff, true);
                true
            }
            // CastToTarget 268D79C asks whether the ability is ready (268D9C0) before it cleans up after
            // the last cast, CastDirectly 268DC1C does not. A refused cast does not count without
            // `_useCastResult`.
            &Node::TriggerAbility { ability, directly } => {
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
            Node::ClearAllBuffs(kept) => {
                let target = snapshot.target.filter(|&id| self.valid_target(id));
                if let Some(target) = target {
                    self.clear_but(target, kept);
                }
                target.is_some()
            }
            Node::InterruptCharacterSkill => {
                self.interrupt_skill(owner);
                true
            }
            Node::OnRallyPointLikeReborn => {
                if let Some(target) = snapshot.target {
                    self.rejoin_auras(target);
                }
                true
            }
            Node::ClearCharacterSp => {
                self.clear_sp(owner);
                true
            }
            Node::AoeDamage(area) => {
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
        }
    }
}
