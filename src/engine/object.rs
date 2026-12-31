use std::num::NonZeroU32;
mod tables;

use super::{BattleController, Enemy, Fp, UnitClass, UnitTweens};
use crate::entity::{
    BattleSide, Character, ELEMENTS, Kept, Motion, Obstacle, ObstacleKey, Projectile, Spare, Unit,
};
use crate::stage::GridPosition;
use crate::trace::Event;
use std::collections::BTreeMap;
use std::sync::Arc;
use tables::UnitTables;

/// Stable BObject handle independent of allocation UID, valid only in the issuing controller and its clones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstanceId(usize);

/// BObject.playerSide used by ObjectManager.OnFixedUpdate (RVA 0x29D62B0).
#[repr(i32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayerSide {
    Invalid = -1,
    #[default]
    Default = 0,
    SideA = 1,
    SideB = 2,
    SideC = 3,
    SideD = 4,
}

/// ObjectPtr (RVA 0x7F99164) is null or captures one allocation valid only in the issuing controller and its clones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectPtr(Option<(InstanceId, NonZeroU32)>);

impl ObjectPtr {
    pub(crate) const NULL: Self = Self(None);

    /// ObjectPtr.ctor (RVA 0x7F99164) stores a null pointer for UID 0.
    pub fn new(battle: &BattleController, id: InstanceId) -> Self {
        Self(NonZeroU32::new(battle.instance_uid(id)).map(|uid| (id, uid)))
    }

    /// ObjectPtr.isValid (RVA 0x7F98F4C) rejects null pointers and stale allocations.
    fn valid_allocation(self, battle: &BattleController) -> Option<(InstanceId, NonZeroU32)> {
        let (id, uid) = self.0?;
        let object = battle.object_manager.instances.get(id.0)?;
        (object.instance_uid == Some(uid.get())).then_some((id, uid))
    }

    /// ObjectPtr.Lock (RVA 0x7F99558) returns None for null or stale pointers.
    pub fn lock(self, battle: &BattleController) -> Option<InstanceId> {
        self.valid_allocation(battle).map(|(id, _)| id)
    }

    pub(crate) fn cached_uid(self) -> u32 {
        self.0.map_or(0, |(_, uid)| uid.get())
    }

    /// ObjectPtr.instanceUid (RVA 0x7F99594) returns 0 for null or stale pointers.
    pub fn instance_uid(self, battle: &BattleController) -> u32 {
        self.valid_allocation(battle)
            .map_or(0, |(_, uid)| uid.get())
    }
}

#[derive(Clone)]
enum Content {
    Preview(Box<super::scheduler::Preview>),
    /// The sides that whatever was there last has left (BObject.sideType), if there was anything.
    Plain(PlayerSide, Option<BattleSide>),
    Projectile(Box<Projectile>),
    Enemy(Enemy),
    Character(Character),
}

#[derive(Clone)]
struct BObject {
    class: &'static str,
    content: Content,
    // Only None is reusable: a counter wrap allocates Some(0).
    instance_uid: Option<u32>,
    borned: bool,
}

impl BObject {
    fn player_side(&self) -> PlayerSide {
        match &self.content {
            Content::Preview(_) => PlayerSide::Default,
            Content::Plain(s, _) => *s,
            Content::Projectile(p) => p.player,
            Content::Character(c) => c.unit.player_side,
            Content::Enemy(e) => e.unit.player_side,
        }
    }
    fn side(&self) -> Option<BattleSide> {
        match &self.content {
            Content::Preview(_) => None,
            Content::Plain(_, side) => *side,
            Content::Projectile(p) => Some(p.side),
            Content::Character(c) => Some(c.unit.side),
            Content::Enemy(e) => Some(e.unit.side),
        }
    }
    fn instance_uid(&self) -> u32 {
        self.instance_uid.unwrap_or(0)
    }
}

#[derive(Clone)]
pub(super) struct ObjectManager {
    global_counter: u32,
    instances: Vec<BObject>,
    objects: Vec<InstanceId>,
    /// ObjectManager.projectiles is an UnorderedArray, unlike the update queue.
    pub(super) projectiles: Vec<InstanceId>,
    cached_list: Vec<InstanceId>,
    /// BattleController.m_physicObjects (+D0): the enemies in UNBALANCE, in the order in which they
    /// entered it (2B97920, 2B97D24). Nothing else registers.
    pub(super) physic_objects: Vec<InstanceId>,
    tables: UnitTables,
    /// Bodies exist at ON_BORN (27BFE2C), before RegisterUnit (2BCFA7C), even for loading presets.
    unit_bodies: Vec<InstanceId>,
    /// Legacy Animation components waiting for their first sample, not a Spine update.
    automatic: Vec<ObjectPtr>,
    /// Those that were recycled in this frame. Native goes on reading such an object through its plain
    /// references, so each keeps what it was until the frame is over.
    recycled: Vec<InstanceId>,
    /// The projectiles that have ended, by key; the last one goes first.
    spares: BTreeMap<Arc<str>, Vec<Spare>>,
}

impl BattleController {
    /// The movement of Physics2D.Simulate (0x26D9650), of each allocation once, whether it is
    /// registered and updated or not.
    pub(super) fn simulate_bodies(
        &mut self,
        others: &[Obstacle],
        dt: f32,
    ) -> Vec<(InstanceId, ObstacleKey)> {
        let (stage, objects, places) = self.physics_world();
        let map = &stage.map;
        let anchor = map.anchor();
        let mut moving = Vec::new();
        for (index, object) in objects.instances.iter_mut().enumerate() {
            let uid = object.instance_uid();
            if let Content::Enemy(enemy) = &mut object.content {
                let direction = enemy.unit.direction;
                if let Some(body) = enemy.physics_motion(uid, anchor) {
                    moving.push(((InstanceId(index), *body.position, direction), body));
                }
            }
        }
        moving.sort_by_key(|(_, m)| m.uid);
        Motion::step(&mut moving, (map, others), dt);
        let mut begun = Vec::new();
        for ((id, before, direction), m) in moving {
            places.write_back(id, before, *m.position, direction);
            m.position.0 -= anchor.0;
            m.position.1 -= anchor.1;
            begun.extend(m.contacts.begun().into_iter().map(|other| (id, other)));
        }
        begun
    }
}

impl ObjectManager {
    /// ObjectManager.ctor (RVA 0x29D5E18).
    pub(super) fn new(global_counter: u32) -> Self {
        Self {
            global_counter,
            instances: Vec::new(),
            objects: Vec::new(),
            projectiles: Vec::new(),
            cached_list: Vec::new(),
            physic_objects: Vec::new(),
            tables: UnitTables::default(),
            unit_bodies: Vec::new(),
            automatic: Vec::new(),
            recycled: Vec::new(),
            spares: BTreeMap::new(),
        }
    }
}

impl BattleController {
    /// BObject.s_globalCounter last written by OnAllocate (RVA 0x273C228).
    pub fn global_counter(&self) -> u32 {
        self.object_manager.global_counter
    }

    /// BObject.OnAllocate (RVA 0x273C1C8) and Reset (RVA 0x273BDD8).
    pub fn allocate(
        &mut self,
        player_side: PlayerSide,
        reuse: Option<InstanceId>,
        class: &'static str,
    ) -> InstanceId {
        let manager = &mut self.object_manager;
        if let Some(id) = reuse {
            assert!(
                manager.instances[id.0].instance_uid.is_none(),
                "reuse must be None or a recycled instance, got allocated {id:?}"
            );
        }

        manager.global_counter = manager.global_counter.wrapping_add(1);
        let object = BObject {
            class,
            content: Content::Plain(player_side, None),
            instance_uid: Some(manager.global_counter),
            borned: false,
        };
        let id = match reuse {
            Some(id) => {
                manager.instances[id.0] = object;
                id
            }
            None => {
                let id = InstanceId(manager.instances.len());
                manager.instances.push(object);
                id
            }
        };
        self.register_b_object(id);
        id
    }

    /// BattleController.RegisterBObject (RVA 0x26D9EA0) → ObjectManager.Register (RVA 0x29D5F58) →
    /// PriorityQueue.Add (RVA 0x800DCF0). NONE skips registration, not allocation (26D9F20).
    pub fn register_b_object(&mut self, id: InstanceId) {
        if self.in_none_state() {
            return;
        }
        let uid = self.instance_uid(id);
        if self.trace().is_some() {
            self.record(Event::Allocate {
                uid,
                class: self.object_manager.instances[id.0].class.into(),
            });
        }
        let objects = &self.object_manager.objects;
        let index = objects
            .iter()
            .position(|&other| self.instance_uid(other) >= uid)
            .unwrap_or(objects.len());
        self.object_manager.objects.insert(index, id);
        if self.is_projectile(id) {
            self.object_manager.projectiles.push(id);
        }
    }

    /// BattleController.UnregisterBObject (RVA 0x26D9F58) → ObjectManager.Unregister (RVA 0x29D6088).
    pub fn unregister_b_object(&mut self, id: InstanceId) {
        if self.in_none_state() {
            return;
        }
        let objects = &mut self.object_manager.objects;
        if let Some(index) = objects.iter().position(|&other| other == id) {
            objects.remove(index);
        }
        if self.is_projectile(id) {
            // 29D616C → 84E77D0 swaps the tail into this slot.
            let shots = &mut self.object_manager.projectiles;
            if let Some(i) = shots.iter().position(|&other| other == id) {
                shots.swap_remove(i);
            }
        }
    }

    /// BObject.Born (RVA 0x273BB64) completes only after OnBorn returns.
    pub fn born(&mut self, id: InstanceId, on_born: impl FnOnce(&mut Self, InstanceId)) {
        on_born(self, id);
        self.object_manager.instances[id.0].borned = true;
    }

    pub(super) fn reserve_units(&mut self, n: usize) {
        self.object_manager.instances.reserve(n);
    }

    pub(crate) fn is_character(&self, id: InstanceId) -> bool {
        self.object_manager
            .instances
            .get(id.0)
            .is_some_and(|o| o.instance_uid.is_some() && matches!(o.content, Content::Character(_)))
    }

    pub(super) fn new_unit(
        &self,
        id: InstanceId,
        class: Arc<dyn UnitClass>,
        panel: super::Panel,
        side: BattleSide,
        combat: crate::entity::Combat,
        kept: Kept,
    ) -> Unit {
        let player_side = self.object_manager.instances[id.0].player_side();
        let mut unit = Unit::new(class, panel, player_side, side, combat, kept);
        unit.set_fly_hit(false); // CharacterAnimator.OnReset 26A5B88.
        if unit.object == 0 {
            unit.object = self.instance_uid(id);
        }
        unit
    }
    /// The unit that `object` is now.
    pub(crate) fn unit_of(&self, object: u32) -> Option<InstanceId> {
        let manager = &self.object_manager;
        let mut ids = manager.objects.iter().copied();
        ids.find(|&id| {
            let own = match &manager.instances[id.0].content {
                Content::Preview(_) | Content::Plain(..) | Content::Projectile(_) => return false,
                Content::Enemy(enemy) => enemy.unit.object,
                Content::Character(character) => character.unit.object,
            };
            own == object && self.instance_uid(id) != 0
        })
    }

    pub(crate) fn enemy_mut(&mut self, id: InstanceId) -> &mut Enemy {
        let Content::Enemy(e) = &mut self.object_manager.instances[id.0].content else {
            unreachable!("expected enemy")
        };
        e
    }
    pub(crate) fn character_mut(&mut self, id: InstanceId) -> &mut Character {
        let Content::Character(c) = &mut self.object_manager.instances[id.0].content else {
            unreachable!("expected character")
        };
        c
    }
    pub(crate) fn unit_mut(&mut self, id: InstanceId) -> &mut Unit {
        self.any_unit_mut(id).expect("expected a unit")
    }
    /// [`Self::unit_mut`], unless `id` has none any more.
    pub(super) fn any_unit_mut(&mut self, id: InstanceId) -> Option<&mut Unit> {
        match &mut self.object_manager.instances[id.0].content {
            Content::Character(c) => Some(&mut c.unit),
            Content::Enemy(e) => Some(&mut e.unit),
            Content::Preview(_) | Content::Plain(..) | Content::Projectile(_) => None,
        }
    }
    pub(crate) fn character_and_tweens(
        &mut self,
        id: InstanceId,
    ) -> (&mut Character, UnitTweens<'_>) {
        let Content::Character(c) = &mut self.object_manager.instances[id.0].content else {
            unreachable!("expected character")
        };
        let table = &mut self.tweens;
        (c, UnitTweens { table, unit: id })
    }
    pub(super) fn unit_and_tweens(&mut self, id: InstanceId) -> (&mut Unit, UnitTweens<'_>) {
        let unit = match &mut self.object_manager.instances[id.0].content {
            Content::Character(c) => &mut c.unit,
            Content::Enemy(e) => &mut e.unit,
            Content::Preview(_) | Content::Plain(..) | Content::Projectile(_) => {
                unreachable!("expected unit")
            }
        };
        let table = &mut self.tweens;
        (unit, UnitTweens { table, unit: id })
    }
    pub(super) fn common_alive(&self, id: InstanceId) -> bool {
        self.alive_or_reborn(id) && self.unit(id).has_hp()
    }
    /// Entity.aliveOrDying 27AEF74, Character 2B5A4D8. An operator is dying only in the cooperate mode.
    pub(crate) fn alive_or_dying(&self, id: InstanceId) -> bool {
        self.alive(id)
    }
    /// Entity.aliveOrReborn 27AF010: whether the state machine of the unit `id` runs, whatever its HP. It
    /// stops as the unit leaves.
    pub(crate) fn alive_or_reborn(&self, id: InstanceId) -> bool {
        self.any_unit(id)
            .is_some_and(|unit| unit.machine.is_running())
    }
    pub(crate) fn is_enemy(&self, id: InstanceId) -> bool {
        matches!(
            self.object_manager.instances[id.0].content,
            Content::Enemy(_)
        )
    }
    pub(crate) fn enemy(&self, id: InstanceId) -> &Enemy {
        let Content::Enemy(e) = &self.object_manager.instances[id.0].content else {
            unreachable!("exit requires an enemy")
        };
        e
    }
    pub(crate) fn character(&self, id: InstanceId) -> &Character {
        let Content::Character(c) = &self.object_manager.instances[id.0].content else {
            unreachable!("using card owns a character")
        };
        c
    }
    pub(crate) fn unit(&self, id: InstanceId) -> &Unit {
        self.any_unit(id).expect("expected a unit")
    }
    /// The sides of a unit, which its object keeps when that is gone.
    pub(crate) fn sides(&self, ptr: ObjectPtr) -> Option<(PlayerSide, BattleSide)> {
        let object = &self.object_manager.instances[ptr.0?.0.0];
        Some((object.player_side(), object.side()?))
    }
    /// [`Self::unit`], unless `id` has none any more.
    pub(crate) fn any_unit(&self, id: InstanceId) -> Option<&Unit> {
        match &self.object_manager.instances[id.0].content {
            Content::Character(c) => Some(&c.unit),
            Content::Enemy(e) => Some(&e.unit),
            Content::Preview(_) | Content::Plain(..) | Content::Projectile(_) => None,
        }
    }
    /// Entity.rootTile (slot 52). That of an enemy is the one that it has come onto last (2B7A5E0): not always the
    /// one under it, and none off the map.
    pub(crate) fn root_tile(&self, id: InstanceId) -> Option<GridPosition> {
        if self.is_enemy(id) {
            self.enemy(id).registered
        } else {
            Some(self.character(id).tile)
        }
    }
    /// Entity.gridPosition: the cell under the unit, which can be off the map.
    pub(crate) fn grid(&self, id: InstanceId) -> GridPosition {
        if self.is_enemy(id) {
            let (x, y) = self.enemy(id).map_position();
            GridPosition::from_vector_position(x, y)
        } else {
            self.character(id).tile
        }
    }
    /// Entity.Init 27BCA6C from 27BD0B8 on, of the unit that has just been placed: only after its talents and
    /// before its birth it gets its HP, and then, each by itself, its elements (27BD0E8-194).
    pub(super) fn init(&mut self, id: InstanceId, dummy: bool) {
        self.set_up_searches(id);
        self.init_abilities(id, dummy);
        self.init_unit(id, dummy);
        let unit = self.unit_mut(id);
        unit.inited = true;
        if !dummy {
            if unit.clips.mesh().is_some_and(|m| m.automatic.is_some()) {
                self.object_manager.automatic.push(ObjectPtr::new(self, id));
            }
            self.object_manager.unit_bodies.push(id);
        }
        let (zero, hp) = (Fp::from(0), self.init_hp(id));
        let unit = self.unit_mut(id);
        unit.hp = hp;
        (unit.es, unit.minus_hp, unit.max_minus_hp_ratio) = (zero, zero, zero);
        // 27BD154 starts at NONE, whose value survives later changes to maxEp.
        self.unit_mut(id).ep.left[0] = self.max_ep(id);
        for element in ELEMENTS {
            let ep = self.max_ep(id);
            self.unit_mut(id).ep.set(element, ep);
        }
        if self.trace().is_none() {
            return;
        }
        self.record(Event::Init {
            uid: self.instance_uid(id),
            slots: Box::new(self.unit(id).attributes.raw),
        });
    }

    pub(super) fn place_character(&mut self, id: InstanceId, c: Character) {
        self.places.allocate(
            id,
            &c.unit.combat.tree,
            &c.unit.combat.modules,
            c.skill.as_ref().map(|s| &s.tree),
            false,
        );
        self.object_manager.instances[id.0].content = Content::Character(c);
    }
    pub(super) fn place_projectile(&mut self, id: InstanceId, shot: Projectile) {
        self.places.allocate(id, &shot.data.tree, &[], None, false);
        self.moved_colliders(id);
        // Allocation registered the object before it had its content (29D6074).
        if !self.in_none_state() {
            self.object_manager.projectiles.push(id);
        }
        self.object_manager.instances[id.0].content = Content::Projectile(Box::new(shot));
    }
    pub(crate) fn shot(&self, id: InstanceId) -> &Projectile {
        let Content::Projectile(p) = &self.object_manager.instances[id.0].content else {
            unreachable!("expected a projectile")
        };
        p
    }
    pub(crate) fn shot_mut(&mut self, id: InstanceId) -> &mut Projectile {
        let Content::Projectile(p) = &mut self.object_manager.instances[id.0].content else {
            unreachable!("expected a projectile")
        };
        p
    }
    pub(crate) fn is_projectile(&self, id: InstanceId) -> bool {
        let content = &self.object_manager.instances[id.0].content;
        matches!(content, Content::Projectile(_))
    }
    /// Physics visits the registered objects in UID order, not projectile enumeration order.
    pub(super) fn projectile_ids(&self) -> Vec<InstanceId> {
        let manager = &self.object_manager;
        let ids = manager.objects.iter().copied();
        ids.filter(|id| matches!(manager.instances[id.0].content, Content::Projectile(_)))
            .collect()
    }
    pub(super) fn take_spare(&mut self, key: &str) -> Option<Spare> {
        self.object_manager.spares.get_mut(key)?.pop()
    }
    pub(super) fn leave_spare(&mut self, key: Arc<str>, spare: Spare) {
        let spares = &mut self.object_manager.spares;
        spares.entry(key).or_default().push(spare);
    }
    pub(super) fn recycle_projectile(&mut self, id: InstanceId) {
        self.recycle_slot(id);
    }
    pub(super) fn place_preview(&mut self, id: InstanceId, preview: super::scheduler::Preview) {
        self.object_manager.instances[id.0].content = Content::Preview(Box::new(preview));
    }
    pub(super) fn route_preview(&self, id: InstanceId) -> &super::scheduler::Preview {
        let Content::Preview(p) = &self.object_manager.instances[id.0].content else {
            unreachable!("expected a route preview")
        };
        p
    }
    pub(super) fn preview_mut(&mut self, id: InstanceId) -> &mut super::scheduler::Preview {
        self.any_preview_mut(id).expect("expected a route preview")
    }
    pub(super) fn any_preview_mut(
        &mut self,
        id: InstanceId,
    ) -> Option<&mut super::scheduler::Preview> {
        match &mut self.object_manager.instances[id.0].content {
            Content::Preview(p) => Some(p),
            _ => None,
        }
    }
    pub(super) fn recycle_preview(&mut self, id: InstanceId) {
        self.recycle_slot(id);
    }
    pub(super) fn place_enemy(&mut self, id: InstanceId, enemy: Enemy) {
        self.places.allocate(
            id,
            &enemy.unit.combat.tree,
            &[],
            None,
            enemy.unit.class.only_unbalanced(),
        );
        self.object_manager.instances[id.0].content = Content::Enemy(enemy);
    }

    /// SetActive: after Disappear (2B9A9F4) or before a delayed entrance (2BA3294).
    pub(super) fn unit_object_active(&self, id: InstanceId) -> bool {
        !self.is_enemy(id) || !self.enemy(id).hidden
    }

    pub(super) fn active_unit_bodies(&self) -> impl Iterator<Item = InstanceId> + '_ {
        self.object_manager
            .unit_bodies
            .iter()
            .copied()
            .filter(|&id| self.unit_object_active(id))
    }

    /// Every registered unit in UID order, whatever its type and side.
    pub(super) fn units(&self) -> impl Iterator<Item = (InstanceId, &Unit)> + '_ {
        let manager = &self.object_manager;
        manager
            .objects
            .iter()
            .filter_map(|&id| match &manager.instances[id.0].content {
                Content::Preview(_) | Content::Plain(..) | Content::Projectile(_) => None,
                Content::Character(c) => Some((id, &c.unit)),
                Content::Enemy(e) => Some((id, &e.unit)),
            })
    }

    pub fn enemies(&self) -> impl Iterator<Item = (InstanceId, &Enemy)> + '_ {
        let manager = &self.object_manager;
        manager
            .objects
            .iter()
            .filter_map(|&id| match &manager.instances[id.0].content {
                Content::Preview(_)
                | Content::Plain(..)
                | Content::Projectile(_)
                | Content::Character(_) => None,
                Content::Enemy(enemy) => Some((id, enemy)),
            })
    }

    /// BObject.OnRecycle (RVA 0x273C25C) leaves the birth flag intact.
    ///
    /// # Panics
    ///
    /// Panics if `id` names an engine-owned unit.
    pub fn recycle(&mut self, id: InstanceId) {
        assert!(
            matches!(
                self.object_manager.instances[id.0].content,
                Content::Plain(..)
            ),
            "caller bug: recycle({id:?}) cannot recycle an engine-owned enemy or character"
        );
        self.recycle_slot(id);
    }

    pub(crate) fn common_recycle(&mut self, id: InstanceId) {
        // The FaceSwitcher.Reset 26A5BA8 of the next time.
        let (unit, mut tweens) = self.unit_and_tweens(id);
        unit.stop_turn(&mut tweens);
        self.unregister_unit(id);
        // 2BCFC8C → 2BCFD68: reset after unregister, before the pool can reuse the unit.
        if self.unit(id).holder_position.is_some() {
            self.set_graphic_holder_height(id, Fp::from(0), Fp::from(0));
        }
        // ClearOnRecycle 275A1D4. Those that still listen to the unit do so until the next time (27BF9A4).
        let uid = self.instance_uid(id);
        for (buff, derived) in self.unit(id).buffs.unmarked() {
            self.stranded_buffs.insert(buff, (uid, derived));
        }
        self.unit_mut(id).buffs.clear();
        self.object_manager.unit_bodies.retain(|&other| other != id);
        self.release_slot(id);
    }

    fn recycle_slot(&mut self, id: InstanceId) {
        let old = ObjectPtr::new(self, id);
        self.release_slot(id);
        self.recycle_colliders(id, old);
    }

    /// BObject.OnRecycle 273C25C.
    fn release_slot(&mut self, id: InstanceId) {
        self.unregister_b_object(id);
        self.object_manager.instances[id.0].instance_uid = None;
        self.object_manager.recycled.push(id);
    }

    /// Unity 4909F4 starts playback, but only the player loop (477A20 → 494E98/EC4) samples it.
    pub(super) fn sample_automatic_clips(&mut self) {
        let mut pending = std::mem::take(&mut self.object_manager.automatic);
        pending.retain(|ptr| {
            let Some(id) = ptr.lock(self) else {
                return false;
            };
            if !self.unit_object_active(id) {
                return true;
            }
            let unit = self.unit_mut(id);
            if let Some(clip) = unit.clips.mesh().and_then(|m| m.automatic.as_ref()) {
                clip.start(&mut unit.moved);
            }
            false
        });
        self.object_manager.automatic = pending;
    }

    /// Drops what was in the slots of this frame, unless they have been allocated again.
    pub(super) fn empty_slots(&mut self) {
        for id in std::mem::take(&mut self.object_manager.recycled) {
            let object = &mut self.object_manager.instances[id.0];
            if object.instance_uid.is_none() {
                object.content = Content::Plain(object.player_side(), object.side());
            }
        }
    }

    /// BObject.instanceUid as read by CompareTo (RVA 0x273B9A0).
    pub fn instance_uid(&self, id: InstanceId) -> u32 {
        self.object_manager.instances[id.0].instance_uid()
    }

    /// BObject.borned as set by Born (RVA 0x273BB64).
    pub fn borned(&self, id: InstanceId) -> bool {
        self.object_manager.instances[id.0].borned
    }

    /// The enemy `id` has entered UNBALANCE, or leaves it.
    pub(crate) fn register_physics(&mut self, id: InstanceId) {
        self.places.solid(id, true);
        self.object_manager.physic_objects.push(id);
    }
    pub(crate) fn unregister_physics(&mut self, id: InstanceId) {
        let registered = &mut self.object_manager.physic_objects;
        registered.retain(|&other| other != id);
    }

    /// Physics2D.Simulate and OnAfterPhysicSimulate (0x26D9628–0x26D9724).
    pub(super) fn simulate_physics(&mut self, dt: f32) {
        if self.game().is_none() {
            return;
        }
        let others = self.obstacles();
        self.prepare_colliders();
        let begun = self.simulate_bodies(&others, dt);
        // The contact callbacks come before Physics2D.Simulate returns.
        self.finish_contacts(dt);
        self.enter_collisions(begun);
        let mut index = 0;
        while let Some(&id) = self.object_manager.physic_objects.get(index) {
            // UnbalanceState.OnAfterPhysicSimulate 2B98950: SetPosition(mapPosition).
            self.set_position(id, self.enemy(id).map_position());
            index += 1;
        }
    }
    pub(super) fn late_tick(&mut self, id: InstanceId, dt: Fp) {
        if matches!(
            self.object_manager.instances[id.0].content,
            Content::Preview(_) | Content::Plain(..) | Content::Projectile(_)
        ) {
            return;
        }
        self.tick_animation_fp(id, dt);
        // 26A5CD4 skips block mode after OnFinish clears the cached character (26A5D7C).
        if self.is_character(id) {
            let flies =
                self.unfinished(id) && self.block_mode(id) == crate::stage::map::MotionMode::Fly;
            self.unit_mut(id).set_fly_hit(flies);
        }
    }
    pub(super) fn tick_content(&mut self, id: InstanceId, dt: Fp) {
        // One that was recycled since the snapshot is not asked for (29D64B0-650C): a unit finds that it is not
        // alive.
        match &self.object_manager.instances[id.0].content {
            Content::Preview(_) => self.tick_preview(id, dt),
            Content::Projectile(_) if self.instance_uid(id) != 0 => self.tick_shot(id, dt),
            Content::Plain(..) | Content::Projectile(_) => (),
            Content::Character(_) | Content::Enemy(_) => self.tick_unit(id, dt),
        }
    }

    /// ObjectManager.OnFixedUpdate (RVA 0x29D62B0) and OnLateFixedUpdate (RVA 0x29D6538).
    pub(super) fn dispatch_objects(&mut self, mut dispatch: impl FnMut(&mut Self, InstanceId)) {
        let manager = &mut self.object_manager;
        manager.cached_list.clear();
        for &id in &manager.objects {
            let object = &manager.instances[id.0];
            // BObject.validAndBorned (RVA 0x273B964) is checked only when building the snapshot.
            if object.borned
                && object.instance_uid() != 0
                && !self.inactive_players.contains(&object.player_side())
            {
                manager.cached_list.push(id);
            }
        }

        for index in 0..manager.cached_list.len() {
            let id = self.object_manager.cached_list[index];
            dispatch(self, id);
        }
    }
}
