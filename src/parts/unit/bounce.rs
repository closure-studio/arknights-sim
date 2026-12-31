//! Torappu.Battle.BounceEnemy (cs 286880): it loses the material of its collider while something pulls it.
//! MarblesLikeEnemy (cs 662571) rolls: it gets faster until it meets something.
use super::enemy::EnemyClass;
use crate::engine::{
    Attribute, BattleController, EnemyState, Fp, InstanceId, ObjectPtr, UnitClass,
};
use crate::entity::Material;
use crate::entity::cursor::{At, CursorOptions, Slot};
use crate::math::Vec2;
use crate::parts::cursor::MarblesCursor;
use crate::read::{Fields, Result};
use crate::stage::route::RouteRef;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Bounce;

fn coat(battle: &mut BattleController, id: InstanceId, material: Option<Material>) {
    if let Some(solid) = &mut battle.enemy_mut(id).body.solid {
        solid.material = material.unwrap_or_default();
    }
}

/// `_moveLeftAnimKey` and `_moveRightAnimKey`.
#[derive(Debug)]
pub(super) struct Marbles {
    left: String,
    right: String,
}

/// _TryUpdateAttribute 2BB6630.
fn set_speed(b: &mut BattleController, id: InstanceId, speed: Fp) {
    let own = Attribute::MoveSpeed;
    if !b.unit(id).attributes.raw.get(own).near(speed) {
        b.overwrite_raw(id, own, speed, true);
    }
}

/// DoCollisionSpeedLoss 2BB64B8 with _UpdateMoveVelocity 2BB6740: it has met something with `force`.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "31697BC and 316B6D4: the nodes of act44side call it"
    )
)]
pub(crate) fn lose_speed(b: &mut BattleController, id: InstanceId, force: i32) {
    let class = Arc::clone(&b.enemy(id).steering.class);
    let Some(own) = class.marbles() else {
        return;
    };
    let (none, all) = (Fp::from(0), Fp::from(1));
    let left = (all - own.speed_loss).clamp(none, all);
    set_speed(
        b,
        id,
        b.unit(id).attributes.raw.get(Attribute::MoveSpeed) * left,
    );
    let (x, y) = b.enemy(id).steering.velocity;
    let left = 1. - own.velocity_loss.as_float();
    b.enemy_mut(id).steering.velocity = if own.clear_force <= force {
        (0., 0.)
    } else {
        (x * left, y * left)
    };
}

impl Marbles {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            left: d.nullable("_moveLeftAnimKey")?.unwrap_or_default(),
            right: d.nullable("_moveRightAnimKey")?.unwrap_or_default(),
        }))
    }
    /// _UpdateMoveSpeed 2BB5D28.
    fn speed_up(b: &mut BattleController, id: InstanceId, dt: Fp) {
        let class = Arc::clone(&b.enemy(id).steering.class);
        let Some(own) = class.marbles() else {
            return;
        };
        if b.enemy(id).state() == Some(EnemyState::Unbalance) {
            let (x, y) = b.enemy(id).forced.velocity;
            let (squared, most) = (x * x + y * y, own.max_pushed);
            if squared > most * most {
                let length = squared.sqrt();
                b.enemy_mut(id).forced.velocity = (most * (x / length), most * (y / length));
            }
            return;
        }
        let now = b.unit(id).attributes.raw.get(Attribute::MoveSpeed);
        let speed = (now + dt * own.acceleration).clamp(Fp::from(0), own.max_speed);
        set_speed(b, id, speed);
    }
    /// _UpdateAnimation 2BB5F5C.
    fn roll(&self, b: &mut BattleController, id: InstanceId) {
        if b.enemy(id).state() == Some(EnemyState::Unbalance) || !b.alive(id) {
            return;
        }
        let (x, y) = b.velocity(id);
        let key = if x < 0. { &self.left } else { &self.right };
        b.play_at_speed(id, key, 1.);
        b.update_time_scale(id, (x * x + y * y).sqrt());
    }
}

const OWN: Slot = Slot::Own;

impl UnitClass for Marbles {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&Bounce)
    }
    /// 2BB5B80.
    fn velocity(&self, b: &BattleController, id: InstanceId) -> Vec2 {
        if b.moves_by_itself(id) {
            return b.enemy(id).steering.velocity;
        }
        Bounce.velocity(b, id)
    }
    /// 2BB5A4C and 2BB5AB4: always its own one, which nobody gives another route.
    fn main_cursor(&self, _: &BattleController, id: InstanceId) -> At {
        At { id, slot: OWN }
    }
    fn move_cursor(&self, _: &BattleController, id: InstanceId) -> At {
        At { id, slot: OWN }
    }
    /// 2BB533C: m_cursor stays as it is beside it.
    fn init_enemy(&self, b: &mut BattleController, id: InstanceId, route: RouteRef) {
        Bounce.init_enemy(b, id, route.clone());
        let at = At { id, slot: OWN };
        let options = CursorOptions::default();
        b.start_cursor(at, Arc::new(MarblesCursor), route, (0., 0.), options);
    }
    /// 2BB5C8C, also on the tick on which it dies or leaves.
    fn tick_unit(&self, b: &mut BattleController, id: InstanceId, dt: Fp) {
        Bounce.tick_unit(b, id, dt);
        Self::speed_up(b, id, dt);
        self.roll(b, id);
    }
    fn only_unbalanced(&self) -> bool {
        false
    }
    fn init_unit(&self, b: &mut BattleController, id: InstanceId, dummy: bool) {
        b.unit_mut(id).own.add(Coating(None));
        Bounce.init_unit(b, id, dummy);
    }
}
#[derive(Clone)]
struct Coating(Option<Material>);
pub(in crate::parts) fn assign_material(
    b: &mut BattleController,
    id: InstanceId,
    material: Material,
) {
    // 2BB6418: the first assigned material belongs to this body, not the prefab.
    if matches!(b.unit(id).own.find::<Coating>(), Some(Coating(None))) {
        b.unit_mut(id).own.get_mut::<Coating>().0 = Some(material);
        coat(b, id, Some(material));
    }
}

impl UnitClass for Bounce {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2B59FE8.
    fn begin_pull(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        source: ObjectPtr,
        direction: Vec2,
        force: f32,
    ) -> bool {
        coat(battle, id, None);
        EnemyClass.begin_pull(battle, id, source, direction, force)
    }
    /// 2B5A0C8, also if another one still pulls it.
    fn end_pull(&self, battle: &mut BattleController, id: InstanceId, source: ObjectPtr) {
        EnemyClass.end_pull(battle, id, source);
        let own = battle
            .unit(id)
            .own
            .find::<Coating>()
            .and_then(|c| c.0)
            .or_else(|| {
                battle
                    .enemy(id)
                    .prefab
                    .body
                    .solid
                    .map(|solid| solid.material)
            });
        coat(battle, id, own);
    }
}
