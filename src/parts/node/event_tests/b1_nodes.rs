use super::*;
use crate::engine::{Attribute, CancelReason, context::AttackInfo};
use crate::entity::{AbilityRef, DamageType};
use crate::parts::ability::listener;
use crate::stage::{AssetKind::Character, GridPosition};

pub(super) fn hosted(
    (key, skill): (&str, i32),
    linked: bool,
) -> (Battle, InstanceId, InstanceId, Snapshot) {
    let (mut b, host, how) = token_projectile::deploy(key, skill);
    let card = b.token_card(host).unwrap();
    let crate::engine::SpawnResult::Succeeded(Some(token)) = b.spawn_card(card, at(3, 5), 1, how)
    else {
        panic!("the token did not deploy");
    };
    advance(&mut b, 45);
    if !linked {
        let own = b.character(token).data;
        let run = std::sync::Arc::make_mut(&mut b.running_game().run);
        run.squad[own].linked += 100;
    }
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, host, host));
    (b, token, host, s)
}
pub(super) fn advance(b: &mut Battle, frames: u32) {
    for _ in 0..frames {
        b.on_tick(|_, _| {});
    }
}
fn fill(b: &mut Battle, id: InstanceId) {
    let cost = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(cost);
}
fn casts(b: &mut Battle, id: InstanceId, name: &str) -> AbilityRef {
    fill(b, id);
    assert!(b.op_trig_skill(id, false, false));
    for _ in 0..90 {
        if let Some(a) = b.named_ability(id, name) {
            return a;
        }
        advance(b, 1);
    }
    panic!("{name}");
}

fn listening(key: &str, skill: i32, row: i32, name: &str) -> (Battle, InstanceId, AbilityRef) {
    let (mut b, id) = if key == "char_1046_sbell2" {
        let (b, id, _) = token_projectile::deploy(key, skill);
        (b, id)
    } else {
        let (b, id, _) = w3_r3::deployed(key, skill, row);
        (b, id)
    };
    if !b.unit(id).located {
        advance(&mut b, 45);
    }
    let a = listener::named(&b, id, name).unwrap();
    (b, id, a)
}
pub(super) fn at(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}
fn lay(b: &mut Battle, a: &AbilityRef, tiles: &[(GridPosition, i32)]) {
    for &(g, n) in tiles {
        for _ in 0..n {
            listener::attach_to(b, a, g);
        }
    }
}
fn snow(b: &Battle, a: &AbilityRef) -> Vec<(i32, i32, i32)> {
    let mut all: Vec<_> = b
        .all_tiles()
        .map(|g| (g.row, g.col, listener::times(b, a, Some(g))))
        .filter(|&(.., n)| n >= 0)
        .collect();
    all.sort_unstable();
    all
}
fn command(key: &str, event: &str) -> ActionList {
    let all = template(key);
    let row = pick(
        &all["eventToActions"][event],
        "ManageSbell2AttachListenerAbility",
    );
    checked_node(row.unwrap().clone(), "_isS1RelatedOperate")
}
