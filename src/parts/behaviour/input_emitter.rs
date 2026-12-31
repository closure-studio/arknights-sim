//! InputTargetProjectileEmitter: one projectile after the other from the tile of the input target, one each way.
use crate::engine::ability::BehaviourClass;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{BattleController, Fp, Routine, Step, wait_for_fixed_seconds};
use crate::entity::{AbilityEvent, AbilityRef, Aim, PartState, ProjectileData};
use crate::math::DIRECTIONS;
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct FourWays {
    pub shot: Arc<ProjectileData>,
    pub event: AbilityEvent,
    /// `_triggerDelta`
    pub delta: f32,
}
/// m_fixedPositions.
#[derive(Clone, Default)]
struct Ways(Vec<Aim>);

/// get_startTile 3150FC4.
fn start(b: &BattleController, a: &AbilityRef) -> Option<GridPosition> {
    let input = b.ability(a).cast.input?.lock(b)?;
    b.root_tile(input)
}
fn stop(b: &mut BattleController, a: &AbilityRef, i: usize) {
    let host = b.ability(a).behaviours[i].host;
    b.stop_all_battle_coroutines(host);
}
impl BehaviourClass for FourWays {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Ways::default())
    }
    /// 3151594. Each lies at the centre of the tile, at the height zero, and faces its own way.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let from = start(b, a).map(|at| at.center());
        let aims = from.into_iter().flat_map(|(x, y)| {
            let way = move |way| Aim::Directed([x, y, 0.], way);
            DIRECTIONS.into_iter().map(way)
        });
        b.behaviour_mut::<Ways>(a, i).0 = aims.collect();
    }
    /// 31517D8, _DoCast 3151C40: the tile and the ways are those of this moment.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if event == AbilityEvent::Detached {
            stop(b, a, i);
        }
        if event != self.event {
            return;
        }
        let Some(tile) = start(b, a) else {
            return;
        };
        let mut ways = b.behaviour::<Ways>(a, i).0.clone().into_iter();
        let (shot, delta, me) = (self.shot.clone(), self.delta, a.clone());
        let host = b.ability(a).behaviours[i].host;
        let cast = Routine::new(move |b| {
            let Some(target) = ways.next() else {
                return Step::Done;
            };
            b.launch(Launch {
                data: &shot,
                from: Origin::Ability(me.clone()),
                start: Aim::Tile(tile),
                target,
            });
            Step::Child(wait_for_fixed_seconds(delta))
        });
        b.start_battle_coroutine(Some(host), cast);
    }
    /// 3151494.
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, _: Fp) {
        let owner = b.ability(a).owner.lock(b);
        if !owner.is_some_and(|id| b.alive(id)) {
            stop(b, a, i);
        }
    }
}
