//! What a card shares with its projectiles and auras, and the extra projectile that adds an area to it.
use super::class::Simple;
use crate::engine::heap::Handle;
use crate::engine::projectile::ProjectileClass;
use crate::engine::{BattleController, CardRef, Fp, InstanceId, ObjectPtr, RangeRow, Shape};
use crate::entity::{PartState, States};
use crate::stage::GridPosition;
use std::sync::Arc;

/// Thorn2TileDatas: the lines of passable tiles (2A7F458, 2A7F978) and the area around the extra projectile.
#[derive(Clone, Default)]
pub(crate) struct Tiles {
    pub lines: [Vec<GridPosition>; 2],
    /// currentExtraProjectile.
    pub current: Option<ObjectPtr>,
    /// extraCenter, extraTiles, and extraColliders in map coordinates.
    pub center: Option<GridPosition>,
    pub area: Vec<GridPosition>,
    pub boxes: Arc<[Shape]>,
}
type Shared = Handle<Box<dyn PartState>>;
impl Tiles {
    /// The data of the card of a character, if they are of this kind.
    pub fn of(b: &BattleController, id: InstanceId) -> Option<Shared> {
        let own = b.shared(id).extra.clone().filter(|_| b.is_character(id))?;
        let state = b.extra_data.get(&own).as_ref();
        state.read().is::<Self>().then_some(own)
    }
    pub fn get<'a>(b: &'a BattleController, own: &Shared) -> &'a Self {
        let state = b.extra_data.get(own).as_ref();
        state.read().downcast_ref().expect("checked by Tiles::of")
    }
    fn get_mut<'a>(b: &'a mut BattleController, own: &Shared) -> &'a mut Self {
        let state = b.extra_data.get_mut(own).as_mut();
        state.write().downcast_mut().expect("checked by Tiles::of")
    }
    /// The extra projectile of now.
    pub fn current(b: &BattleController, id: InstanceId) -> Option<InstanceId> {
        Self::get(b, &Self::of(b, id)?).current?.lock(b)
    }
    /// The same, unless it has stopped.
    pub fn live(b: &BattleController, id: InstanceId) -> Option<InstanceId> {
        Self::current(b, id).filter(|&shot| !b.shot(shot).stopped)
    }
}

/// Thorn2ExtraProjectile (cs 1108362): its card has one at a time, whose surroundings count as lines too.
#[derive(Debug)]
pub(crate) struct Extra(pub Simple);
#[derive(Clone, Default)]
struct Own {
    data: Option<Shared>,
    /// Whose list of managed projectiles has it.
    managed: Option<CardRef>,
    character: Option<ObjectPtr>,
    card: u32,
    links: Vec<ObjectPtr>,
    anchor: Option<GridPosition>,
    range: String,
}
impl Extra {
    fn own(b: &BattleController, id: InstanceId) -> &Own {
        b.shot(id).own.get()
    }
    fn own_mut(b: &mut BattleController, id: InstanceId) -> &mut Own {
        b.shot_mut(id).own.get_mut()
    }
    /// 29F057C: the tile on which it first was after its arrival.
    pub fn anchor(b: &mut BattleController, id: InstanceId) -> Option<GridPosition> {
        let shot = b.shot(id);
        if shot.stopped || !shot.reached {
            return None;
        }
        let [x, y, _] = shot.position;
        let here = GridPosition::from_vector_position(x, y);
        let here = Some(here).filter(|&at| b.on_map(at));
        let anchor = &mut Self::own_mut(b, id).anchor;
        *anchor = anchor.or(here);
        *anchor
    }
    /// 29F06A4.
    fn current(b: &BattleController, id: InstanceId) -> bool {
        let data = Self::own(b, id).data.as_ref();
        data.is_some_and(|data| Tiles::get(b, data).current == Some(ObjectPtr::new(b, id)))
    }
    /// ProjectileSourceTracker.GetCurrentLive 2EC69DC: who has the card now, once its first owner is gone.
    fn live(b: &mut BattleController, id: InstanceId) -> Option<InstanceId> {
        let own = Self::own(b, id);
        let (known, card) = (own.character, own.card);
        let known = known.and_then(|p| p.lock(b)).filter(|&id| b.alive(id));
        if known.is_some() || card == 0 {
            return known;
        }
        let units = b.tables().of_type(false).iter().copied();
        let mut units = units.filter(|&id| b.character(id).card_uid == card);
        let next = units.find(|&id| b.alive(id))?;
        let ptr = ObjectPtr::new(b, next);
        Self::own_mut(b, id).character = Some(ptr);
        Some(next)
    }
    /// 29F077C: it goes on only for the polygons that hold it.
    pub fn retire(b: &mut BattleController, id: InstanceId) {
        Self::clear_current(b, id);
        Self::update(b, id);
    }
    /// 29F07EC.
    fn clear_current(b: &mut BattleController, id: InstanceId) {
        if Self::current(b, id) {
            let data = Self::own(b, id)
                .data
                .clone()
                .expect("it is the current one");
            Tiles::get_mut(b, &data).current = None;
            let live = Self::live(b, id);
            Self::set_area(b, id, None, live);
        }
    }
    /// 29F08C4.
    fn update(b: &mut BattleController, id: InstanceId) {
        if b.shot(id).stopped || !b.shot(id).reached {
            return;
        }
        let mut links = std::mem::take(&mut Self::own_mut(b, id).links);
        links.retain(|link| link.lock(b).is_some_and(|link| !b.shot(link).stopped));
        let free = links.is_empty();
        Self::own_mut(b, id).links = links;
        let current = Self::current(b, id);
        let live = if current { Self::live(b, id) } else { None };
        if free && live.is_none() {
            b.stop_shot(id);
        } else if current {
            let center = live.and_then(|_| Self::anchor(b, id));
            Self::set_area(b, id, center, live);
        }
    }
    /// 29F14EC. Its colliders are the boxes of the range around the centre, which does not turn.
    fn set_area(
        b: &mut BattleController,
        id: InstanceId,
        center: Option<GridPosition>,
        live: Option<InstanceId>,
    ) {
        let own = Self::own(b, id);
        let data = own.data.clone().expect("only the current one has an area");
        if Tiles::get(b, &data).center == center {
            return;
        }
        let known = |key: &str| b.game().unwrap().run.ranges.contains_key(key);
        let area = center.filter(|_| known(&own.range)).map(|center| {
            let mut area = b.footprint(&own.range, center, 0);
            area.retain(|&at| crate::parts::node::projectile::valid(b, at));
            area
        });
        let owner = live.or_else(|| own.character.and_then(|p| p.lock(b)));
        let area = area.unwrap_or_default();
        let tiles = Tiles::get_mut(b, &data);
        tiles.center = center;
        tiles.boxes = RangeRow::new(area.clone()).boxes;
        tiles.area = area;
        let Some(owner) = owner.filter(|&id| b.shared(id).extra.as_ref() == Some(&data)) else {
            return;
        };
        for a in b.unit(owner).attached.clone() {
            crate::parts::ability::aura::tiles::refresh(b, &a, owner);
        }
    }
    /// RegisterLink 29F0B14: whether it now holds on for the polygon.
    pub fn link(b: &mut BattleController, id: InstanceId, polygon: InstanceId) -> bool {
        if !Self::current(b, id) || Self::anchor(b, id).is_none() || b.shot(polygon).stopped {
            return false;
        }
        let polygon = ObjectPtr::new(b, polygon);
        let links = &mut Self::own_mut(b, id).links;
        if !links.contains(&polygon) {
            links.push(polygon);
        }
        true
    }
    /// UnregisterLink 29F0D40.
    pub fn unlink(b: &mut BattleController, id: InstanceId, polygon: ObjectPtr) {
        Self::own_mut(b, id).links.retain(|&link| link != polygon);
        Self::update(b, id);
    }
}
impl ProjectileClass for Extra {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Own::default());
    }
    /// 29F0E18.
    fn init(&self, b: &mut BattleController, me: InstanceId) {
        *Self::own_mut(b, me) = Own::default();
    }
    /// 29F0F50, before anything of the base: the one before retires first.
    fn born(&self, b: &mut BattleController, me: InstanceId) {
        let source = b.shot_source(me).filter(|&id| b.is_character(id));
        if let Some(id) = source.filter(|_| !b.shot(me).only_graphic) {
            let board = b.board(Some(&b.shot(me).payload.board));
            let range = board.text("extra_range_id").unwrap_or("x-4").to_owned();
            let data = Tiles::of(b, id);
            *Self::own_mut(b, me) = Own {
                data: data.clone(),
                managed: b.card_of(id),
                character: Some(ObjectPtr::new(b, id)),
                card: b.character(id).card_uid,
                range,
                ..Own::default()
            };
            if let Some(data) = data {
                if let Some(old) = Tiles::live(b, id) {
                    Self::retire(b, old);
                }
                let own = ObjectPtr::new(b, me);
                Tiles::get_mut(b, &data).current = Some(own);
            }
        }
        self.0.born(b, me);
    }
    /// 29F12C0.
    fn tick(&self, b: &mut BattleController, me: InstanceId, dt: Fp) {
        if !b.shot(me).stopped {
            self.0.tick(b, me, dt);
            Self::update(b, me);
        }
    }
    /// 29F1364: no time ends it.
    fn may_finish(&self, _: &mut BattleController, _: InstanceId) -> bool {
        false
    }
    /// 29F13C8.
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        let ptr = ObjectPtr::new(b, me);
        if let Some(card) = Self::own_mut(b, me).managed.take() {
            b.card_mut(card).managed.retain(|&shot| shot != ptr);
        }
        Self::clear_current(b, me);
        Self::own_mut(b, me).links.clear();
        self.0.stopped(b, me);
    }
}
