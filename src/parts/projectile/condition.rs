//! What a projectile meets while it flies: a condition that counts as its arrival, and the end of the skill it
//! belongs to.
use crate::engine::projectile::ProjectilePart;
use crate::engine::{BattleController, Fp, InstanceId, ObjectPtr};
use crate::entity::{Aim, PartRef, States};
use crate::parts::target::tile::Options;
use crate::stage::GridPosition as Grid;

fn at(b: &BattleController, me: PartRef) -> Option<Grid> {
    let [x, y, _] = b.shot(me.projectile).position;
    Some(Grid::from_vector_position(x, y)).filter(|&at| b.on_map(at))
}

/// ProjectileReachConditionBehaviour (cs 795766).
#[derive(Debug)]
pub(super) struct Reach {
    /// `_distanceMax`, if `_reachOn` asks for it.
    pub distance: Option<Fp>,
    pub highland: bool,
    pub options: Option<Options>,
    pub leaves_first: bool,
}
#[derive(Clone, Debug, Default)]
struct Path {
    distance: Fp,
    first: Option<Grid>,
    left: bool,
}
impl Reach {
    fn asks_tiles(&self) -> bool {
        self.highland || self.options.is_some()
    }
    /// 2EB6344: from where its source stood when it was launched.
    fn far(&self, b: &BattleController, me: PartRef) -> bool {
        let most = b.shot_part::<Path>(me).distance;
        let shot = b.shot(me.projectile);
        let (x, y) = (
            shot.position[0] - shot.source_at.0,
            shot.position[1] - shot.source_at.1,
        );
        self.distance.is_some()
            && most.above(Fp::from(0))
            && !Fp::from_float((x * x + y * y).sqrt()).below(most)
    }
    /// 2EB64E4, 2EB6680.
    fn on_tile(&self, b: &mut BattleController, me: PartRef) -> bool {
        let Some(at) = at(b, me).filter(|_| self.asks_tiles()) else {
            return false;
        };
        if self.leaves_first {
            let path = b.shot_part_mut::<Path>(me);
            if !path.left && path.first == Some(at) {
                return false;
            }
            path.left = true;
        }
        let tile = b.tile(at);
        self.highland && tile.highland || self.options.as_ref().is_some_and(|o| o.verify(tile))
    }
}
impl ProjectilePart for Reach {
    fn init_state(&self, s: &mut States) {
        s.add(Path::default());
    }
    // 2EB5FD0.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let distance = self.distance.unwrap_or_default();
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let distance = board.number("max_dist").map_or(distance, Fp::from_float);
        *b.shot_part_mut(me) = Path {
            distance,
            ..Path::default()
        };
    }
    // 2EB612C.
    fn born(&self, b: &mut BattleController, me: PartRef) {
        if self.leaves_first && self.asks_tiles() {
            b.shot_part_mut::<Path>(me).first = at(b, me);
        }
    }
    // 2EB6264.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let shot = b.shot(me.projectile);
        if !shot.stopped && !shot.reached && (self.far(b, me) || self.on_tile(b, me)) {
            b.reach(me.projectile);
        }
    }
}

/// StopOnSourceSkillInactiveBehaviour (cs 1072193).
#[derive(Debug)]
pub(super) struct WithSkill;
#[derive(Clone, Debug, Default)]
struct Caster {
    now: Option<ObjectPtr>,
    card: u32,
}
impl WithSkill {
    /// ProjectileSourceTracker.GetCurrentLive 2EC69DC: the one that respawned takes the place of the first.
    fn current(b: &mut BattleController, me: PartRef) -> Option<InstanceId> {
        let Caster { now, card } = *b.shot_part::<Caster>(me);
        if let Some(id) = now.and_then(|own| own.lock(b)).filter(|&id| b.alive(id)) {
            return Some(id);
        }
        let ids = b.attack_ranges().iter().map(|r| r.id);
        let id = { ids }.find(|&id| b.character(id).card_uid == card && b.alive(id))?;
        b.shot_part_mut::<Caster>(me).now = Some(ObjectPtr::new(b, id));
        Some(id)
    }
}
impl ProjectilePart for WithSkill {
    fn init_state(&self, s: &mut States) {
        s.add(Caster::default());
    }
    // 2EC6E10.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let source = b.shot_source(me.projectile);
        let source = source.filter(|&id| b.is_character(id));
        *b.shot_part_mut(me) = Caster {
            now: source.map(|id| ObjectPtr::new(b, id)),
            card: source.map_or(0, |id| b.character(id).card_uid),
        };
    }
    // 2EC7028.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        if b.shot(me.projectile).stopped || b.shot_part::<Caster>(me).card == 0 {
            return;
        }
        let id = Self::current(b, me);
        if !id.is_some_and(|id| b.has_skill(id) && b.skill_affecting(id)) {
            b.stop_shot(me.projectile);
        }
    }
}
