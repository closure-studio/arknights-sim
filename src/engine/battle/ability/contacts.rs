//! Contacts are dispatched inside the physics step, before AfterSimulate writes the rounded position.
use super::super::places::Place;
use crate::engine::projectile::Touch;
use crate::engine::{
    Arg, BattleController, BattleEvent, InstanceId, ObjectPtr, RangeRef, Shape, turned_up,
};
use crate::entity::{AbilityRef, Contacts, PartRef, Toucher};
use crate::math::Vec2;
use crate::trace::Event;

// UpdatePairs 58D708. Existing broad-phase contacts provisionally use the same order.
fn enter_key(owner: Option<&Place>, target: Place) -> (usize, usize) {
    owner.map_or((usize::MAX, usize::MAX), |p| {
        (p.index.min(target.index), p.index.max(target.index))
    })
}

impl BattleController {
    pub(crate) fn aura_colliders(&mut self, id: InstanceId, range: &RangeRef, on: bool) {
        self.places.aura(id, self.ranges.get(range).path(), on);
    }

    /// AuraAbility.DoAttach 3070028, before anything that the attachment brings.
    pub(crate) fn watch_range(&mut self, a: &AbilityRef, id: InstanceId, range: &RangeRef) {
        self.unwatch_range(a);
        let index = self.unit(id).aura_attachments;
        self.unit_mut(id).aura_attachments += 1;
        let owner = Toucher::Aura(a.clone(), range.clone());
        self.contacts.push(Contacts::new(owner, index));
    }
    pub(crate) fn unwatch_range(&mut self, a: &AbilityRef) {
        let own = |c: &Contacts| matches!(&c.owner, Toucher::Aura(own, _) if own == a);
        if let Some(i) = self.contacts.iter().position(own) {
            self.clear_contacts(i);
            if let (Toucher::Aura(_, range), Some(id)) = (
                self.contacts.remove(i).owner,
                self.ability(a).owner.lock(self),
            ) {
                self.aura_colliders(id, &range, false);
            }
        }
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
            rows.push(Event::AuraEnd {
                uid: self.instance_uid(id),
                class: ability.name.into(),
                index: watch.index,
                targets: watch.inside.iter().map(|(&uid, &n)| (uid, n)).collect(),
            });
        }
        rows
    }

    pub(crate) fn aura_units(&self) -> Vec<InstanceId> {
        self.tables().all().to_vec()
    }
    fn touching(&self, owner: &Toucher, target: InstanceId) -> Vec<usize> {
        match owner {
            Toucher::Aura(a, range) => {
                let Some(owner) = self.ability(a).owner.lock(self) else {
                    return vec![];
                };
                if !self.unit_object_active(owner) {
                    return vec![];
                }
                let (origin, point) = (self.ability_position(owner), self.ability_position(target));
                let range = self.ranges.get(range);
                let local = turned_up(
                    (point.0 - origin.0, point.1 - origin.1),
                    self.range_direction(range),
                );
                let radius = self.unit(target).body_radius();
                range
                    .shapes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| s.touches(local, radius).then_some(i))
                    .collect()
            }
            Toucher::Part(me) => self
                .part_colliders(*me)
                .iter()
                .enumerate()
                .filter_map(|(i, shape)| {
                    self.shot_touches(me.projectile, shape, target).then_some(i)
                })
                .collect(),
        }
    }
    fn deliver_contact(&mut self, owner: &Toucher, id: InstanceId, entered: bool) {
        if self.watch(owner).is_none() {
            return;
        }
        match owner {
            Toucher::Aura(a, _) => {
                if self.meets(a, id, entered) {
                    self.handle_contact(owner, id, entered, |b, id| b.contact(a, id, entered));
                }
            }
            Toucher::Part(me) if entered => self.touch_part(*me, Touch::Enter(id)),
            Toucher::Part(me) => self.touch_part(*me, Touch::Exit(id)),
        }
    }
    fn watch(&mut self, owner: &Toucher) -> Option<&mut Contacts> {
        self.contacts.iter_mut().find(|c| &c.owner == owner)
    }
    /// `owner class index` of a row.
    fn contact_name(&self, owner: &Toucher) -> (u32, String) {
        match owner {
            Toucher::Aura(a, _) => {
                let own = self.ability(a);
                (own.owner.cached_uid(), own.name.into())
            }
            Toucher::Part(me) => {
                let name = self.shot(me.projectile).data.parts[me.index].0;
                (self.instance_uid(me.projectile), name.into())
            }
        }
    }
    /// OnTargetEnter 3072430, 307330C and OnTargetExit 30724D4, 30733B0. Only the first pair and the last are `real`.
    pub(crate) fn handle_contact(
        &mut self,
        owner: &Toucher,
        id: InstanceId,
        entered: bool,
        real: impl FnOnce(&mut Self, InstanceId),
    ) {
        let target = self.instance_uid(id);
        let watch = self.watch(owner).expect("its colliders have met it");
        // DoMultiExit finds no entry (7DB5240).
        if !entered && !watch.inside.contains_key(&target) {
            return;
        }
        let index = watch.index;
        self.record_touch(owner, index, target, entered);
        self.trig_or_queue_fixed_entity_event(id, |b, id| {
            let watch = b.watch(owner).expect("nothing has run since");
            if watch.count(target, entered) {
                real(b, id);
            }
        });
    }
    pub(in crate::engine::battle) fn record_touch(
        &mut self,
        owner: &Toucher,
        index: u32,
        target: u32,
        entered: bool,
    ) {
        let (uid, class) = self.contact_name(owner);
        self.record(match entered {
            true => Event::Touch {
                uid,
                class,
                index,
                target,
            },
            false => Event::Untouch {
                uid,
                class,
                index,
                target,
            },
        });
    }
    /// Clear 30723AC, 3073264.
    fn clear_contacts(&mut self, i: usize) {
        let watch = &mut self.contacts[i];
        if std::mem::take(&mut watch.inside).is_empty() {
            return;
        }
        let (owner, index) = (watch.owner.clone(), watch.index);
        let (uid, class) = self.contact_name(&owner);
        self.record(Event::TouchClear { uid, class, index });
    }
    /// AuraHitBehaviour.OnProjectileStop 2E995A8.
    pub(crate) fn clear_part(&mut self, me: PartRef) {
        let own = Toucher::Part(me);
        if let Some(i) = self.contacts.iter().position(|c| c.owner == own) {
            self.clear_contacts(i);
        }
    }
    /// Behaviour.Stop 29EE8F8 of a part that has met the border.
    pub(crate) fn stop_at_border(&mut self, me: PartRef) {
        if !self.shot(me.projectile).stopped {
            self.record_touch(&Toucher::Part(me), me.index as u32, 0, true);
        }
        self.stop_shot(me.projectile);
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
        // Physics2D.Simulate (26D9650) snapshots every pair before the first callback.
        enum Delivery {
            Enter,
            Exit(usize, ObjectPtr),
            Stay(PartRef, ObjectPtr),
            Border(PartRef),
        }
        let mut events = Vec::new();
        let mut enters = Vec::new();
        let mut units: Vec<_> = self.units().map(|(id, _)| id).collect();
        units.sort_by_key(|&id| self.instance_uid(id));
        let units: Vec<_> = units
            .into_iter()
            .map(|id| ObjectPtr::new(self, id))
            .collect();
        let owners: Vec<_> = self.contacts.iter().map(|c| c.owner.clone()).collect();
        for (index, owner) in owners.iter().enumerate() {
            let places = match owner {
                Toucher::Aura(a, range) => {
                    let Some(id) = self.ability(a).owner.lock(self) else {
                        continue;
                    };
                    self.places.colliders(id, self.ranges.get(range).path())
                }
                Toucher::Part(me) => {
                    if self.instance_uid(me.projectile) == 0 || !self.borned(me.projectile) {
                        continue;
                    }
                    let node = self.shot(me.projectile).data.shape_nodes[me.index];
                    if self.meet_border(*me) {
                        events.push(Delivery::Border(*me));
                    }
                    self.places.part(me.projectile, node)
                }
            };
            // A unit that is gone takes its colliders with it, and nobody hears of that.
            let Some(c) = self.watch(owner) else { continue };
            c.pairs
                .retain(|uid, _| units.binary_search_by_key(uid, |p| p.cached_uid()).is_ok());
            for &ptr in &units {
                let Some(id) = ptr.lock(self) else { continue };
                let root = self.places.root(id);
                let hits = root.map_or_else(Vec::new, |_| self.touching(owner, id));
                let watch = self.watch(owner).unwrap();
                let uid = ptr.cached_uid();
                let old = watch.pairs.remove(&uid).unwrap_or_default();
                let count = hits.len();
                for &i in hits
                    .iter()
                    .filter(|i| !old.contains(i))
                    .take(count.saturating_sub(old.len()))
                {
                    enters.push((enter_key(places.get(i), root.unwrap()), index, ptr));
                    events.push(Delivery::Enter);
                }
                for _ in count..old.len() {
                    events.push(Delivery::Exit(index, ptr));
                }
                if let Toucher::Part(me) = owner {
                    if !old.is_empty() && count > 0 {
                        events.push(Delivery::Stay(*me, ptr));
                    }
                }
                if count > 0 {
                    watch.pairs.insert(uid, hits);
                }
            }
        }
        enters.sort_by_key(|e| e.0);
        let mut enters = enters.into_iter();
        for event in events {
            let (index, ptr, entered) = match event {
                Delivery::Enter => {
                    let (_, i, p) = enters.next().unwrap();
                    (i, p, true)
                }
                Delivery::Exit(i, p) => (i, p, false),
                Delivery::Stay(me, p) => {
                    if let (Some(id), Some(_)) = (p.lock(self), self.watch(&Toucher::Part(me))) {
                        self.touch_part(me, Touch::Stay(id));
                    }
                    continue;
                }
                Delivery::Border(me) => {
                    if self.watch(&Toucher::Part(me)).is_some() {
                        self.touch_part(me, Touch::Border);
                    }
                    continue;
                }
            };
            if let Some(id) = ptr.lock(self) {
                self.deliver_contact(&owners[index], id, entered);
            }
        }
    }
    /// DeathArea 27ECA30: a box of thickness 1 along each edge of the map.
    fn meet_border(&mut self, me: PartRef) -> bool {
        let shot = self.shot(me.projectile);
        // ShouldCollide 58D16C: two static fixtures (ground and DeathArea) never meet.
        if !shot.data.has_body {
            return false;
        }
        let map = &self.game().expect("units exist only in a game").stage().map;
        let walls = map.border();
        let [x, y, _] = shot.position;
        let shapes = self.part_colliders(me);
        let out = shapes.iter().any(|shape| {
            let shape = shape.tilted(shot.tilt);
            let mut walls = walls.iter();
            walls.any(|&((a, b), (w, h))| {
                meets(&shape, shot.facing, (a - x, b - y), (w * 0.5, h * 0.5))
            })
        });
        self.watch(&Toucher::Part(me))
            .is_some_and(|watch| !std::mem::replace(&mut watch.border, out) && out)
    }
    /// 2B6E89C: notify global listeners before switching the collider off. Re-entry is next step.
    pub(crate) fn rejoin_auras(&mut self, id: InstanceId) {
        self.emit(BattleEvent::RallypointReborn, id, Arg::Nothing);
        if self.is_enemy(id) {
            self.places.reactivate_root(id);
        }
        let owners: Vec<_> = self.contacts.iter().map(|c| c.owner.clone()).collect();
        for owner in owners {
            let own = matches!(&owner, Toucher::Aura(a, _) if self.ability(a).owner.lock(self) == Some(id));
            if !own {
                let uid = self.instance_uid(id);
                let old = self
                    .watch(&owner)
                    .and_then(|watch| watch.pairs.remove(&uid));
                for _ in old.unwrap_or_default() {
                    self.deliver_contact(&owner, id, false);
                }
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::battle::buff_tests::run_for;
    use crate::engine::battle::talent_tests::neighbours;
    use crate::engine::{Fp, PlayerSide, Reason};

    /// Croissant and Rangers, who stands in her aura, with that and its index.
    fn scene() -> (BattleController, [InstanceId; 2], AbilityRef, RangeRef, u32) {
        let (b, owner, other) = neighbours();
        let own = b.contacts.iter().find_map(|watch| match &watch.owner {
            Toucher::Aura(a, range) if b.ability_owner(a) == owner => {
                Some((a.clone(), range.clone(), watch.index))
            }
            _ => None,
        });
        let (a, range, index) = own.unwrap();
        (b, [owner, other], a, range, index)
    }

    /// The rows of contacts and buffs that `act` writes about the unit `uid`.
    fn told(
        b: &mut BattleController,
        uid: u32,
        act: impl FnOnce(&mut BattleController),
    ) -> Vec<&'static str> {
        let from = b.trace().unwrap().len();
        act(b);
        let rows = b.trace().unwrap()[from..].iter();
        let rows = rows.filter_map(|r| match r.event {
            Event::Touch { target, .. } if target == uid => Some("touch"),
            Event::Untouch { target, .. } if target == uid => Some("untouch"),
            Event::TouchClear { .. } => Some("clear"),
            Event::BuffNew { uid: own, .. } if own == uid => Some("new"),
            Event::BuffOff { uid: own, .. } if own == uid => Some("off"),
            _ => None,
        });
        rows.collect()
    }

    /// What the table of the aura has of the unit `uid`.
    fn held(b: &BattleController, owner: InstanceId, uid: u32) -> Option<u32> {
        b.aura_rows(owner).into_iter().find_map(|row| match row {
            Event::AuraEnd { targets, .. } => {
                let own = targets.into_iter().find(|&(target, _)| target == uid);
                own.map(|(_, pairs)| pairs)
            }
            _ => None,
        })
    }

    #[test]
    fn aura_end_uses_attachment_order_and_cached_sorted_ids() {
        let (mut b, [owner, other], a, range, index) = scene();
        b.unwatch_range(&a);
        b.watch_range(&a, owner, &range);
        assert!(b.aura_rows(owner).is_empty());
        let stale = b.allocate(PlayerSide::Default, None, "BObject");
        let last = b.instance_uid(stale);
        b.recycle(stale);
        let first = b.instance_uid(other);
        b.contacts.last_mut().unwrap().inside = [(last, 2), (first, 1)].into();
        assert_eq!(
            b.aura_rows(owner),
            [Event::AuraEnd {
                uid: b.instance_uid(owner),
                class: b.ability(&a).name.into(),
                index: index + 1,
                targets: vec![(first, 1), (last, 2)],
            }]
        );
    }

    /// Unity calls back for each pair of colliders (3071648, 3071944), and the handler acts on the first enter and the
    /// last exit of a target (7DB5018, 7DB51BC).
    #[test]
    fn two_colliders_of_one_target_have_two_rows_and_act_once() {
        let (mut b, [owner, other], _, range, _) = scene();
        let uid = b.instance_uid(other);
        let one = b.ranges.get(&range).shapes.clone();
        let two = [&one[..], &one[..]].concat();
        assert_eq!(held(&b, owner, uid), Some(1));
        let mut meet = |shapes: &[Shape]| {
            b.ranges.get_mut(&range).shapes = shapes.to_vec();
            let rows = told(&mut b, uid, BattleController::enter_contacts);
            (rows, held(&b, owner, uid))
        };
        assert_eq!(meet(&two), (vec!["touch"], Some(2)));
        assert_eq!(meet(&[]), (vec!["untouch", "untouch", "off"], None));
        assert_eq!(meet(&two), (vec!["touch", "new", "touch"], Some(2)));
        assert_eq!(meet(&one), (vec!["untouch"], Some(1)));
        assert_eq!(meet(&[]), (vec!["untouch", "off"], None));
    }

    /// 3071944 takes no exit of anybody dead, whose entry so outlives even its object, until the clear.
    #[test]
    fn a_dead_target_stays_in_the_table_until_the_clear() {
        let (mut b, [owner, other], a, _, _) = scene();
        let uid = b.instance_uid(other);
        b.unit_mut(other).hp = Fp::from(0);
        let rows = told(&mut b, uid, |b| {
            b.finish_me(other, Reason::HpZero);
            run_for(b, 100);
        });
        assert_ne!(b.instance_uid(other), uid);
        assert!(!rows.contains(&"untouch"), "{rows:?}");
        assert_eq!(held(&b, owner, uid), Some(1));
        assert_eq!(told(&mut b, uid, |b| b.detach_ability(&a)), ["clear"]);
        assert!(b.aura_rows(owner).is_empty());
    }

    /// DoDetach 3070838 takes the buffs back before it clears the table (3070A70), and nobody exits. The Clear of an
    /// empty one has no row.
    #[test]
    fn a_detached_aura_is_cleared_after_its_buffs_are_gone() {
        let (mut b, [owner, other], a, _, index) = scene();
        let uid = b.instance_uid(other);
        let rows = told(&mut b, uid, |b| b.detach_ability(&a));
        assert_eq!(rows, ["off", "clear"]);
        let clear = Event::TouchClear {
            uid: b.instance_uid(owner),
            class: b.ability(&a).name.into(),
            index,
        };
        assert_eq!(b.trace().unwrap().last().unwrap().event, clear);
        // Attached anew, it has met nobody before the next step of the physics.
        b.attach_ability(&a, owner, false);
        assert_eq!(told(&mut b, uid, |b| b.detach_ability(&a)), [""; 0]);
    }

    /// The index counts the auras that the unit has had, so one that is attached again has another.
    #[test]
    fn an_aura_has_a_new_index_with_each_attachment() {
        let (mut b, [owner, other], a, _, index) = scene();
        b.detach_ability(&a);
        b.attach_ability(&a, owner, false);
        let from = b.trace().unwrap().len();
        b.enter_contacts();
        let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
        let rows = rows.filter(|e| matches!(e, Event::Touch { .. }));
        let touch = |target| Event::Touch {
            uid: b.instance_uid(owner),
            class: b.ability(&a).name.into(),
            index: index + 1,
            target: b.instance_uid(target),
        };
        // The two boxes of her cross meet on her own tile.
        assert_eq!(rows.collect::<Vec<_>>(), [owner, owner, other].map(touch));
    }
}
