//! Contacts are dispatched inside the physics step, before AfterSimulate writes the rounded position.
use super::super::places::{Change, Message};
use crate::engine::projectile::Touch;
use crate::engine::{BattleController, InstanceId, ObjectPtr, RangeRef, Shape};
use crate::entity::{AbilityRef, Contacts, PartPath, PartRef, Toucher};
use crate::math::Vec2;
use crate::trace::Event;

impl BattleController {
    pub(crate) fn aura_colliders(
        &mut self,
        id: InstanceId,
        range: &RangeRef,
        on: bool,
        collect: bool,
    ) {
        self.set_aura_colliders(id, self.ranges.get(range).path(), on, collect);
        if on && !collect {
            self.activate_range(id, self.ranges.get(range));
        }
    }
    pub(crate) fn set_aura_colliders(
        &mut self,
        id: InstanceId,
        path: PartPath,
        on: bool,
        collect: bool,
    ) {
        self.places.aura(id, path, on, collect);
        self.dispatch_contacts();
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
                self.aura_colliders(id, &range, false, false);
            }
        }
    }
    /// The colliders of a part meet others until its projectile goes.
    pub(crate) fn watch_part(&mut self, me: PartRef, range: Option<RangeRef>) {
        let mut watch = Contacts::new(Toucher::Part(me), me.index as u32);
        watch.part_range = range;
        self.contacts.push(watch);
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
    pub(in crate::engine::battle) fn part_colliders(&self, me: PartRef) -> Vec<Shape> {
        let class = self.shot(me.projectile).parts[me.index].class.clone();
        class.colliders(self, me)
    }
    #[cfg(test)]
    pub(in crate::engine) fn enter_contacts(&mut self) {
        self.prepare_colliders();
        self.finish_contacts(0.);
    }
    pub(in crate::engine) fn finish_contacts(&mut self, dt: f32) {
        // Physics2D.Simulate (26D9650) snapshots every pair before the first callback.
        self.finish_colliders(dt);
        self.dispatch_contacts();
    }
    pub(in crate::engine::battle) fn dispatch_contacts(&mut self) {
        let messages = self.contact_messages();
        self.deliver_messages(messages, None);
    }
    pub(in crate::engine::battle) fn deliver_messages(
        &mut self,
        messages: Vec<Message>,
        retiring: Option<(ObjectPtr, InstanceId)>,
    ) {
        for (owner, serial, target, change) in messages {
            let Some(target) = target else {
                let Toucher::Part(me) = owner else { continue };
                if self.instance_uid(me.projectile) == serial && self.watch(&owner).is_some() {
                    self.touch_part(me, Touch::Border);
                }
                continue;
            };
            // 2EAC9C0: GetComponent still sees the retiring entity, though its pointer cannot lock.
            let Some(id) = target.lock(self).or_else(|| {
                let (old, id) = retiring?;
                (change == Change::Exit && old == target && self.instance_uid(id) == 0)
                    .then_some(id)
            }) else {
                continue;
            };
            // An earlier callback can detach the aura or recycle the projectile's slot.
            let Some(watch) = self.watch(&owner) else {
                continue;
            };
            match &owner {
                Toucher::Aura(a, _) => {
                    let entered = change == Change::Enter;
                    if watch.index == serial && self.meets(a, id, entered) {
                        self.handle_contact(&owner, id, entered, |b, id| b.contact(a, id, entered));
                    }
                }
                Toucher::Part(me) => {
                    if self.instance_uid(me.projectile) == serial {
                        let touch = match change {
                            Change::Enter => Touch::Enter(id),
                            Change::Stay => Touch::Stay(id),
                            Change::Exit => Touch::Exit(id),
                        };
                        self.touch_part(*me, touch);
                    }
                }
            }
        }
    }
    /// 2B6E8C0/2B8A050: retire root contacts now; re-entry is next step.
    pub(in crate::engine::battle) fn rejoin_auras(&mut self, id: InstanceId) {
        self.places.reactivate_root(id);
        self.dispatch_contacts();
    }
}

impl Shape {
    /// Whether a collider, turned with its body by this angle, overlaps the box around `at` with half of its size.
    pub(in crate::engine::battle) fn meets_box(
        &self,
        (cos, sin): Vec2,
        (x, y): Vec2,
        (wide, high): Vec2,
    ) -> bool {
        // Its centre as the body sees it.
        let (x, y) = (x * cos + y * sin, y * cos - x * sin);
        match *self {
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
    fn aura_contacts_use_the_trap_root_layer_not_its_side() {
        use crate::engine::battle::{
            ability_tests::input,
            side_tests::{DATA, start},
        };
        use crate::entity::BattleSide;
        use crate::stage::Run;

        let (data, prefabs) = &*DATA;
        for (stage, col, alias, layer, pairs) in [
            ("main_05-08", 8, "trap_007_ballis#1", 9, None),
            ("act17side_04", 7, "trap_061_creep#1", 10, Some(1)),
        ] {
            let mut input = input(&[("char_103_angel", 30, (3, col), 2)]);
            input.squad[0].phase = 2;
            input.squad[0].card = 100;
            input.operations[0].card = 100;
            let mut run = Run::load(data, stage, prefabs, &input).unwrap();
            run.initial = run.cap;
            let mut b = start(run);
            run_for(&mut b, 35);
            let owner = b.operators().next().unwrap().0;
            let trap = b.predefined_character(alias).unwrap();
            assert!(b.alive(trap) && b.places.root(trap).is_some());
            assert_eq!(b.unit(trap).side, BattleSide::Enemy);
            assert_eq!(b.unit(trap).root_layer, layer);
            assert_eq!(held(&b, owner, b.instance_uid(owner)), Some(1));
            assert_eq!(held(&b, owner, b.instance_uid(trap)), pairs, "{alias}");
        }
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

    #[test]
    fn rebuilding_the_same_aura_tiles_retires_old_pairs_after_physics() {
        let (mut b, [owner, other], _, range, _) = scene();
        let uid = b.instance_uid(other);
        let tile = b.grid(other);
        b.replace_range_tiles(&range, owner, vec![tile]);
        run_for(&mut b, 1);
        assert_eq!(held(&b, owner, uid), Some(2));
        b.replace_range_tiles(&range, owner, vec![tile]);
        use crate::engine::{Phase, TickEvent};
        let mut fork = b.clone();
        for branch in [&mut b, &mut fork] {
            let events = told(branch, uid, |b| {
                b.on_tick(|b, event| {
                    if event == TickEvent::Phase(Phase::CoroutineSimulateTick) {
                        assert_eq!(held(b, owner, uid), Some(3));
                    }
                });
            });
            assert_eq!(events, ["touch", "untouch"]);
            assert_eq!(held(branch, owner, uid), Some(2));
            assert!(told(branch, uid, |b| run_for(b, 1)).is_empty());
        }
        assert_eq!(
            told(&mut b, uid, |b| b.destroy_pending(&range, true)),
            ["untouch"]
        );
        assert_eq!(held(&b, owner, uid), Some(1));
        assert_eq!(held(&fork, owner, uid), Some(2));
    }

    #[test]
    fn destroying_loaded_boxes_on_a_range_change_does_not_send_exit() {
        let (mut b, [owner, other], _, range, _) = scene();
        let uid = b.instance_uid(other);
        assert_eq!(held(&b, owner, uid), Some(1));
        let options = crate::engine::RangeOptions {
            id: Some("1-1".into()),
            radius: -1.,
        };
        let rows = told(&mut b, uid, |b| b.update_range_options(&range, &options));
        assert_eq!(b.ranges.get(&range).shapes.len(), 1);
        assert!(rows.is_empty());
        assert_eq!(held(&b, owner, uid), Some(1));
    }

    #[test]
    fn finish_sees_no_abilities_and_the_mode_does_not_detach_twice() {
        use crate::engine::{Listener, UnitEvent};
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let (mut b, [owner, _], a, ..) = scene();
        let i = (0..b.unit(owner).talents.len())
            .find(|&i| b.talent_ability(owner, i).as_ref() == Some(&a))
            .unwrap();
        assert!(b.unit(owner).talents[i].spec.mode.is_some());
        assert!(b.ability(&a).attached);
        let heard = Arc::new(AtomicBool::new(false));
        let mark = heard.clone();
        let listener: Listener = Arc::new(move |b, _| {
            assert!(b.unit(owner).attached.is_empty());
            assert!(!b.ability(&a).attached);
            mark.store(true, Ordering::Relaxed);
        });
        b.unit_mut(owner)
            .events
            .listen(UnitEvent::Finish, true, &listener);
        b.suicide(owner, false, true);
        assert!(heard.load(Ordering::Relaxed));
        // BasicTalent.Detach would have cleared its owner flag.
        assert!(b.unit(owner).talents[i].owner);
    }

    #[test]
    fn changing_boxes_with_the_same_count_exits_and_enters() {
        let (mut b, [owner, other], _, range, _) = scene();
        let uid = b.instance_uid(other);
        assert_eq!(held(&b, owner, uid), Some(1));
        b.ranges.get_mut(&range).shapes.swap(0, 1);
        let rows = told(&mut b, uid, BattleController::enter_contacts);
        assert_eq!(rows, ["untouch", "off", "touch", "new"]);
        assert_eq!(held(&b, owner, uid), Some(1));
    }

    #[test]
    fn reactivating_an_operator_retires_its_root_contacts_immediately() {
        let (mut b, [_, other], _, _, _) = scene();
        let uid = b.instance_uid(other);
        let before = b.places.root(other).unwrap();
        assert_eq!(
            told(&mut b, uid, |b| b.rejoin_auras(other)),
            ["untouch", "off"]
        );
        let after = b.places.root(other).unwrap();
        assert_eq!(before.index, after.index);
        assert_ne!(before, after);
        assert_eq!(
            told(&mut b, uid, BattleController::enter_contacts),
            ["touch", "new"]
        );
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
