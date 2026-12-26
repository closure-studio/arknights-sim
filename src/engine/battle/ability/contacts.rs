//! Contacts are dispatched inside the physics step, before AfterSimulate writes the rounded position.
use crate::engine::projectile::Touch;
use crate::engine::{
    Arg, BattleController, BattleEvent, InstanceId, ObjectPtr, RangeRef, Shape, turned_up,
};
use crate::entity::{AbilityRef, Contacts, PartRef, Toucher};
use crate::math::Vec2;

impl BattleController {
    pub(crate) fn watch_range(&mut self, a: &AbilityRef, range: &RangeRef) {
        self.unwatch_range(a);
        let owner = Toucher::Aura(a.clone(), range.clone());
        self.contacts.push(Contacts::new(owner));
    }
    pub(crate) fn unwatch_range(&mut self, a: &AbilityRef) {
        self.contacts
            .retain(|c| !matches!(&c.owner, Toucher::Aura(own, _) if own == a));
    }
    /// The colliders of a part meet others until its projectile goes.
    pub(crate) fn watch_part(&mut self, me: PartRef) {
        self.contacts.push(Contacts::new(Toucher::Part(me)));
    }
    pub(in crate::engine::battle) fn unwatch_shot(&mut self, id: InstanceId) {
        self.contacts
            .retain(|c| !matches!(&c.owner, Toucher::Part(own) if own.projectile == id));
    }
    pub(crate) fn aura_units(&self) -> Vec<InstanceId> {
        self.tables().all().to_vec()
    }
    /// Multiple hits by the colliders of one owner count as one enter (inferred from TargetRef.refCnt).
    fn contact_count(&self, owner: &Toucher, target: InstanceId) -> usize {
        match owner {
            Toucher::Aura(a, range) => {
                let Some(owner) = self.ability(a).owner.lock(self) else {
                    return 0;
                };
                let (origin, point) = (self.ability_position(owner), self.ability_position(target));
                let range = self.ranges.get(range);
                let local = turned_up(
                    (point.0 - origin.0, point.1 - origin.1),
                    self.range_direction(range),
                );
                let radius = self.unit(target).body.map_or(0., |body| body.radius);
                let shapes = range.shapes.iter();
                shapes.filter(|shape| shape.touches(local, radius)).count()
            }
            Toucher::Part(me) => {
                let shapes = self.part_colliders(*me);
                let shapes = shapes.iter();
                shapes
                    .filter(|shape| self.shot_touches(me.projectile, shape, target))
                    .count()
            }
        }
    }
    fn deliver_contact(&mut self, owner: &Toucher, id: InstanceId, count: usize) {
        let target = ObjectPtr::new(self, id);
        let Some(watch) = self.contacts.iter_mut().find(|c| &c.owner == owner) else {
            return;
        };
        let entered = watch.update(target, count);
        match (owner, entered) {
            (Toucher::Aura(a, _), Some(entered)) => {
                self.trig_or_queue_fixed_entity_event(id, |b, id| b.contact(a, id, entered));
            }
            (Toucher::Part(me), Some(true)) => self.touch_part(*me, Touch::Enter(id)),
            (Toucher::Part(me), Some(false)) => self.touch_part(*me, Touch::Exit(id)),
            (Toucher::Part(me), None) if count > 0 => self.touch_part(*me, Touch::Stay(id)),
            (_, None) => {}
        }
    }
    fn touch_part(&mut self, me: PartRef, what: Touch) {
        let class = self.shot(me.projectile).parts[me.index].class.clone();
        class.touch(self, me, what);
    }
    fn part_colliders(&self, me: PartRef) -> Vec<Shape> {
        let class = self.shot(me.projectile).parts[me.index].class.clone();
        class.colliders(self, me)
    }
    pub(in crate::engine) fn enter_contacts(&mut self) {
        if self.contacts.is_empty() {
            return;
        }
        // Simultaneous enters are ordered by uid. Native uses fixture IDs, absent from the export.
        let mut units: Vec<_> = self.units().map(|(id, _)| id).collect();
        units.sort_by_key(|&id| self.instance_uid(id));
        let units: Vec<_> = units
            .into_iter()
            .map(|id| ObjectPtr::new(self, id))
            .collect();
        let owners: Vec<_> = self.contacts.iter().map(|c| c.owner.clone()).collect();
        for owner in owners {
            let gone = match &owner {
                Toucher::Aura(a, _) => self.ability(a).owner.lock(self).is_none(),
                Toucher::Part(me) => self.instance_uid(me.projectile) == 0,
            };
            if gone {
                continue;
            }
            if let Toucher::Part(me) = owner {
                self.meet_border(me);
            }
            if let Some(c) = self.contacts.iter_mut().find(|c| c.owner == owner) {
                c.retain(|p| units.contains(&p));
            }
            for ptr in &units {
                let Some(id) = ptr.lock(self) else {
                    continue;
                };
                // A stop from within has taken the colliders away.
                if !self.contacts.iter().any(|c| c.owner == owner) {
                    break;
                }
                let count = self.contact_count(&owner, id);
                self.deliver_contact(&owner, id, count);
            }
        }
    }
    /// DeathArea 27ECA30: a box of thickness 1 along each edge of the map.
    fn meet_border(&mut self, me: PartRef) {
        let map = &self.game().expect("units exist only in a game").stage().map;
        let (right, top) = (map.width as f32 - 0.5, map.height as f32 - 0.5);
        let shot = self.shot(me.projectile);
        let [x, y, _] = shot.position;
        let out = self.part_colliders(me).iter().any(|shape| {
            let ((dx, dy), (across, along)) = reach(shape, shot.facing);
            let (x, y) = (x + dx, y + dy);
            x - across <= -0.5 || x + across >= right || y - along <= -0.5 || y + along >= top
        });
        let own = Toucher::Part(me);
        let Some(watch) = self.contacts.iter_mut().find(|c| c.owner == own) else {
            return;
        };
        if out && !std::mem::replace(&mut watch.border, out) {
            self.touch_part(me, Touch::Border);
        }
    }
    /// 2B6E89C: notify global listeners before switching the collider off. Re-entry is next step.
    pub(crate) fn rejoin_auras(&mut self, id: InstanceId) {
        self.emit(BattleEvent::RallypointReborn, id, Arg::Nothing);
        let owners: Vec<_> = self.contacts.iter().map(|c| c.owner.clone()).collect();
        for owner in owners {
            let own = matches!(&owner, Toucher::Aura(a, _) if self.ability(a).owner.lock(self) == Some(id));
            if !own {
                self.deliver_contact(&owner, id, 0);
            }
        }
    }
}

/// Where the centre of a collider is from its body, and how far it reaches along each axis.
fn reach(shape: &Shape, (cos, sin): Vec2) -> (Vec2, Vec2) {
    let turn = |(x, y): Vec2| (x * cos - y * sin, x * sin + y * cos);
    match *shape {
        Shape::Circle { center, radius } => (turn(center), (radius, radius)),
        Shape::Box {
            center,
            size: (width, height),
        } => {
            let (a, b) = (width / 2., height / 2.);
            let across = (a * cos).abs() + (b * sin).abs();
            let along = (a * sin).abs() + (b * cos).abs();
            (turn(center), (across, along))
        }
    }
}
