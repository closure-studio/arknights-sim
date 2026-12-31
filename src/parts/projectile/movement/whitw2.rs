//! GroupedMovement driven by MovementSwitchControllerForWhitw2 (cs 688015): away from the owner, after the nearest
//! enemy, along with it, and round in place while there is none. The index of the group is the MovementType.
use super::grouped::Group;
use super::*;
use crate::engine::{Blackboard, By, OptionsData, TargetOptions};
use crate::entity::BuffData;

const TRACE: usize = 1;
const ATTACH: usize = 2;
const HOVER: usize = 3;

#[derive(Debug)]
pub(crate) struct Wolf {
    /// Its first period is how long the straight flight lasts.
    pub group: Group,
    pub options: Arc<OptionsData>,
    /// `_speed` of the child that traces.
    pub speed: f32,
    pub mark: Arc<BuffData>,
    /// `_traceTargetBuffManagerBuffKey`
    pub manager: String,
    /// `_randomOffsetMin` and `_randomOffsetMax`
    pub offset: ([f32; 2], [f32; 2]),
}
#[derive(Clone, Default)]
pub(super) struct Control {
    options: Option<TargetOptions>,
    target: Option<ObjectPtr>,
}

impl Wolf {
    /// UpdateTarget 2EE8734.
    fn choose(&self, b: &mut BattleController, me: PartRef) -> Option<InstanceId> {
        let source = b.shot_source(me.projectile).filter(|&id| b.alive(id))?;
        let name = self.group.abilities.get(Group::index(b, me))?;
        let ability = b.named_ability(source, name).filter(|_| !name.is_empty())?;
        let selector = b.ability_selector(&ability)?;
        let [x, y, _] = b.shot(me.projectile).position;
        let mut nearest = (1e8_f32, None);
        for id in b.find_targets(&selector)? {
            let [u, v, _] = b.root_position(id);
            let far = (u - x) * (u - x) + (v - y) * (v - y);
            // MathUtil.LT of floats 99EA7B8.
            if far < nearest.0 - EPS {
                nearest = (far, Some(id));
            }
        }
        let id = nearest.1?;
        let ptr = ObjectPtr::new(b, id);
        Group::wolf(b, me).target = Some(ptr);
        b.trace_target(me.projectile, &Aim::Unit(ptr));
        Some(id)
    }
    /// 2EE80A0 to 2EE80E4.
    fn hunt(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        self.group.switch(b, me, TRACE, true);
        let aim = Aim::Unit(ObjectPtr::new(b, target));
        Group::aim(b, me, aim);
        self.mark(b, me, target);
    }
    /// The rest of a hunt that is not the first, 2EE8190: SetUnReached and ResetMoveSpeed 2ED26FC.
    fn hunt_again(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        self.hunt(b, me, target);
        Advanced::unreach(b, me);
        b.shot_part_mut::<Moved>(me).speed = self.speed;
    }
    /// _AddTraceTargetBuff 2EE82D4.
    fn mark(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        let Some(source) = b.shot_source(me.projectile) else {
            return;
        };
        let Some(ability) = b.shot(me.projectile).ability.clone() else {
            return;
        };
        let board = self.mark.join(&Blackboard::default());
        let given = (target, Some(source));
        let Some(new) = b.create_buff(given, &self.mark, board, Some(&ability), None) else {
            return;
        };
        let manager = b.enabled_buffs(source, &self.manager, By::Anyone).next();
        if let Some(manager) = manager {
            b.derive(new, manager, true);
        }
    }
    /// _CheckProjectileMissTarget 2EE8588.
    fn misses(&self, b: &mut BattleController, me: PartRef) -> bool {
        let target = b.shot_target(me.projectile).filter(|&id| b.alive(id));
        let Some(unit) = target.map(|id| b.unit(id)) else {
            return true;
        };
        let (gone, side) = (unit.disappeared, unit.side);
        let options = &Group::wolf(b, me).options;
        gone || !options.as_ref().is_some_and(|own| own.admits(side))
    }
    /// 2EE7A8C
    fn update(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let hover = |b: &mut BattleController| self.group.switch(b, me, HOVER, true);
        match Group::index(b, me) {
            TRACE => {
                if b.shot(me.projectile).reached {
                    return self.group.switch(b, me, ATTACH, true);
                }
                if !self.misses(b, me) {
                    return;
                }
                let target = Group::wolf(b, me).target.and_then(|ptr| ptr.lock(b));
                if let Some(target) = target.filter(|&id| b.alive(id)) {
                    b.remove_one_buff(target, &self.mark.key, false);
                }
                hover(b);
            }
            ATTACH => {
                if !self.misses(b, me) {
                    return;
                }
                let ([x0, y0], [x1, y1]) = self.offset;
                let random = b.random_imp();
                let (dx, dy) = (random.range_float(x0, x1), random.range_float(y0, y1));
                let [x, y, z] = b.shot(me.projectile).position;
                b.shot_mut(me.projectile).position = [x + dx, y + dy, z].map(crate::math::round4);
                b.moved_colliders(me.projectile);
                match self.choose(b, me) {
                    Some(target) => self.hunt_again(b, me, target),
                    None => hover(b),
                }
            }
            HOVER => {
                if let Some(target) = self.choose(b, me) {
                    hover::restart(b, me);
                    self.hunt_again(b, me, target);
                }
            }
            _ => {
                let Some(timer) = Group::timer(b, me) else {
                    return;
                };
                timer.update(dt);
                if !timer.ready() {
                    return;
                }
                match self.choose(b, me) {
                    Some(target) => self.hunt(b, me, target),
                    None => hover(b),
                }
            }
        }
    }
}

impl ProjectilePart for Wolf {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.group)
    }
    /// 2EE74D0
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.group.init(b, me, start, target);
        let id = me.projectile;
        let ability = b.shot(id).ability.as_ref().and_then(|own| own.lock(b));
        let mut data = OptionsData::clone(&self.options);
        data.purpose = ability.map_or(0, |a| b.ability(a).purpose);
        let options = b.shot_options(id, Arc::new(data));
        *Group::wolf(b, me) = Control {
            options: Some(options),
            target: None,
        };
    }
    /// 2EE1D74: the controller, then the movement that it has chosen.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.update(b, me, dt);
        self.group.current(b, me).tick(b, me, dt);
    }
}
