//! The third skill of char_1039_thorn2: a projectile between tiles, and who it hits (`range::polygon`).
use super::class::Simple;
use super::extra::{Extra, Tiles};
use super::selector::{Choosing, Selects};
use crate::engine::projectile::{ProjectileClass, ProjectilePart};
use crate::engine::{
    BattleController, BlackboardValue, Fp, InstanceId, ObjectPtr, PeriodicTimer, Search,
    SelectorRef,
};
use crate::entity::{Aim, PartRef, States};
use crate::math::Vec2;
use crate::parts::target::range::enclose;
use crate::stage::GridPosition;

/// Thorn2PolygonProjectile (cs 1108399).
#[derive(Debug)]
pub(crate) struct Polygon(pub Simple);
#[derive(Clone, Default)]
struct Corners {
    tiles: Vec<GridPosition>,
    /// m_extraAnchor, which stays for as long as this one flies.
    anchor: Option<ObjectPtr>,
}
/// AddRangeTiles 29F2288, for a projectile of this class.
pub(crate) fn add_tiles(b: &mut BattleController, id: InstanceId, tiles: Vec<GridPosition>) {
    let Some(own) = b.shot_mut(id).own.find_mut::<Corners>() else {
        return;
    };
    let add = |own: &mut Corners, tile| {
        if !own.tiles.contains(&tile) {
            own.tiles.push(tile);
        }
    };
    for tile in tiles {
        add(own, tile);
    }
    let anchor = own.anchor;
    if b.shot(id).only_graphic || b.shot(id).stopped || anchor.is_some_and(|p| p.lock(b).is_some())
    {
        return;
    }
    let source = b.shot_source(id).filter(|&id| b.is_character(id));
    let Some(extra) = source.and_then(|id| Tiles::current(b, id)) else {
        return;
    };
    if Extra::link(b, extra, id) {
        let anchor = ObjectPtr::new(b, extra);
        let tile = Extra::anchor(b, extra);
        let own = b.shot_mut(id).own.get_mut::<Corners>();
        own.anchor = Some(anchor);
        if let Some(tile) = tile {
            add(own, tile);
        }
    }
}
impl ProjectileClass for Polygon {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Corners::default());
    }
    /// 29F29E8.
    fn init(&self, b: &mut BattleController, me: InstanceId) {
        *b.shot_mut(me).own.get_mut() = Corners::default();
    }
    /// 29F28E0.
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        let anchor = b.shot_mut(me).own.get_mut::<Corners>().anchor.take();
        if let Some(extra) = anchor.and_then(|p| p.lock(b)) {
            Extra::unlink(b, extra, ObjectPtr::new(b, me));
        }
        self.0.stopped(b, me);
    }
}

/// SelectorHitBehaviourWithAllyBlockedEnemy: also whom the allies in its range block.
#[derive(Debug)]
pub(crate) struct Allied(pub Search);
#[derive(Clone, Default)]
struct Allies(Option<SelectorRef>);
impl Choosing for Allied {
    fn state(&self, own: &mut States) {
        own.add(Allies::default());
    }
    /// 2EBEF50.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim) {
        let made = b.shot_part::<Allies>(me).0.clone();
        let selector = b.reset_shot_selector(me.projectile, made, &self.0);
        b.shot_part_mut::<Allies>(me).0 = Some(selector);
    }
    /// 2EBF0EC.
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        for target in Selects::find(b, me, at) {
            own.deal(b, me, target, false);
        }
        let allies = b.shot_part::<Allies>(me).0.clone().expect("init made it");
        let enemies = Selects::selector(b, me);
        for ally in b.find_targets_at(&allies, at, None).unwrap_or_default() {
            if !b.is_character(ally) {
                continue;
            }
            for enemy in b.blocked_by(ally).into_iter().rev() {
                let class = b.selector(&enemies).class.clone();
                if class.verify_target(b, &enemies, &mut vec![enemy]) {
                    own.deal(b, me, enemy, false);
                }
            }
        }
    }
}

/// PolygonSelectorHitBehaviour.
#[derive(Debug)]
pub(crate) struct Enclosing(pub Allied);
impl Choosing for Enclosing {
    fn state(&self, own: &mut States) {
        self.0.state(own);
    }
    fn init(&self, b: &mut BattleController, me: PartRef, target: &Aim) {
        self.0.init(b, me, target);
    }
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        self.0.choose(b, own, me, at);
    }
    /// 2EB1BCC. Both selectors ask the one range of their object.
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        let shot = b.shot(me.projectile);
        let Some(corners) = shot.own.find::<Corners>() else {
            return;
        };
        let (tiles, [x, y, _]) = (corners.tiles.clone(), shot.position);
        let at = GridPosition::from_vector_position(x, y);
        let range = |b: &BattleController, own: &SelectorRef| b.selector(own).range.clone();
        let Some(own) = range(b, &Selects::selector(b, me)) else {
            return;
        };
        let allies = b.shot_part::<Allies>(me).0.as_ref();
        let allies = allies.and_then(|allies| range(b, allies));
        let path = b.grid_range(&own).path();
        enclose(b, &own, &tiles, at);
        if let Some(allies) = allies.filter(|other| b.grid_range(other).path() == path) {
            enclose(b, &allies, &tiles, at);
        }
    }
}

/// ProjectileBBIncreaseByTimeBehaviour.
#[derive(Debug)]
pub(crate) struct Increase {
    /// blackboardKey, increaseValueKey and maxValueKey.
    pub groups: Vec<[String; 3]>,
    pub after_reach: bool,
    pub interval: (String, f32),
}
#[derive(Clone, Default)]
struct Increasing {
    timer: Option<PeriodicTimer>,
    values: Vec<Growing>,
}
#[derive(Clone, Copy)]
struct Growing {
    origin: Fp,
    now: Fp,
    step: Fp,
    most: Fp,
}
impl Increase {
    fn assign(&self, b: &mut BattleController, me: PartRef, value: fn(&Growing) -> Fp) {
        let board = b.shot(me.projectile).payload.board.clone();
        let values = b.shot_part::<Increasing>(me).values.clone();
        for ([key, ..], own) in self.groups.iter().zip(&values) {
            let value = BlackboardValue::Number(value(own).as_float());
            b.write(Some(&board), key, value);
        }
    }
}
impl ProjectilePart for Increase {
    fn init_state(&self, own: &mut States) {
        own.add(Increasing::default());
    }
    /// 2EB56E8.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        *b.shot_part_mut(me) = Increasing::default();
        let shot = b.shot(me.projectile);
        let ability = shot.ability.as_ref().and_then(|own| own.lock(b));
        if ability.is_none_or(|a| b.ability(a).owner.lock(b).is_none()) {
            return;
        }
        let board = shot.payload.board.clone();
        b.register_board(me.projectile, &board, false);
        let read = |key: &str, default| b.fp(Some(&board), key, default);
        let values = self.groups.iter().map(|[key, step, most]| {
            let origin = read(key, 0.);
            Growing {
                origin,
                now: origin,
                step: read(step, 0.),
                most: read(most, 0.),
            }
        });
        let state = Increasing {
            timer: Some(PeriodicTimer::new(read(&self.interval.0, self.interval.1))),
            values: values.collect(),
        };
        *b.shot_part_mut(me) = state;
    }
    /// 2EB5B54, IncreaseBBValue 2EB5D20.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        if self.after_reach && !b.shot(me.projectile).reached {
            return;
        }
        let state = b.shot_part_mut::<Increasing>(me);
        let Some(timer) = &mut state.timer else {
            return;
        };
        timer.update(dt);
        if !timer.ready() {
            return;
        }
        timer.restart();
        for own in &mut state.values {
            own.now = own.now + own.step;
            if own.step * (own.now - own.most) > Fp::from(0) {
                own.now = own.most;
            }
        }
        self.assign(b, me, |own| own.now);
    }
    /// 2EB5A48.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.assign(b, me, |own| own.origin);
    }
}
#[cfg(test)]
pub(crate) fn corners(b: &BattleController, id: InstanceId) -> Option<Vec<GridPosition>> {
    let own = b.shot(id).own.find::<Corners>()?;
    Some(own.tiles.clone())
}
/// Its part that finds and hits.
#[cfg(test)]
pub(crate) fn hits(b: &BattleController, projectile: InstanceId) -> PartRef {
    let parts = 0..b.shot(projectile).parts.len();
    let mut parts = parts.map(|index| PartRef { projectile, index });
    let own = parts.find(|&me| {
        b.shot(projectile).parts[me.index]
            .own
            .find::<Allies>()
            .is_some()
    });
    own.unwrap()
}
#[cfg(test)]
pub(crate) fn found(b: &mut BattleController, projectile: InstanceId) -> Vec<InstanceId> {
    let (me, [x, y, _]) = (hits(b, projectile), b.shot(projectile).position);
    Selects::find(b, me, (x, y))
}
