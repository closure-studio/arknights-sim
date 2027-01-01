use crate::engine::{
    BattleController, BlackboardValue, Buff, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, ObjectPtr,
    edited_neighbours,
    projectile::{Launch, Origin},
    scheduler::MAIN,
};
use crate::entity::{Aim, MountKind};
use crate::stage::{AssetKind, prefab::shipped::Shipped};
use serde_json::json;

mod orbit;

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}

fn play_attack(b: &mut BattleController, owner: InstanceId, key: &str) -> Aim {
    let unit = b.unit_mut(owner);
    unit.clips = Shipped::clips(key);
    unit.playback = None;
    unit.mount_sample = None;
    b.play_at_speed(owner, "Attack", 1.).unwrap();
    b.tick_animation(owner, 0.);
    b.aim_at(owner, MountKind(2))
}
