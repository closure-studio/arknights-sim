use super::BattleController;
use super::lifecycle::Reason;
use crate::engine::action::BUFF;
use crate::engine::buff_event::{Aims, Returns, Sweeps};
use crate::engine::context::{AttackInfo, Layer, Snapshot};
use crate::engine::{BuffEvent, BuffId, InstanceId, Modifier, ObjectPtr};

/// What an event leaves for whoever has raised it.
pub(crate) struct Raised {
    pub heard: bool,
    pub modifier: Modifier,
    pub atk_info: AttackInfo,
    /// The first buff of the walk at whose turn the attempt to leave no HP is cancelled (276BB90-A0).
    pub consumer: Option<BuffId>,
}

impl BattleController {
    /// The buffs of `owner` hear of `event`, as its row says (27614C8). It pushes what the row names of
    /// `given`. Each buff finds the modifier or the attack as the one before has left it, and what its
    /// list returns is dropped (2749CB0). Those that have ended finish after the walk, for most events
    /// also if there was none.
    pub(crate) fn raise(&mut self, event: BuffEvent, owner: InstanceId, given: Layer) -> Raised {
        let row = event.row();
        let heard = !row.entry.asks || self.unit(owner).buffs.hears(event);
        let mut raised = Raised {
            heard,
            modifier: given.modifier.clone(),
            atk_info: given.atk_info,
            consumer: None,
        };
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
                if let Some(incoming) = given
                    .target
                    .filter(|_| event == BuffEvent::EntityWillOverlap)
                    .and_then(|p| p.lock(battle))
                {
                    // 277126C writes each enabled buff just before calling it.
                    let board = battle.unit(owner).buffs.board(uid).cloned();
                    battle.write(
                        board.as_ref(),
                        "direction",
                        crate::engine::BlackboardValue::Number(
                            battle.unit(incoming).direction as f32,
                        ),
                    );
                }
                let top = &mut battle.context.0.top;
                match row.returns {
                    Returns::Nothing => {}
                    Returns::Modifier => top.modifier = raised.modifier.clone(),
                    Returns::AtkInfo => top.atk_info = raised.atk_info,
                }
                if let Some(after) = battle.run_buff(event, buff) {
                    match row.returns {
                        Returns::Nothing => {}
                        Returns::Modifier => raised.modifier = after.modifier,
                        Returns::AtkInfo => raised.atk_info = after.atk_info,
                    }
                }
                if event == BuffEvent::BeforeTrySetHpZero && raised.modifier.is_cancelled() {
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
        self.within(
            |top| top.main_target = killer,
            |battle| {
                battle.walk(owner, false, |battle, uid| {
                    for &event in reason.events() {
                        if killer.is_some() || event != BuffEvent::OwnerKilledByMainTarget {
                            battle.run_buff(event, BuffId { target: owner, uid });
                        }
                    }
                });
            },
        );
        self.finish_buffs(owner);
    }

    /// Entity.OnOtherBuffStart 27C2D38 and 27C2D48: the other buffs hear of `new`, which has just had its
    /// start.
    pub(super) fn raise_other_start(&mut self, new: BuffId) {
        use BuffEvent::{OtherBuffStart, OtherResistableBuffStart};
        let unit = self.any_unit(new.target);
        let resistable = unit.is_some_and(|unit| unit.buffs.resistable(new.uid));
        let events = &[OtherBuffStart, OtherResistableBuffStart][..1 + usize::from(resistable)];
        self.raise_other(new, events);
    }

    /// Brings `events` of `new` to the other buffs of its unit, until one of them has marked it as finished.
    pub(super) fn raise_other(&mut self, new: BuffId, events: &[BuffEvent]) {
        let BuffId { target: owner, uid } = new;
        let Some(unit) = self.any_unit(owner) else {
            return;
        };
        if !events.iter().any(|&event| unit.buffs.hears(event)) {
            return;
        }
        // Each is asked once whether it acts (27680D0), and `new` before every event for its mark alone, so
        // that all hear of one without a lifetime too (2767C8C, 27680DC, 27680F4, 2768538). No
        // other walk brings two events but OnOwnerFinish 27451A8, which asks nothing.
        let visit = |battle: &mut Self, other| {
            if other == uid || !battle.unit(owner).buffs.acts(other) {
                return;
            }
            let other = BuffId {
                target: owner,
                uid: other,
            };
            for &event in events {
                if battle.unit(owner).buffs.is_marked(uid) {
                    return;
                }
                battle.run_buff(event, other);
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
        let buffs = &self.unit(owner).buffs;
        let (source, board) = (buffs.source(uid), buffs.board(uid).cloned());
        let own = ObjectPtr::new(self, owner);
        // 2749BEC: one that is not alive leaves the tile of the layer outside.
        let tile = self.alive(owner).then(|| self.root_tile(owner));
        let push = |top: &mut Layer| {
            top.buff = Some(buff);
            top.source = source;
            top.tile = tile.unwrap_or(top.tile);
            if event.row().aims == Aims::Owner {
                top.target = Some(own);
            }
        };
        let run = |battle: &mut Self| {
            let mut snapshot = battle.snapshot();
            battle.run_actions(&lists[&event], board.as_ref(), BUFF, &mut snapshot);
            snapshot
        };
        let leave = |battle: &mut Self| battle.unit_mut(owner).buffs.leave(uid);
        Some(self.within(push, |battle| battle.scoped(run, leave)))
    }
}
