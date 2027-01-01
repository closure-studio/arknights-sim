//! Which buffs a unit takes, in which order it has them, and which of a group acts.
use super::buff_tests::{buff, run_for, struck};
use super::event_tests::{costs, pays};
use super::node_tests::{
    clear_all, cost, damage, damage_scale, derive, finish_buff, give, named, new, prefer, run_as,
    with,
};
use super::talent_tests::{keyed, neighbours, passive, uids};
use super::{BattleController, Layer};
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::{BlackboardValue, BuffEvent, BuffId, Fp, InstanceId};
use crate::entity::{
    AbilityBuff, Attribute, BuffState, DamageType, LifeType, Limits, Operation, OverrideType,
};
use crate::trace::Event;
use OverrideType::{Default as Each, Extend, ExtendTime, Stack, Unique};
use std::sync::Arc;

use BuffEvent::{BuffBeforeFinish, BuffDisable, BuffEnable, BuffFinish, BuffStart, TakeDamage};

struct Looks(fn(&mut BattleController, BuffId));

impl std::fmt::Debug for Looks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Looks")
    }
}

impl ActionNode for Looks {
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
        (self.0)(battle, snapshot.buff.unwrap());
        true
    }
}

pub(super) fn looks(
    key: &str,
    event: BuffEvent,
    look: fn(&mut BattleController, BuffId),
) -> AbilityBuff {
    let list = ActionList::new(vec![Box::new(Looks(look))]);
    let mut looks = pays(key, &[]);
    looks.edit().template = named(Arc::new([(event, list)].into()));
    looks
}

impl BattleController {
    #[track_caller]
    pub(super) fn assert_enumeration_error(&self, site: &str, uid: u32) {
        let error = self
            .game()
            .unwrap()
            .checked_result()
            .unwrap_err()
            .to_string();
        let frame = self.fixed_frame_cnt();
        assert_eq!(
            error,
            format!("F{frame} {site} uid {uid}: dictionary changed during enumeration")
        );
    }
}

fn grouped(kind: OverrideType) -> AbilityBuff {
    let modifiers = [(Attribute::Atk, Operation::Addition, 10.)];
    let mut own = pays("own", &[(BuffStart, 1), (BuffFinish, 2)]).like(buff("own", &modifiers));
    own.edit().alone = false;
    own.edit().limits = Limits {
        kind,
        most: 3,
        valid: -1,
    };
    own
}

fn state(b: &BattleController, id: InstanceId, uid: u32) -> (Fp, Fp, Option<i32>) {
    let mut plain = b.unit(id).clone();
    plain.buffs = Default::default();
    plain.attributes.mark(Attribute::Atk);
    let added = b.unit(id).atk() - plain.atk();
    (
        added,
        object(b, id, uid).remaining,
        b.unit(id).buffs.stack(uid, false),
    )
}

pub(super) fn object(b: &BattleController, id: InstanceId, uid: u32) -> &BuffState {
    let mut buffs = b.unit(id).buffs.iter();
    buffs.find(|buff| buff.uid == uid).unwrap()
}

fn seconds(seconds: f32) -> Fp {
    Fp::from_float(seconds)
}

fn pay_for_places(b: &mut BattleController, own: BuffId) {
    let buffs = &b.unit(own.target).buffs;
    let all = buffs.clone().begin_walk();
    let mapped = all.iter().filter(|&&uid| buffs.mapped(uid)).count();
    b.modify_cost(None, 100 + 10 * all.len() as i32 + mapped as i32);
}

// 2744224 and 2744318 switch the modifiers before either pre-init buff has started.
