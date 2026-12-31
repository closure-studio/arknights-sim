//! UlpiaS3Ability remembers where a projectile of its owner came down, for the respawn that follows.
use super::passive::Passive;
use crate::engine::ability::AbilityClass;
use crate::engine::{
    Arg, BattleController as Battle, BlackboardValue as Value, CardRef, Fp, InstanceId, Listener,
    Spawn, UnitEvent,
};
use crate::entity::{AbilityRef, States};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Landing {
    pub progress: String,
    pub col: String,
    pub row: String,
}
impl Landing {
    /// 310737C and 3106FD4
    fn assign(&self, b: &mut Battle, id: InstanceId, at: Option<GridPosition>) {
        let (row, col) = at.map_or((-1, -1), |at| (at.row, at.col));
        let done = if at.is_some() && b.has_skill(id) {
            Fp::from(1) - b.skill_progress(id)
        } else {
            Fp::from(0)
        };
        let shared = b.shared_data(id);
        for (key, value) in [
            (&self.row, row as f32),
            (&self.col, col as f32),
            (&self.progress, done.as_float()),
        ] {
            shared.put(key, Value::Number(value));
        }
    }
    /// Character.CheckRespawnSelfBuildable 2B60E58
    fn buildable(b: &Battle, id: InstanceId, card: CardRef, at: GridPosition) -> bool {
        b.map().contains(at)
            && b.check_facing(card, at, b.unit(id).direction, Spawn::default(), false)
    }
    /// 3106CE8
    fn reached(&self, b: &mut Battle, id: InstanceId, arg: Arg) {
        if !b.alive(id) {
            return;
        }
        let shot = match arg {
            Arg::Projectile(shot) => shot.lock(b).filter(|&shot| b.is_projectile(shot)),
            _ => None,
        };
        let Some(shot) = shot else {
            self.assign(b, id, None);
            return;
        };
        let (Some(card), Some(root)) = (b.card_of(id), b.root_tile(id)) else {
            return;
        };
        let [x, y, _] = b.shot(shot).position;
        let at = GridPosition::from_vector_position(x, y);
        // 3107268: without a tile under it the listener throws before it writes.
        if !b.map().contains(at) {
            return;
        }
        // 2B60F70: the check takes the masks of the card over, whatever it answers.
        let q = &b.card(card).condition;
        let bits = (q.buildable, q.advanced);
        let live = &mut b.character_mut(id).build_condition;
        (live.buildable, live.advanced) = bits;
        // 31070C8: the tile before it on the way, unless it came down on the tile of its owner.
        let before = || {
            let way = crate::stage::map::FOUR.get(usize::from(b.unit(id).direction));
            way.filter(|_| at != root).map(|(row, col)| GridPosition {
                row: at.row - row,
                col: at.col - col,
            })
        };
        let to = if Self::buildable(b, id, card, at) {
            at
        } else {
            let before = before().filter(|&at| Self::buildable(b, id, card, at));
            before.unwrap_or(root)
        };
        self.assign(b, id, Some(to));
    }
}
const REACHED: UnitEvent = UnitEvent::ProjectileReached;
/// The end of a cast forgets the subscriptions of the ability, but not this one.
#[derive(Clone, Default)]
struct Hears(Option<Listener>);
#[derive(Debug)]
pub(super) struct UlpiaS3(pub Arc<Landing>);
impl AbilityClass for UlpiaS3 {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        Passive.init_state(own);
        own.add(Hears::default());
    }
    // 3106AD0
    fn attach(&self, b: &mut Battle, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        Passive.attach(b, a, owner, dummy);
        let class = self.0.clone();
        let listener: Listener = Arc::new(move |b, (_, arg)| class.reached(b, owner, arg));
        b.unit_mut(owner).events.listen(REACHED, false, &listener);
        b.ability_mut(a).own.get_mut::<Hears>().0 = Some(listener);
    }
    // 3106BE4
    fn detach(&self, b: &mut Battle, a: &AbilityRef) {
        Passive.detach(b, a);
        let listener = b.ability_mut(a).own.get_mut::<Hears>().0.take();
        if let Some((id, listener)) = b.ability(a).owner.lock(b).zip(listener) {
            b.unit_mut(id).events.forget(REACHED, &listener);
        }
    }
}
