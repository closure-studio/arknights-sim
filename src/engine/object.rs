use std::num::NonZeroU32;
mod projectile;

use super::context::Layer;
use super::{BattleController, BattleEvent, Enemy, Fp, Game, UnitTweens};
use crate::entity::{BattleSide, Character, Unit};
use crate::stage::map::TileMap;
use crate::stage::{GridPosition, Stage};
use crate::trace::Event;

/// Stable BObject handle independent of allocation UID, valid only in the issuing controller and its clones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstanceId(usize);

/// BObject.playerSide used by ObjectManager.OnFixedUpdate (RVA 0x29D62B0).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerSide {
    Invalid = -1,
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

    /// ObjectPtr.instanceUid (RVA 0x7F99594) returns 0 for null or stale pointers.
    pub fn instance_uid(self, battle: &BattleController) -> u32 {
        self.valid_allocation(battle)
            .map_or(0, |(_, uid)| uid.get())
    }
}

#[derive(Clone)]
enum Payload {
    Plain(PlayerSide),
    Projectile(projectile::Projectile),
    Enemy(Enemy),
    Character(Character),
}

#[derive(Clone)]
struct BObject {
    payload: Payload,
    // Only None is reusable: a counter wrap allocates Some(0).
    instance_uid: Option<u32>,
    borned: bool,
}

impl BObject {
    fn player_side(&self) -> PlayerSide {
        match &self.payload {
            Payload::Plain(s) => *s,
            Payload::Projectile(_) => PlayerSide::Default,
            Payload::Character(c) => c.unit.player_side,
            Payload::Enemy(e) => e.unit.player_side,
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
    cached_list: Vec<InstanceId>,
    /// BattleController.m_physicObjects (+D0): the enemies in UNBALANCE, in the order in which they
    /// entered it (2B97920, 2B97D24). Nothing else registers.
    pub(super) physic_objects: Vec<InstanceId>,
}

impl ObjectManager {
    /// The movement of Physics2D.Simulate (0x26D9650), of each allocation once, whether it is
    /// registered and updated or not.
    fn simulate(&mut self, map: &TileMap, dt: f32) {
        for object in &mut self.instances {
            if let Payload::Enemy(enemy) = &mut object.payload {
                enemy.simulate(map, dt);
            }
        }
    }

    /// ObjectManager.ctor (RVA 0x29D5E18).
    pub(super) fn new(global_counter: u32) -> Self {
        Self {
            global_counter,
            instances: Vec::new(),
            objects: Vec::new(),
            cached_list: Vec::new(),
            physic_objects: Vec::new(),
        }
    }
}

impl BattleController {
    /// BObject.s_globalCounter last written by OnAllocate (RVA 0x273C228).
    pub fn global_counter(&self) -> u32 {
        self.object_manager.global_counter
    }

    /// BObject.OnAllocate (RVA 0x273C1C8) and Reset (RVA 0x273BDD8).
    pub fn allocate(&mut self, player_side: PlayerSide, reuse: Option<InstanceId>) -> InstanceId {
        let manager = &mut self.object_manager;
        // shortcut: the caller selects reuse; stage-created objects never reuse a slot, upgrade when a consumer of object identity across reuse appears.
        if let Some(id) = reuse {
            assert!(
                manager.instances[id.0].instance_uid.is_none(),
                "reuse must be None or a recycled instance, got allocated {id:?}"
            );
        }

        manager.global_counter = manager.global_counter.wrapping_add(1);
        let object = BObject {
            payload: Payload::Plain(player_side),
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

    /// BattleController.RegisterBObject (RVA 0x26D9EA0) → ObjectManager.Register (RVA 0x29D5F58) → PriorityQueue.Add (RVA 0x800DCF0).
    pub fn register_b_object(&mut self, id: InstanceId) {
        // shortcut: always forward registry changes, restore the state gate with battle loading.
        let uid = self.instance_uid(id);
        let objects = &self.object_manager.objects;
        let index = objects
            .iter()
            .position(|&other| self.instance_uid(other) >= uid)
            .unwrap_or(objects.len());
        self.object_manager.objects.insert(index, id);
    }

    /// BattleController.UnregisterBObject (RVA 0x26D9F58) → ObjectManager.Unregister (RVA 0x29D6088).
    pub fn unregister_b_object(&mut self, id: InstanceId) {
        let objects = &mut self.object_manager.objects;
        if let Some(index) = objects.iter().position(|&other| other == id) {
            objects.remove(index);
        }
    }

    /// BObject.Born (RVA 0x273BB64) completes only after OnBorn returns.
    pub fn born(&mut self, id: InstanceId, on_born: impl FnOnce(&mut Self, InstanceId)) {
        on_born(self, id);
        self.object_manager.instances[id.0].borned = true;
    }

    pub(super) fn new_unit(
        &self,
        id: InstanceId,
        panel: super::Panel,
        side: BattleSide,
        combat: Option<crate::entity::Combat>,
    ) -> Unit {
        let player_side = self.object_manager.instances[id.0].player_side();
        Unit::new(panel, player_side, side, combat)
    }

    pub(super) fn enemy_mut(&mut self, id: InstanceId) -> &mut Enemy {
        let Payload::Enemy(e) = &mut self.object_manager.instances[id.0].payload else {
            unreachable!("expected enemy")
        };
        e
    }
    pub(super) fn stage_and_enemy(
        &mut self,
        id: InstanceId,
    ) -> (&Stage, &mut Enemy, UnitTweens<'_>) {
        let (stage, objects, table) = self
            .stage_objects_and_tweens()
            .expect("enemies exist only in a game");
        let Payload::Enemy(e) = &mut objects.instances[id.0].payload else {
            unreachable!("expected enemy")
        };
        (stage, e, UnitTweens { table, unit: id })
    }
    pub(super) fn character_mut(&mut self, id: InstanceId) -> &mut Character {
        let Payload::Character(c) = &mut self.object_manager.instances[id.0].payload else {
            unreachable!("expected character")
        };
        c
    }
    pub(super) fn unit_mut(&mut self, id: InstanceId) -> &mut Unit {
        self.any_unit_mut(id).expect("expected a unit")
    }
    /// [`Self::unit_mut`], unless `id` has none any more.
    pub(super) fn any_unit_mut(&mut self, id: InstanceId) -> Option<&mut Unit> {
        match &mut self.object_manager.instances[id.0].payload {
            Payload::Character(c) => Some(&mut c.unit),
            Payload::Enemy(e) => Some(&mut e.unit),
            Payload::Plain(_) | Payload::Projectile(_) => None,
        }
    }
    pub(super) fn character_and_tweens(
        &mut self,
        id: InstanceId,
    ) -> (&mut Character, UnitTweens<'_>) {
        let Payload::Character(c) = &mut self.object_manager.instances[id.0].payload else {
            unreachable!("expected character")
        };
        let table = &mut self.tweens;
        (c, UnitTweens { table, unit: id })
    }
    pub(super) fn unit_and_tweens(&mut self, id: InstanceId) -> (&mut Unit, UnitTweens<'_>) {
        let unit = match &mut self.object_manager.instances[id.0].payload {
            Payload::Character(c) => &mut c.unit,
            Payload::Enemy(e) => &mut e.unit,
            Payload::Plain(_) | Payload::Projectile(_) => unreachable!("expected unit"),
        };
        let table = &mut self.tweens;
        (unit, UnitTweens { table, unit: id })
    }
    /// Entity.alive 27AEE6C: what blocking (2B80204), effects and damage (27AA010) ask of a target.
    pub(crate) fn alive(&self, id: InstanceId) -> bool {
        self.unit(id).has_hp() && self.alive_or_reborn(id)
    }
    /// Entity.aliveOrDying 27AEF74, Character 2B5A4D8. An operator is dying only in the cooperate mode.
    pub(crate) fn alive_or_dying(&self, id: InstanceId) -> bool {
        self.alive(id)
    }
    /// Entity.aliveOrReborn 27AF010: whether the state machine of the unit `id` runs, whatever its HP. It
    /// stops as the unit leaves.
    pub(crate) fn alive_or_reborn(&self, id: InstanceId) -> bool {
        match &self.object_manager.instances[id.0].payload {
            Payload::Character(c) => !c.stopped,
            Payload::Enemy(e) => e.state().is_some(),
            Payload::Plain(_) | Payload::Projectile(_) => false,
        }
    }
    pub(crate) fn is_enemy(&self, id: InstanceId) -> bool {
        matches!(
            self.object_manager.instances[id.0].payload,
            Payload::Enemy(_)
        )
    }
    pub(crate) fn enemy(&self, id: InstanceId) -> &Enemy {
        let Payload::Enemy(e) = &self.object_manager.instances[id.0].payload else {
            unreachable!("exit requires an enemy")
        };
        e
    }
    pub(crate) fn character(&self, id: InstanceId) -> &Character {
        let Payload::Character(c) = &self.object_manager.instances[id.0].payload else {
            unreachable!("using card owns a character")
        };
        c
    }
    pub(crate) fn unit(&self, id: InstanceId) -> &Unit {
        self.any_unit(id).expect("expected a unit")
    }
    /// [`Self::unit`], unless `id` has none any more.
    pub(super) fn any_unit(&self, id: InstanceId) -> Option<&Unit> {
        match &self.object_manager.instances[id.0].payload {
            Payload::Character(c) => Some(&c.unit),
            Payload::Enemy(e) => Some(&e.unit),
            Payload::Plain(_) | Payload::Projectile(_) => None,
        }
    }
    /// Entity.rootTile: the tile under the unit.
    pub(super) fn root_tile(&self, id: InstanceId) -> GridPosition {
        if self.is_enemy(id) {
            let (x, y) = self.enemy(id).map_position();
            GridPosition::from_vector_position(x, y)
        } else {
            self.character(id).tile
        }
    }
    /// The rows of Entity.Init and Entity.OnBorn. Both show the panel without its buffs
    /// (Attributes.m_rawData), beside the HP that the unit has with them.
    pub(super) fn record_panels(&mut self, uid: u32, unit: &Unit, preset: Option<String>) {
        if self.trace().is_none() {
            return;
        }
        self.record(Event::Init {
            uid,
            slots: Box::new(unit.attributes.raw),
        });
        if let Some(character) = preset {
            self.record(Event::Preset { uid, character });
        }
        self.record(Event::Panel {
            uid,
            hp: unit.hp.raw_value(),
            slots: Box::new(unit.attributes.raw),
        });
    }

    pub(super) fn born_character(&mut self, id: InstanceId, c: Character) {
        self.born(id, |battle, id| {
            battle.object_manager.instances[id.0].payload = Payload::Character(c)
        });
    }
    pub(crate) fn born_enemy(&mut self, id: InstanceId, enemy: Enemy) {
        self.born(id, |battle, id| {
            let uid = battle.instance_uid(id);
            battle.record_panels(uid, &enemy.unit, None);
            let (x, y) = enemy.foot_offset();
            battle.record(Event::Foot {
                uid: battle.instance_uid(id),
                offset: (x.to_bits(), y.to_bits()),
            });
            battle.object_manager.instances[id.0].payload = Payload::Enemy(enemy);
        });
    }

    /// Every registered unit in UID order, whatever its type and side.
    pub(super) fn units(&self) -> impl Iterator<Item = (InstanceId, &Unit)> + '_ {
        let manager = &self.object_manager;
        manager
            .objects
            .iter()
            .filter_map(|&id| match &manager.instances[id.0].payload {
                Payload::Plain(_) | Payload::Projectile(_) => None,
                Payload::Character(c) => Some((id, &c.unit)),
                Payload::Enemy(e) => Some((id, &e.unit)),
            })
    }

    pub fn enemies(&self) -> impl Iterator<Item = (InstanceId, &Enemy)> + '_ {
        let manager = &self.object_manager;
        manager
            .objects
            .iter()
            .filter_map(|&id| match &manager.instances[id.0].payload {
                Payload::Plain(_) | Payload::Projectile(_) | Payload::Character(_) => None,
                Payload::Enemy(enemy) => Some((id, enemy)),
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
                self.object_manager.instances[id.0].payload,
                Payload::Plain(_)
            ),
            "caller bug: recycle({id:?}) cannot recycle an engine-owned enemy or character"
        );
        self.recycle_slot(id);
    }

    pub(super) fn recycle_unit(&mut self, id: InstanceId) {
        // FaceSwitcher.Reset 26A5BA8.
        let (unit, mut tweens) = self.unit_and_tweens(id);
        unit.stop_turn(&mut tweens);
        // Entity.OnReset 27BF9A4.
        unit.events.reset();
        let object = &self.object_manager.instances[id.0];
        let Payload::Enemy(enemy) = &object.payload else {
            self.record(Event::CharRecycle {
                uid: object.instance_uid(),
            });
            self.recycle_slot(id);
            return;
        };
        let uid = object.instance_uid();
        let template = enemy.template();
        self.recycle_slot(id);
        self.emit(BattleEvent::EnemyRecycled, id, Layer::default());
        let counts = Game::return_recycled(self, template);
        self.record(Event::Recycle { uid, counts });
    }

    fn recycle_slot(&mut self, id: InstanceId) {
        self.unregister_b_object(id);
        self.object_manager.instances[id.0].instance_uid = None;
        self.leave_slot(id);
    }

    /// Drops what was in the slot, unless it has been allocated again.
    pub(super) fn empty_slot(&mut self, id: InstanceId) {
        let object = &mut self.object_manager.instances[id.0];
        if object.instance_uid.is_none() {
            object.payload = Payload::Plain(object.player_side());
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

    /// Physics2D.Simulate and OnAfterPhysicSimulate (0x26D9628–0x26D9724).
    pub(super) fn simulate_physics(&mut self, dt: f32) {
        let Some((stage, objects, _)) = self.stage_objects_and_tweens() else {
            return;
        };
        objects.simulate(&stage.map, dt);
        // The contact callbacks come before Physics2D.Simulate returns.
        self.enter_auras();
        let mut index = 0;
        while let Some(&id) = self.object_manager.physic_objects.get(index) {
            let (stage, enemy, _) = self.stage_and_enemy(id);
            enemy.after_simulate(&stage.map);
            index += 1;
        }
    }
    pub(super) fn late_tick(&mut self, id: InstanceId, dt: f32) {
        if matches!(
            self.object_manager.instances[id.0].payload,
            Payload::Plain(_) | Payload::Projectile(_)
        ) {
            return;
        }
        let unit = self.unit_mut(id);
        if !unit.playing.as_mut().is_some_and(|clip| clip.step(dt)) {
            return;
        }
        // Emit calls every listener once (9A2D70C), also one whose cast is gone.
        for index in 0..self.unit(id).abilities.len() {
            let ability = &mut self.unit_mut(id).abilities[index];
            if std::mem::take(&mut ability.listening) {
                self.record(Event::AnimEvent {
                    uid: self.instance_uid(id),
                });
            }
        }
    }
    pub(super) fn tick_payload(&mut self, id: InstanceId, dt: Fp) {
        match &self.object_manager.instances[id.0].payload {
            Payload::Plain(_) => (),
            Payload::Projectile(p) => self.fly(id, p.clone(), dt),
            Payload::Character(_) => self.tick_character(id, dt),
            Payload::Enemy(_) => self.tick_enemy(id, dt),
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
