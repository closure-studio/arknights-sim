//! Yato2S2Behaviour (cs 1239480): it looks for targets every so far on its way, and flies on for each it finds.
use super::*;

#[derive(Debug)]
pub(in crate::parts) struct Extending {
    pub own: Selects,
    pub reach: Reach,
}
/// `_minDistance`, `_maxDistance`, `_intervalDistance`, `_extandUnit`.
#[derive(Clone, Copy, Debug)]
pub(in crate::parts) struct Reach {
    pub least: Fp,
    pub most: Fp,
    pub interval: Fp,
    pub unit: Fp,
}
#[derive(Clone)]
struct Extended {
    /// Init writes them back to the component, which the pool keeps.
    reach: Reach,
    distance: Fp,
    index: i32,
    tolerance: Fp,
}
impl ProjectilePart for Extending {
    fn init_state(&self, own: &mut States) {
        own.add(Selecting::default());
        own.add(Extended {
            reach: self.reach,
            distance: self.reach.least,
            index: 0,
            tolerance: Fp::from(-1),
        });
    }
    /// 2ECE828.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.own.init(b, me);
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let given = |key, own| board.number(key).map_or(own, Fp::from_float);
        let old = b.shot_part::<Extended>(me).reach;
        let mut reach = Reach {
            least: given("min_dist", old.least),
            most: given("max_dist", old.most),
            interval: given("dist_interval", old.interval),
            unit: given("dist_unit", old.unit),
        };
        if reach.interval < Fp::from(0) {
            reach.interval = reach.least;
        }
        *b.shot_part_mut(me) = Extended {
            reach,
            distance: reach.least,
            index: 0,
            tolerance: Fp::from(-1),
        };
    }
    /// 2ECEA7C, instead of the clock of the base.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let id = me.projectile;
        if b.instance_uid(id) == 0 {
            return;
        }
        let shot = b.shot(id);
        let [x, y, _] = shot.position;
        let (dx, dy) = (x - shot.source_at.0, y - shot.source_at.1);
        let far = (dx * dx + dy * dy).sqrt();
        let own = b.shot_part_mut::<Extended>(me);
        // The first step gives half of itself.
        if own.tolerance < Fp::from(0) {
            own.tolerance = Fp::from_float(far * 0.5);
        }
        let far = Fp::from_float(far);
        if far >= own.distance {
            b.stop_shot(id);
            return;
        }
        let off = far - Fp::from(own.index) * own.reach.interval;
        if own.index != 0 && off.max(Fp::from(0) - off) >= own.tolerance {
            return;
        }
        own.tolerance = own.tolerance + off;
        self.choose(b, me, (x, y));
        b.shot_part_mut::<Extended>(me).index += 1;
    }
    /// The base chooses by the same virtual method (2ECED80).
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_reach {
            let [x, y, _] = b.shot(me.projectile).position;
            self.choose(b, me, (x, y));
        }
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_stop && !b.shot(me.projectile).eliminated {
            let [x, y, _] = b.shot(me.projectile).position;
            self.choose(b, me, (x, y));
        }
    }
}
impl Extending {
    /// DoSelectTargetToHit 2ECED80 asks the selector itself, so nobody hears how many it has found.
    fn choose(&self, b: &mut BattleController, me: PartRef, at: Vec2) {
        let found = b.find_targets_at(&Selects::selector(b, me), at, None);
        let found = found.unwrap_or_default();
        let own = b.shot_part_mut::<Extended>(me);
        if own.distance < own.reach.most {
            let next = own.distance + own.reach.unit * Fp::from(found.len() as i32);
            own.distance = next.min(own.reach.most);
        }
        for target in found {
            self.own.deal(b, me, target, false);
        }
    }
}
