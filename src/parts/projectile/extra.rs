//! Thorn2ExtraProjectile, 29F0F50. The current projectile belongs to a card payload, not a tile.
use crate::engine::{
    BattleController as B, CardRef, Fp, InstanceId as Id, ObjectPtr, heap::Handle,
    projectile::ProjectileClass,
};
use crate::entity::{PartState, States};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Clone, Default)]
pub(crate) struct Tiles {
    pub lines: [Vec<Grid>; 2],
    pub current: Option<ObjectPtr>,
    center: Option<Grid>,
    extra: Vec<Grid>,
}
#[derive(Clone, Default)]
struct Flight {
    card: Option<CardRef>,
    payload: Option<Handle<Box<dyn PartState>>>,
    range: String,
}
#[derive(Debug)]
pub(super) struct Extra(pub Arc<dyn ProjectileClass>);

fn current(b: &mut B, id: Id) -> Option<&mut Tiles> {
    let ptr = ObjectPtr::new(b, id);
    let handle = b.shot(id).own.get::<Flight>().payload.clone()?;
    let tiles = b
        .extra_data
        .get_mut(&handle)
        .as_mut()
        .write()
        .downcast_mut::<Tiles>()?;
    (tiles.current == Some(ptr)).then_some(tiles)
}
fn clear(b: &mut B, id: Id) {
    if let Some(tiles) = current(b, id) {
        tiles.current = None;
        tiles.center = None;
        tiles.extra.clear();
    }
}
fn update(b: &mut B, id: Id) {
    if b.shot(id).stopped || !b.shot(id).reached {
        return;
    }
    let card = b.shot(id).own.get::<Flight>().card;
    let live = card.is_some_and(|c| {
        b.operators()
            .any(|(u, _)| b.alive(u) && b.card_of(u) == Some(c))
    });
    let [x, y, _] = b.shot(id).position;
    let grid = Grid::from_vector_position(x, y);
    let Some(tiles) = current(b, id).filter(|_| live) else {
        b.stop_shot(id);
        return;
    };
    if tiles.center == Some(grid) {
        return;
    }
    let key = &b.shot(id).own.get::<Flight>().range;
    let extra = if b.on_map(grid) && b.game().unwrap().run.ranges.contains_key(key.as_str()) {
        b.footprint(key, grid, 0)
            .into_iter()
            .filter(|&p| b.on_map(p))
            .collect()
    } else {
        Vec::new()
    };
    let center = b.on_map(grid).then_some(grid);
    let tiles = current(b, id).unwrap();
    tiles.center = center;
    tiles.extra = extra;
}
impl ProjectileClass for Extra {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(self.0.as_ref())
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Flight::default());
    }
    fn init(&self, b: &mut B, id: Id) {
        self.0.init(b, id);
        *b.shot_mut(id).own.get_mut::<Flight>() = Flight::default();
    }
    fn born(&self, b: &mut B, id: Id) {
        if let Some(source) = b
            .shot_source(id)
            .filter(|&u| !b.shot(id).only_graphic && b.is_character(u))
        {
            let card = b.card_of(source);
            let payload = b
                .shared(source)
                .extra
                .clone()
                .filter(|h| b.extra_data.get(h).as_ref().read().is::<Tiles>());
            let range = b
                .board(Some(&b.shot(id).payload.board))
                .text("extra_range_id")
                .unwrap_or("x-4")
                .to_owned();
            *b.shot_mut(id).own.get_mut::<Flight>() = Flight {
                card,
                payload: payload.clone(),
                range,
            };
            if let Some(handle) = payload {
                let old = b
                    .extra_data
                    .get(&handle)
                    .as_ref()
                    .read()
                    .downcast_ref::<Tiles>()
                    .unwrap()
                    .current;
                if let Some(old) = old.and_then(|p| p.lock(b)).filter(|&u| !b.shot(u).stopped) {
                    clear(b, old);
                    update(b, old);
                }
                let ptr = ObjectPtr::new(b, id);
                b.extra_data
                    .get_mut(&handle)
                    .as_mut()
                    .write()
                    .downcast_mut::<Tiles>()
                    .unwrap()
                    .current = Some(ptr);
            }
        }
        self.0.born(b, id);
    }
    fn may_finish(&self, _: &mut B, _: Id) -> bool {
        false
    }
    fn tick(&self, b: &mut B, id: Id, dt: Fp) {
        self.0.tick(b, id, dt);
        update(b, id);
    }
    fn stopped(&self, b: &mut B, id: Id) {
        if let Some(card) = b.shot(id).own.get::<Flight>().card {
            let ptr = ObjectPtr::new(b, id);
            b.card_mut(card).managed.retain(|p| *p != ptr);
        }
        clear(b, id);
        self.0.stopped(b, id);
    }
}
