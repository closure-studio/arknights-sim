//! Contacts are dispatched inside the physics step, before AfterSimulate writes the rounded position.
use crate::engine::projectile::Touch;
use crate::engine::{
    Arg, BattleController, BattleEvent, InstanceId, ObjectPtr, RangeRef, Shape, turned_up,
};
use crate::entity::{AbilityRef, Contacts, PartRef, Toucher};
use crate::math::Vec2;
use crate::trace::Event;

impl BattleController {
    pub(crate) fn watch_range(&mut self, a: &AbilityRef, range: &RangeRef) {
        self.unwatch_range(a);
        let id = self.ability_owner(a);
        let index = self.unit(id).aura_attachments;
        self.unit_mut(id).aura_attachments += 1;
        let owner = Toucher::Aura(a.clone(), range.clone());
        self.contacts.push(Contacts::new(owner, index));
    }
    pub(crate) fn unwatch_range(&mut self, a: &AbilityRef) {
        self.contacts
            .retain(|c| !matches!(&c.owner, Toucher::Aura(own, _) if own == a));
    }
    /// The colliders of a part meet others until its projectile goes.
    pub(crate) fn watch_part(&mut self, me: PartRef) {
        self.contacts
            .push(Contacts::new(Toucher::Part(me), me.index as u32));
    }
    pub(in crate::engine::battle) fn unwatch_shot(&mut self, id: InstanceId) {
        self.contacts
            .retain(|c| !matches!(&c.owner, Toucher::Part(own) if own.projectile == id));
    }
    /// Watches append in attachment order. A dead target's cached ID survives recycling.
    pub fn aura_rows(&self, id: InstanceId) -> Vec<Event> {
        let mut rows = Vec::new();
        for watch in &self.contacts {
            let Toucher::Aura(a, _) = &watch.owner else {
                continue;
            };
            let ability = self.ability(a);
            if watch.inside.is_empty() || ability.owner.lock(self) != Some(id) {
                continue;
            }
            let mut targets: Vec<_> = watch
                .inside
                .iter()
                .map(|&(ptr, n)| (ptr.cached_uid(), n as u32))
                .collect();
            targets.sort_unstable_by_key(|&(uid, _)| uid);
            rows.push(Event::AuraEnd {
                uid: self.instance_uid(id),
                class: ability.name.into(),
                index: watch.index,
                targets,
            });
        }
        rows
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
                let radius = self.unit(target).body_radius();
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
                // Its object is off before its birth (29E4AA0, 29ECB2C).
                Toucher::Part(me) => {
                    self.instance_uid(me.projectile) == 0 || !self.borned(me.projectile)
                }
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
        let walls = map.border();
        let shot = self.shot(me.projectile);
        let [x, y, _] = shot.position;
        let shapes = self.part_colliders(me);
        let out = shapes.iter().any(|shape| {
            let shape = shape.tilted(shot.tilt);
            let mut walls = walls.iter();
            walls.any(|&((a, b), (w, h))| {
                meets(&shape, shot.facing, (a - x, b - y), (w * 0.5, h * 0.5))
            })
        });
        let own = Toucher::Part(me);
        let Some(watch) = self.contacts.iter_mut().find(|c| c.owner == own) else {
            return;
        };
        if !std::mem::replace(&mut watch.border, out) && out {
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

#[test]
fn aura_end_uses_attachment_order_and_cached_sorted_ids() {
    let (mut b, owner, other) = crate::engine::battle::talent_tests::neighbours();
    let (a, range, index) = b
        .contacts
        .iter()
        .find_map(|watch| match &watch.owner {
            Toucher::Aura(a, range) if b.ability_owner(a) == owner => {
                Some((a.clone(), range.clone(), watch.index))
            }
            _ => None,
        })
        .unwrap();
    b.unwatch_range(&a);
    b.watch_range(&a, &range);
    assert!(b.aura_rows(owner).is_empty());
    let stale = b.allocate(crate::engine::PlayerSide::Default, None, "BObject");
    let target = ObjectPtr::new(&b, stale);
    let last = b.instance_uid(stale);
    b.recycle(stale);
    let first = ObjectPtr::new(&b, other);
    let watch = b.contacts.last_mut().unwrap();
    watch.inside = vec![(target, 2), (first, 1)];
    assert_eq!(
        b.aura_rows(owner),
        [Event::AuraEnd {
            uid: b.instance_uid(owner),
            class: b.ability(&a).name.into(),
            index: index + 1,
            targets: vec![(b.instance_uid(other), 1), (last, 2)],
        }]
    );
}

/// Whether a collider, turned with its body by this angle, overlaps the box around `at` with half of its size.
fn meets(shape: &Shape, (cos, sin): Vec2, (x, y): Vec2, (wide, high): Vec2) -> bool {
    // Its centre as the body sees it.
    let (x, y) = (x * cos + y * sin, y * cos - x * sin);
    match *shape {
        Shape::Circle {
            center: (a, b),
            radius,
        } => {
            let (dx, dy) = (a - x, b - y);
            let wall = Shape::Box {
                center: (0., 0.),
                size: (wide * 2., high * 2.),
            };
            wall.touches((dx * cos - dy * sin, dx * sin + dy * cos), radius)
        }
        Shape::Box {
            center: (a, b),
            size: (width, height),
        } => {
            let (dx, dy) = (a - x, b - y);
            let (width, height) = (width / 2., height / 2.);
            let (c, s) = (cos.abs(), sin.abs());
            // Along the axes of the one and of the other, each with the skin of Shape::touches.
            let far = |distance: f32, own: f32, other: f32| distance.abs() > own + other + 0.02;
            !(far(dx, width, wide * c + high * s)
                || far(dy, height, wide * s + high * c)
                || far(dx * cos - dy * sin, wide, width * c + height * s)
                || far(dx * sin + dy * cos, high, width * s + height * c))
        }
    }
}
