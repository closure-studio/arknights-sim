//! Who launches projectiles and who does something with them: RangedAttack, the abilities that have a projectile as
//! their target, and the nodes.
use super::Reason;
use super::ability_component_tests::{assignment, basic, install, spec};
use super::buff_tests::{buff, run_for, struck};
use super::event_tests::{costs, heard};
use super::modifier_tests::Log;
use super::node_tests::{act, refused, run, run_as};
use super::projectile_rule_tests::{Spy, field, fire_at, impacts, listed};
use super::projectile_tests::*;
use super::skill_tests::{alone, fill, only, run_to};
use crate::engine::action::{ActionList, FROM_PROJECTILE};
use crate::engine::context::Snapshot;
use crate::engine::{
    BattleController, Fp, InstanceId, Listener, ObjectPtr, RangeClass, RangeData, RangeOptions,
    RangeTable, Shape, UnitEvent,
};
use crate::entity::{
    AbilityRef, Aim, Attribute, DamageType, MELEE, MountKind, NORMAL, PartRef, ProjectileData,
    ProjectileEvent, TargetSource,
};
use crate::math::round4;
use crate::parts::ability::attack::{MultiAttack, Several};
use crate::parts::ability::hit::BasicAttack;
use crate::parts::ability::projectile_aura::{
    Check, Eliminate, MoveScale, ProbEliminate, ProjectileAura,
};
use crate::parts::ability::ranged::{Destination, Lost, MountGroup, Plain, Ranged};
use crate::parts::node::hit::Damage;
use crate::parts::projectile::class::Simple;
use crate::parts::projectile::movement::{Flight, Motion, Movement};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) fn slow(shot: Arc<ProjectileData>) -> Ranged<Plain> {
    let mut base = BasicAttack {
        kind: DamageType::Pure,
        ..basic()
    };
    base.base.source = TargetSource::Input;
    base.base.include = true;
    base.base.delay = 0.5;
    shooter(base, shot)
}
pub(super) fn plain(key: &str, speed: f32, life: f32) -> Arc<ProjectileData> {
    let class = Simple {
        forces_at_end: false,
        forces_on_reach: true,
        ..simple(life)
    };
    let flight = Flight {
        reaches_at_end: false,
        ..flight()
    };
    let kind = advanced(speed);
    Arc::new(made(key, class, vec![Arc::new(Movement { flight, kind })]))
}
pub(super) fn flying(b: &BattleController, key: &str) -> Vec<InstanceId> {
    let shots = b.shots().into_iter().filter_map(|shot| shot.lock(b));
    shots.filter(|&id| *b.shot(id).data.key == *key).collect()
}

#[derive(Debug)]
struct Round(f32);
impl RangeClass for Round {
    fn init(&self, range: &mut crate::engine::Range, _: &RangeOptions, _: &RangeTable) {
        range.shapes = vec![Shape::Circle {
            center: (0., 0.),
            radius: self.0,
        }];
        range.origin = Some(range.shapes.clone());
    }
}
pub(super) fn aura(
    b: &mut BattleController,
    check: Check,
    behaviour: impl crate::engine::ability::BehaviourClass + 'static,
) -> AbilityRef {
    let owner = b.operators().next().unwrap().0;
    let mut own = spec(ProjectileAura(check));
    own.behaviours.push(Arc::new(behaviour));
    let a = b.make_abilities(owner, &[own]).pop().unwrap();
    let data = RangeData {
        path: 0.into(),
        class: Arc::new(Round(1.)),
        frames: None,
        turns: false,
        reads_board: false,
        solid: None,
    };
    let range = b.make_range(data, ObjectPtr::new(b, owner));
    b.ability_mut(&a).collider = Some(range);
    b.give_ability(&a, owner, &assignment());
    b.attach_ability(&a, owner, false);
    a
}
pub(super) fn any() -> Check {
    Check {
        graphic_exclude: false,
        side: 1,
        kind: None,
        keys: Vec::new(),
        own_only: false,
    }
}

pub(super) fn emit(fields: Value) -> super::node_tests::Act {
    let mut all = json!({
        "_mountPoint": "MUZZLE", "_emitOnRootTile": false, "_ev": "ON_HIT_OBJECT", "_actions": [],
        "_overwriteActions": false, "_buffDataList": [], "_overwriteBuffs": false,
        "_sourceType": "BUFF_OWNER", "_targetType": "TARGET", "_targetPosFromBB": false,
        "_projectileKey": "projectile_arrow", "_useSourceAsProjectileSource": false,
        "_useProjectileAsTarget": false, "_useTargetAsStartPoint": false,
        "_useSourceProjectileAsStartPoint": false, "_startPosFromBB": false, "_startPosRowKey": "",
        "_startPosColKey": "", "_checkPosAsTile": true, "_extraBlackboard": false,
        "_overwriteBlackboard": false, "_useTileAsTarget": false, "_cacheAtkToActions": false,
        "_useSnapshotAbilityWhenFromBuff": false, "_useTargetRootTile": false,
        "_useAbilityTileSelector": false, "_abilityName": "", "_useAbilityFromOther": false,
        "_abilityOwner": "SOURCE", "_dealHitTargetAfterCreate": false, "_forceDealHitTarget": true,
    });
    for (name, value) in fields.as_object().unwrap() {
        all[name] = value.clone();
    }
    act("EmitProjectile", all)
}
pub(super) fn carrier() -> (BattleController, InstanceId, u32, [InstanceId; 3]) {
    let mut data = made("projectile_arrow", simple(9.), vec![moves(0.01)]);
    data.base.managed = true;
    let shot = Arc::new(data);
    let (mut b, a, all) = field(shot.clone());
    let owner = b.ability_owner(&a);
    let game_run = Arc::make_mut(&mut b.running_game().run);
    game_run.shots.insert("projectile_arrow".into(), shot);
    let own = b.give_ability_buff(&a, owner, &Arc::new(buff("carrier", &[]).into()));
    (b, owner, own.unwrap().uid, all)
}

#[derive(Debug)]
struct Releases(Simple, Arc<std::sync::Mutex<Vec<bool>>>);
impl crate::engine::projectile::ProjectileClass for Releases {
    fn base(&self) -> Option<&dyn crate::engine::projectile::ProjectileClass> {
        Some(&self.0)
    }
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        self.0.stopped(b, me);
        let gone = b.shot(me).graphic.lock(b).is_none();
        self.1.lock().unwrap().push(gone);
    }
}
