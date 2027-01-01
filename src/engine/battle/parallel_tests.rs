use super::ability_component_tests::{animated, spec};
use super::buff_tests::stunning;
use super::node_tests::strikes;
use super::search_tests::{Finder, selector};
use super::sequence_tests::fixture_clips;
use super::sequence_tests::{ENDLESS, acts, buffs, gives, plain};
use super::skill_tests::{alone_on, fill, only, rows, run_to, sp};
use super::talent_tests::{edited_neighbours, passive};
use super::*;
use crate::engine::{InstanceId, TickEvent};
use crate::entity::{AbilitySpec, ComponentKey, TargetSource};
use crate::parts::ability::{action, buff::ActiveBuff, group};
use crate::trace::Event;
use serde_json::json;
use std::sync::Arc;

const TODDIFONS: &str = "char_363_toddi";
const COST: i64 = 35 << 32;
const STEP: i64 = 143_165_440;
const PERIOD: i64 = 20 << 32;
const LEFT: i64 = 81_920;

fn with_children(
    ops: &[(u32, u8)],
    edit: impl FnOnce(&mut [AbilitySpec]),
) -> (BattleController, InstanceId, [ComponentKey; 3]) {
    let mut b = alone_on(TODDIFONS, (1, 2), ops, |run| {
        let abilities = &mut run.squad[0].combat.abilities;
        let group = abilities.len() - 1;
        edit(&mut abilities[group - 2..group]);
        fixture_clips(&mut run.squad[0].combat);
    });
    // As a point comes, so that the next one takes a whole second.
    run_to(&mut b, 31);
    let id = only(&b);
    fill(&mut b, id);
    run_to(&mut b, 40);
    let group = b.unit(id).combat.strike.unwrap();
    let children = &b.unit(id).combat.abilities[group.0].children;
    let abilities = [group, children[0].0, children[1].0];
    (b, id, abilities)
}

fn toddifons(ops: &[(u32, u8)]) -> (BattleController, InstanceId, [ComponentKey; 3]) {
    with_children(ops, |_| {})
}

fn casts(b: &BattleController, id: InstanceId, abilities: [ComponentKey; 3]) -> [bool; 3] {
    abilities.map(|a| b.part(id, a.0).cast.active)
}
