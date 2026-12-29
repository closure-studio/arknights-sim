//! Torappu.Battle.FollowerEnemy (cs 523922) and BObjectFollowerEnemy (cs 261818): where another one is, they are.
use super::enemy::EnemyClass;
use crate::engine::{BattleController, InstanceId, ObjectPtr, Reason, UnitClass};
use crate::entity::EnemyState;
use crate::math::EPS;
use crate::read::{Fields, Result};
use std::sync::Arc;

/// Whom it follows (m_hostEnemy, m_hostObjectPtr).
#[derive(Clone)]
pub(crate) struct Host(pub ObjectPtr);

fn host(battle: &BattleController, id: InstanceId) -> ObjectPtr {
    let own = battle.unit(id).own.find::<Host>();
    own.map_or(ObjectPtr::NULL, |own| own.0)
}

/// Without one it dies, by nobody's hand, and does not come back.
fn give_up(battle: &mut BattleController, id: InstanceId) {
    battle.enemy_mut(id).hanging = false;
    battle.suicide(id, false, true);
}

#[derive(Debug)]
pub(super) struct Follower;

impl UnitClass for Follower {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2BA5128. Its host is the last of the living enemies with that UID, and it hangs as its host does.
    fn move_by_route(&self, battle: &mut BattleController, id: InstanceId, _: f32) {
        if host(battle, id) == ObjectPtr::NULL {
            let wanted = battle.enemy(id).host_uid;
            let mut units = battle.tables().all().iter().rev().copied();
            let own = units.find(|&other| {
                battle.is_enemy(other)
                    && battle.alive(other)
                    && battle.instance_uid(other) == wanted
            });
            match own {
                Some(own) => {
                    let own = Host(ObjectPtr::new(battle, own));
                    battle.unit_mut(id).own.add(own);
                }
                None => give_up(battle, id),
            }
        }
        // It asks again after its death, which then changes nothing.
        let Some(own) = host(battle, id).lock(battle) else {
            give_up(battle, id);
            return;
        };
        // IsHanging 2B8AC90.
        let host = battle.enemy(own);
        let hangs = host.state() == Some(EnemyState::Move) && host.move_hanging();
        battle.enemy_mut(id).hanging = hangs;
        battle.set_position(id, battle.enemy(own).map_position());
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Direction(pub crate::math::Vec2);

#[derive(Debug)]
pub(super) struct Act3FunProjectile;
impl UnitClass for Act3FunProjectile {
    fn first_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        EnemyState::Move as i32
    }
    // 2E2224C/714: only Danmaku measures to the aircraft, in all three axes.
    fn hatred(&self, b: &BattleController, id: InstanceId) -> crate::engine::Fp {
        use crate::engine::Fp;
        if b.mode.kind() != 3 {
            return b.enemy_hatred(id);
        }
        let distance = b.mode.aircraft_position(b).map_or(0., |[x, y, z]| {
            let [u, v, w] = b.root_position(id);
            ((x - u) * (x - u) + (y - v) * (y - v) + (z - w) * (z - w)).sqrt()
        });
        -Fp::from_float(distance) + Fp::from_float(b.unit(id).taunt() as f32 * 1e8)
    }
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&Fixed)
    }
}
#[derive(Debug)]
struct Fixed;
impl UnitClass for Fixed {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn set_fixed_direction(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        direction: crate::math::Vec2,
    ) -> bool {
        b.unit_mut(id).own.add(Direction(direction));
        true
    }
    /// 2BA4D9C: no pathfinding or steering. Leaving the map is an exit.
    fn move_by_route(&self, b: &mut BattleController, id: InstanceId, dt: f32) {
        let e = b.enemy(id);
        let (x, y) = e.map_position();
        let speed = e.speed(b.stage());
        let (dx, dy) = b.unit(id).own.find::<Direction>().map_or((1., 0.), |d| d.0);
        b.set_position(id, (x + dx * speed * dt, y + dy * speed * dt));
        b.enemy_mut(id).last_direction = (dx, dy);
        b.enemy_mut(id).hanging = false;
        if !b.on_map(b.grid(id)) {
            b.finish_me(id, Reason::ReachExit);
        }
    }
}

/// BObjectType.
const TYPES: &[(&str, i32)] = &[("PROJECTILE", 0)];

#[derive(Debug)]
pub(super) struct ObjectFollower {
    /// `_bObjectType`: whether its projectile ends with it.
    ends_shot: bool,
}

impl ObjectFollower {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            ends_shot: d.number("_bObjectType", TYPES)? == 0,
        }))
    }
}

impl UnitClass for ObjectFollower {
    fn follows_object(&self) -> bool {
        true
    }
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }

    /// 2B58FA0. It hangs if it was there already.
    fn move_by_route(&self, battle: &mut BattleController, id: InstanceId, _: f32) {
        let Some(own) = host(battle, id).lock(battle) else {
            give_up(battle, id);
            return;
        };
        let [x, y, _] = match battle.is_projectile(own) {
            true => battle.shot(own).position,
            false => battle.root_position(own),
        };
        let (a, b) = battle.enemy(id).map_position();
        let away = ((x - a) * (x - a) + (y - b) * (y - b)).sqrt();
        battle.enemy_mut(id).hanging = away <= EPS;
        battle.set_position(id, (x, y));
    }

    /// 2B58E18.
    fn on_finish(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        EnemyClass.on_finish(battle, id, reason);
        let own = host(battle, id).lock(battle);
        if let Some(own) = own.filter(|&own| self.ends_shot && battle.is_projectile(own)) {
            battle.stop_shot(own);
        }
    }
}
