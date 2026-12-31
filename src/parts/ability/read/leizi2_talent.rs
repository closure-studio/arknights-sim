//! Leizi2Talent1Ability: thunder on the tiles that its character attacks, each by a count of its own, and the node
//! that lets it fall on all of them.
use super::{Class, Row};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{
    BattleController, BattleEvent::AttackTilesUpdated, BlackboardValue, Fp, InstanceId, Listener,
    PeriodicTimer, Routine, Step, wait_for_fixed_seconds,
};
use crate::entity::{AbilityRef, Aim, Assignment, MountKind, ProjectileData, States};
use crate::parts::ability::hit::{BasicAttack, ModifierKey};
use crate::parts::node::{self, Site, target};
use crate::read::{Fields, Object, Result, Rule::Data};
use crate::stage::GridPosition;
use std::collections::HashMap;
use std::sync::Arc;

/// Entity.muzzleMountPoint.
const MUZZLE: MountKind = MountKind(2);

/// What both the ticks and the coroutines of the ability read.
#[derive(Debug)]
struct Settings {
    /// `_projectileKeyList`; one without a key drops nothing.
    shots: Vec<Option<Arc<ProjectileData>>>,
    index: String,
    mark: String,
    /// `_maxCountKey` and `_maxCountKeySpecial` with their defaults.
    most: [(String, i32); 2],
    special_most: String,
    resets: [Vec<i32>; 2],
    special_reset: String,
    interval: (String, f32),
    ring_delay: f32,
    tile_delay: f32,
    on_cast: BuffList,
}
#[derive(Debug)]
struct Thunder {
    base: BasicAttack,
    own: Arc<Settings>,
}
#[derive(Clone)]
struct State {
    own: Arc<Settings>,
    /// m_maxCount and m_maxCountSpecial.
    most: [i32; 2],
    ticker: PeriodicTimer,
    /// m_curAttackRange.
    tiles: Vec<GridPosition>,
    /// m_tileCountMap.
    counts: HashMap<GridPosition, i32>,
    /// m_distanceMap: one for all coroutines, so that a later one replaces it under an earlier one (304CAE4).
    rings: Vec<(i32, Vec<GridPosition>)>,
    listener: Option<Listener>,
}
fn state<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut State {
    b.ability_mut(a).own.get_mut()
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    let base = r.basic()?;
    let passive = r.buffs("_passiveBuffsToOwner")?;
    r.passive(passive);
    let keys = r.words("_projectileKeyList")?;
    let shots = keys.iter().map(|key| match key.is_empty() {
        true => Ok(None),
        false => r.projectile("_projectileKeyList", key).map(Some),
    });
    let shots = shots.collect::<Result<_>>()?;
    let most = [
        (r.text("_maxCountKey")?, r.whole("_maxCount")?),
        (r.text("_maxCountKeySpecial")?, r.whole("_maxCountSpecial")?),
    ];
    for (name, (_, count)) in ["_maxCount", "_maxCountSpecial"].into_iter().zip(&most) {
        r.check(*count >= 0, name, Data("require a count that can be drawn"));
    }
    let own = Settings {
        shots,
        index: r.text("_projectileIndexKey")?,
        mark: r.text("_forceBuffMarkKey")?,
        most,
        special_most: r.text("_useSpecialMaxCountKey")?,
        resets: [
            r.numbers("_resetCountList")?,
            r.numbers("_resetCountListSpecial")?,
        ],
        special_reset: r.text("_useSpecialResetListKey")?,
        interval: (r.text("_intervalKey")?, r.real("_interval")?),
        ring_delay: r.real("_rangeCastDelay")?,
        tile_delay: r.real("_tileCastDelay")?,
        on_cast: r.buffs("_buffsToOwnerOnCast")?,
    };
    Ok(Arc::new(Thunder {
        base,
        own: Arc::new(own),
    }))
}

impl Settings {
    /// `_projectileIndexKey`.
    fn shot(&self, b: &BattleController, a: &AbilityRef) -> i32 {
        let board = b.board(Some(&b.ability(a).board));
        board.int(&self.index).unwrap_or(0)
    }
    /// CastToTile 304C014.
    fn cast(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        shot: i32,
        at: GridPosition,
        force: bool,
    ) {
        let shot = usize::try_from(shot).ok().and_then(|i| self.shots.get(i));
        let Some(data) = shot.and_then(Option::as_ref) else {
            return;
        };
        let owner = b.ability_owner(a);
        let launched = b.launch(Launch {
            data,
            from: Origin::Ability(a.clone()),
            start: b.aim_at(owner, MUZZLE),
            target: Aim::Tile(at),
        });
        if let Some(id) = launched.filter(|_| force && !self.mark.is_empty()) {
            let board = b.ability(a).board.clone();
            b.register_board(id, &board, true);
            let own = b.shot(id).payload.board.clone();
            b.write(Some(&own), &self.mark, BlackboardValue::Number(1.));
        }
        for data in self.on_cast.iter() {
            b.give_ability_buff(a, owner, data);
        }
    }
    /// _OnPassivelyCast 304A9B0.
    fn count(&self, b: &mut BattleController, a: &AbilityRef) {
        let special = |b: &BattleController, key: &str| {
            let board = b.board(Some(&b.ability(a).board));
            usize::from(board.truth(key).unwrap_or(false))
        };
        let most = special(b, &self.special_most);
        let most = state(b, a).most[most];
        for at in state(b, a).tiles.clone() {
            let Some(count) = state(b, a).counts.get_mut(&at) else {
                let first = b.random_imp().range_int(0, most);
                state(b, a).counts.insert(at, first);
                continue;
            };
            *count += 1;
            if *count < most {
                continue;
            }
            // 304AF34: an error, and no further tile.
            if self.special_reset.is_empty() {
                return;
            }
            let list = &self.resets[special(b, &self.special_reset)];
            let index = b.random_imp().range_int(0, list.len() as i32);
            let Some(&reset) = list.get(index as usize) else {
                return;
            };
            state(b, a).counts.insert(at, reset);
            if b.on_map(at) {
                let shot = self.shot(b, a);
                self.cast(b, a, shot, at, false);
            }
        }
    }
}

/// CastToAttackRangeTiles 304BAE0: from its character outwards, one ring of tiles after the other.
fn cast_to_range(b: &mut BattleController, a: &AbilityRef, times: i32, delay: f32) {
    let from = b.grid(b.ability_owner(a));
    let own = state(b, a);
    // _CalculateManhattanDistance 304BBC0.
    own.rings.clear();
    for &at in &own.tiles {
        let far = (at.row - from.row).abs() + (at.col - from.col).abs();
        match own.rings.iter_mut().find(|ring| ring.0 == far) {
            Some((_, ring)) if ring.contains(&at) => {}
            Some((_, ring)) => ring.push(at),
            None => own.rings.push((far, vec![at])),
        }
    }
    let settings = own.own.clone();
    let host = b.ability(a).host;
    let delay = if delay >= 0. {
        delay
    } else {
        settings.ring_delay
    };
    let shot = settings.shot(b, a);
    let (me, mut wait, mut ring) = (a.clone(), 0., 0);
    // 304C994. The wait adds up: after the ring n it is n times the delay.
    let rings = Routine::new(move |b| {
        if ring > 0 {
            wait += delay;
        }
        let rings = &state(b, &me).rings;
        if ring >= rings.len() as i32 {
            return Step::Done;
        }
        let tiles = rings.iter().find(|own| own.0 == ring);
        for at in tiles.map(|own| own.1.clone()).unwrap_or_default() {
            if b.on_map(at) {
                let (settings, me, mut left) = (settings.clone(), me.clone(), times);
                // 304CD3C: a highland waits as long, and nothing falls on it.
                let falls = Routine::new(move |b| {
                    if left <= 0 {
                        return Step::Done;
                    }
                    left -= 1;
                    if !b.tile(at).highland {
                        settings.cast(b, &me, shot, at, true);
                    }
                    Step::Child(wait_for_fixed_seconds(settings.tile_delay))
                });
                b.start_battle_coroutine(Some(host), falls);
            }
        }
        ring += 1;
        Step::Child(wait_for_fixed_seconds(wait))
    });
    b.start_battle_coroutine(Some(host), rings);
}

impl AbilityClass for Thunder {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        // NewDamageNode 304B22C.
        own.add(ModifierKey("leizi2"));
        own.add(State {
            own: self.own.clone(),
            most: [0; 2],
            ticker: PeriodicTimer::new(Fp::from(0)),
            tiles: Vec::new(),
            counts: HashMap::new(),
            rings: Vec::new(),
            listener: None,
        });
    }
    /// 304B1C4, over a base that has none.
    fn passives(&self, b: &BattleController, a: &AbilityRef) -> BuffList {
        b.ability(a).meta.passive.clone()
    }
    /// DoSetData 304B39C.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, id, data);
        let board = b.board(Some(&b.ability(a).board));
        let most = std::array::from_fn(|i| {
            let (key, count) = &self.own.most[i];
            board.int(key).unwrap_or(*count)
        });
        let (key, interval) = &self.own.interval;
        let interval = board.number(key).unwrap_or(*interval);
        let own = state(b, a);
        own.most = most;
        own.ticker.period = Fp::from_float(interval);
    }
    /// DoAttach 304B4BC. The tiles come with the next update of the range, not here.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        self.base.attach(b, a, id, dummy);
        state(b, a).ticker.restart();
        let me = a.clone();
        // OnCharacterAttackRangeUpdate 304B7F8.
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            let owner = b.ability(&me).owner.lock(b);
            let Some(owner) = owner.filter(|&id| b.is_character(id) && unit == Some(id)) else {
                return;
            };
            let row = b.attack_ranges().iter().find(|row| row.id == owner);
            if let Some(tiles) = row.map(|row| row.current.to_vec()) {
                state(b, &me).tiles = tiles;
            }
        });
        b.events.listen(AttackTilesUpdated, false, &listener);
        state(b, a).listener = Some(listener);
    }
    /// DoDetach 304B5D8.
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.detach(b, a);
        if let Some(listener) = state(b, a).listener.take() {
            b.events.forget(AttackTilesUpdated, &listener);
        }
        let host = b.ability(a).host;
        b.stop_all_battle_coroutines(host);
        let own = state(b, a);
        own.counts.clear();
        own.tiles.clear();
    }
    /// 304B764.
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        state(b, a).counts.clear();
    }
    /// OnTick 304A864.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        let ticker = &mut state(b, a).ticker;
        if ticker.period > Fp::from(0) && ticker.update(dt) {
            ticker.restart();
            self.own.count(b, a);
        }
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if event != 0 {
            return None;
        }
        let actions = b.basic_actions(a)?;
        b.prepare_shot(a, &actions);
        Some(actions)
    }
}

#[derive(Debug)]
struct CastToRange {
    owner: ActionTargetType,
    name: String,
    active: bool,
    times: (String, i32),
    delay: f32,
}
pub(in crate::parts) fn node(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(CastToRange {
        owner: target(o, "_ownerType")?,
        name: o.word("_abilityName")?.unwrap_or_default(),
        active: o.bool("_useFirstActiveAbility")?,
        times: (
            o.word("_castTimesKey")?.unwrap_or_default(),
            o.whole("_castTimes")?,
        ),
        delay: o.real("_specialRangeCastDelay")?,
    }))
}
impl ActionNode for CastToRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 332D374.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let owner = b.action_target(s, self.owner);
        let Some(owner) = owner.filter(|&id| b.any_unit(id).is_some()) else {
            return false;
        };
        let board = b.board(board);
        let name = board.text("ability_name").unwrap_or(&self.name).to_owned();
        let times = board.int(&self.times.0).unwrap_or(self.times.1);
        let named = node::unit::attached(b, owner, &name, self.active);
        let Some(a) =
            named.filter(|a| !name.is_empty() && b.ability(a).own.find::<State>().is_some())
        else {
            return false;
        };
        cast_to_range(b, &a, times, self.delay);
        true
    }
}
