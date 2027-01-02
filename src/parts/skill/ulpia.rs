//! UlpiaS3CastSkill and DemetrS3CastSkill: a skill that goes on after its owner has moved like a respawn, until it brings the owner back.
use super::*;
use crate::engine::{BlackboardValue as Value, By, PeriodicTimer, Reason};
use crate::stage::GridPosition;

#[derive(Debug, Default)]
struct Keys {
    respawn: String,
    restore: String,
    progress: String,
    col: String,
    row: String,
    located_col: String,
    located_row: String,
    in_place: String,
}
#[derive(Debug)]
struct Ulpia {
    base: Class,
    /// Path of `_restoreAbility`
    ability: i64,
    /// Whether another use of the skill brings the owner back (2A74830), and `_isManuallyDiscardable`.
    again: bool,
    manual: bool,
    /// `_interruptLockKeys` of Demetr
    lock: String,
    keys: Keys,
    /// `_respawnPlaceTokenBuffKey`
    token_buff: Option<String>,
    reset: Blackboard,
    add: Blackboard,
    remove: Blackboard,
}
#[derive(Clone)]
struct Moved {
    class: Arc<Ulpia>,
    /// m_isCharacterResapwn
    respawned: bool,
    timer: Option<PeriodicTimer>,
}
#[derive(Debug)]
struct Respawning(Arc<Ulpia>);

pub(in crate::parts) fn ulpia(d: &mut dyn Fields) -> Result<Class> {
    let base = Arc::new(Suspend::read(d)?);
    let mut own = read(d, base)?;
    own.again = true;
    own.manual = d.truth("_isManuallyDiscardable")?;
    own.token_buff = d.word("_respawnPlaceTokenBuffKey")?;
    Ok(Arc::new(Respawning(Arc::new(own))))
}
/// Without a use of its own, and with a key that keeps an interruption from doing anything.
pub(in crate::parts) fn demetr(d: &mut dyn Fields) -> Result<Class> {
    let mut own = read(d, Arc::new(Cast))?;
    own.lock = d.word("_interruptLockKeys")?.unwrap_or_default();
    Ok(Arc::new(Respawning(Arc::new(own))))
}
fn read(d: &mut dyn Fields, base: Class) -> Result<Ulpia> {
    let mut key = |name| Ok(d.word(name)?.unwrap_or_default());
    let keys = Keys {
        respawn: key("_respawnBBKey")?,
        restore: key("_restoreBBKey")?,
        progress: key("_skillProgressBBKey")?,
        col: key("_colBBKey")?,
        row: key("_rowBBKey")?,
        located_col: key("_locatedColBBKey")?,
        located_row: key("_locatedRowBBKey")?,
        in_place: key("_respawnInPlaceBBKey")?,
    };
    let mut pairs = |name| crate::parts::buff::data_pairs(d, name);
    let (reset, add, remove) = (
        pairs("_resetBlackboard")?,
        pairs("_addRespawnBlackboard")?,
        pairs("_removeRespawnBlackboard")?,
    );
    Ok(Ulpia {
        base,
        ability: super::extra(d, "_restoreAbility")?,
        again: false,
        manual: true,
        lock: String::new(),
        keys,
        token_buff: None,
        reset,
        add,
        remove,
    })
}

fn put(b: &mut Battle, id: Id, key: &str, value: f32) {
    b.shared_data(id).put(key, Value::Number(value));
}
fn moved(b: &mut Battle, id: Id) -> Option<&mut Moved> {
    b.skill_mut(id).state.own.find_mut::<Moved>()
}
fn respawned(b: &Battle, id: Id) -> Option<&Moved> {
    let moved = b.skill(id).state.own.find::<Moved>();
    moved.filter(|moved| moved.respawned)
}
fn take(b: &mut Battle, id: Id) -> bool {
    moved(b, id).is_some_and(|moved| std::mem::take(&mut moved.respawned))
}

impl Ulpia {
    /// 2A7416C, 2A6A644
    fn reset_shared(&self, b: &mut Battle, id: Id) {
        let keys = &self.keys;
        for (key, value) in [
            (&keys.row, -1.),
            (&keys.col, -1.),
            (&keys.progress, 0.),
            (&keys.respawn, 0.),
            (&keys.restore, 0.),
            (&keys.located_col, -1.),
            (&keys.located_row, -1.),
        ] {
            put(b, id, key, value);
        }
        b.shared_data(id).assign(&self.reset);
    }
    /// 2A7454C, 2A6AA6C
    fn respawn(&self, b: &mut Battle, id: Id) -> bool {
        let keys = &self.keys;
        put(b, id, &keys.respawn, 0.);
        let shared = &b.shared(id).board;
        let at = shared
            .int(&keys.located_row)
            .zip(shared.int(&keys.located_col));
        let at = at.map(|(row, col)| GridPosition { row, col });
        let free = at.is_some_and(|at| b.root_tile(id) == Some(at) || self.held(b, id, at));
        if free {
            put(b, id, &keys.restore, 1.);
            // 2A75148, 2A6B574
            let a = super::extra_ability(b, id, self.ability);
            if let Some(a) = a.filter(|a| b.ability(a).attached) {
                b.cast_direct(&a, None, true);
                return true;
            }
        }
        b.suicide(id, true, true);
        false
    }
    /// 2A74750–2A747F0: whether the character on this tile keeps the place.
    fn held(&self, b: &Battle, id: Id, at: GridPosition) -> bool {
        let there = b.map().contains(at).then(|| b.bottom(at)).flatten();
        there.is_some_and(|other| {
            b.character_data(other).linked == b.character(id).card_uid
                || self
                    .token_buff
                    .as_ref()
                    .is_some_and(|key| b.enabled_buffs(other, key, By::Anyone).next().is_some())
        })
    }
    /// 2A74BC4 and 2A74D4C, 2A6AFF0 and 2A6B178
    fn keep_tile(&self, b: &mut Battle, id: Id, keep: bool) {
        let pairs = if keep { &self.add } else { &self.remove };
        b.shared_data(id).assign(pairs);
        b.exclude_from_tile_reset(id, keep);
    }
}

/// UlpiaS3CastSkill.OnOwnerFinish 2A74A24 and that of Demetr 2A6AE50 up to the base, which interrupts the skill (2A512AC).
pub(in crate::parts) fn leaving(b: &mut Battle, id: Id, reason: Reason) {
    if !b.has_skill(id) || b.unit(id).dummy {
        return;
    }
    let Some(class) = moved(b, id).map(|moved| moved.class.clone()) else {
        return;
    };
    if reason == Reason::MoveLikeRespawnSelf {
        let shared = &b.shared(id).board;
        let truth = |key: &str| shared.truth(key).unwrap_or(false);
        let back = truth(&class.keys.restore) && !truth(&class.keys.in_place);
        class.keep_tile(b, id, !back);
        return;
    }
    // 2A74ED4, 2A6B300
    let tokens: Vec<_> = b.token_or_host(id).take(128).collect();
    for token in tokens {
        class.keep_tile(b, token, false);
        b.suicide(token, false, true);
    }
    class.reset_shared(b, id);
}

impl SkillClass for Respawning {
    // 2A73DB4, 2A6A284
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        let done = respawned(b, id)?.timer.map(|timer| timer.progress());
        Some(Fp::from(1) - done.unwrap_or(Fp::from(1)))
    }
    // 2A73E8C, 2A6A360
    fn affecting(&self, b: &Battle, id: Id) -> bool {
        respawned(b, id).is_some() || self.0.base.affecting(b, id)
    }
    /// AssignData 2A73F10 and 2A6A3E8, of which nothing between it and this step reads what it leaves.
    fn init(&self, b: &mut Battle, id: Id) {
        let mut timer = PeriodicTimer::new(b.cooldown(&b.main_skill(id)));
        timer.restart();
        if b.shared(id).last_reason.is_none() {
            self.0.reset_shared(b, id);
        }
        let shared = &b.shared(id).board;
        let respawned = shared.truth(&self.0.keys.respawn).unwrap_or(false);
        if respawned {
            // 3E6EDF8
            let done = Fp::from_float(shared.number(&self.0.keys.progress).unwrap_or(0.));
            let done = done.clamp(Fp::from(0), Fp::from(1));
            timer.remaining = timer.period - done * timer.period;
        }
        let own = &mut b.skill_mut(id).state.own;
        *own = Default::default();
        own.add(Moved {
            class: self.0.clone(),
            respawned,
            timer: Some(timer),
        });
        self.0.base.init(b, id);
    }
    // 2A742CC, 2A6A7A4
    fn born(&self, b: &mut Battle, id: Id) {
        let keys = &self.0.keys;
        if respawned(b, id).is_some() {
            put(b, id, &keys.respawn, 0.);
        } else if b
            .shared(id)
            .board
            .int(&keys.located_row)
            .is_none_or(|row| row == -1)
        {
            let at = b.character(id).tile;
            put(b, id, &keys.located_row, at.row as f32);
            put(b, id, &keys.located_col, at.col as f32);
        }
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        self.0.base.available(b, id)
    }
    // 2A73D34
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        self.0.manual && self.0.base.discardable(b, id)
    }
    fn protected(&self, b: &Battle, id: Id) -> bool {
        self.0.base.protected(b, id)
    }
    // 2A744C0, 2A6A99C
    fn interrupted(&self, b: &mut Battle, id: Id) {
        let locked = b.shared(id).board.truth(&self.0.lock).unwrap_or(false);
        if !locked && take(b, id) {
            self.0.respawn(b, id);
        }
    }
    // 2A74830
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        if !self.0.again || !take(b, id) {
            return self.0.base.use_skill(b, id);
        }
        b.stop_skill(id);
        self.0.respawn(b, id)
    }
    // 2A74904, 2A6AD2C
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        self.0.base.tick(b, id, dt);
        let Some(moved) = moved(b, id).filter(|moved| moved.respawned) else {
            return;
        };
        let timer = moved.timer.as_mut();
        let timer = timer.filter(|timer| timer.period.above(Fp::from(0)));
        if timer.is_some_and(|timer| timer.update(dt)) {
            moved.timer = None;
            b.stop_skill(id);
        }
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        self.0.base.do_cast(b, id, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{CardRef, PlayerSide, Spawn, SpawnResult};
    use crate::stage::prefab::shipped::LEVEL_INPUTS;
    use crate::stage::{GameData, Input, Member, Run};
    use crate::trace::Event;

    /// With the slot of a player, from which her token has its own.
    const ULPIA: u32 = 0x8000_0001;
    const ULPIA_KEY: &str = "char_4145_ulpia";
    const OTHER: u32 = 3;
    const FIRST: GridPosition = GridPosition { row: 3, col: 5 };
    const SECOND: GridPosition = GridPosition { row: 3, col: 3 };

    fn battle(key: &'static str) -> (Battle, CardRef, CardRef) {
        let data = GameData::open("data/gamedata".as_ref()).unwrap();
        let squad = [(key, 2, ULPIA), ("char_201_moeshd", 0, OTHER)];
        let squad = squad.into_iter().map(|(key, skill, card)| Member {
            card,
            character: key.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            skin: None,
            module: None,
        });
        let input = Input {
            squad: squad.collect(),
            ..Default::default()
        };
        let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
        let mut b = Battle::new(0);
        b.record_trace();
        b.start_game(run.into());
        let [one, two] = [ULPIA, OTHER].map(|n| b.find_card(PlayerSide::Default, n).unwrap());
        (b, one, two)
    }
    fn place(b: &mut Battle, card: CardRef, at: GridPosition) -> Id {
        let spawn = Spawn {
            free: true,
            ..Default::default()
        };
        let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card, at, 3, spawn) else {
            panic!("{at:?}")
        };
        frames(b, 60);
        id
    }
    fn frames(b: &mut Battle, count: u32) {
        for _ in 0..count {
            b.on_tick(|_, _| {});
        }
    }
    fn ulpia(b: &Battle) -> Option<Id> {
        let mut all = b
            .operators()
            .filter(|(_, m)| m.character != "char_201_moeshd");
        all.find(|&(id, _)| b.alive(id)).map(|(id, _)| id)
    }
    fn shared(b: &Battle, id: Id, key: &str) -> Option<f32> {
        b.shared(id).board.number(key)
    }
    /// What RespawnCharacter does after the throw, with half of the skill gone.
    fn throw(b: &mut Battle, id: Id) -> Id {
        put(b, id, "ulpia_respawn", 1.);
        put(b, id, "ulpia_skill_progress", 0.5);
        let done = b.move_like_respawn(id, SECOND, 1, false, false);
        let SpawnResult::Succeeded(Some(id)) = done else {
            panic!("no respawn")
        };
        id
    }

    /// Casts until she stands on another tile.
    fn cast(b: &mut Battle, id: Id) -> Id {
        let (first, full) = (b.root_tile(id), b.unit(id).sp.max);
        b.unit_mut(id).sp.set(Fp::from(full));
        let class = b.skill(id).class.clone();
        assert!(class.use_skill(b, id));
        for _ in 0..300 {
            frames(b, 1);
            let id = ulpia(b).unwrap();
            if b.root_tile(id) != first {
                return id;
            }
        }
        panic!("still there")
    }

    /// 2A74404 remembers the first place, 2A74130 the progress, and the timer brings the owner back to the token
    /// that the throw has left there (3371C44).
    #[test]
    fn ulpia_returns_to_the_first_place_when_the_rest_of_the_skill_is_over() {
        let (mut b, card, _) = battle(ULPIA_KEY);
        let id = place(&mut b, card, FIRST);
        assert_eq!(shared(&b, id, "ulpia_located_row"), Some(3.));
        assert_eq!(shared(&b, id, "ulpia_located_col"), Some(5.));
        assert!(!b.skill_affecting(id));
        let id = cast(&mut b, id);
        let there = b.root_tile(id).unwrap();
        assert_ne!(there, FIRST);
        let token = b.bottom(FIRST).expect("her token");
        assert_eq!(b.character_data(token).linked, b.character(id).card_uid);
        assert_eq!(shared(&b, id, "ulpia_keep_tile_option"), Some(1.));
        assert!(b.skill_affecting(id));
        frames(&mut b, 60);
        // 2A743B4: only the respawn itself is over, not the place that it left.
        assert_eq!(shared(&b, id, "ulpia_respawn"), Some(0.));
        assert_eq!(shared(&b, id, "ulpia_located_col"), Some(5.));
        let left = b.skill_progress(id) * b.cooldown(&b.main_skill(id));
        assert!(left.above(Fp::from(20)) && Fp::from(25).above(left));
        frames(&mut b, (left.as_float() * 30.) as u32 - 2);
        assert_eq!(ulpia(&b), Some(id));
        assert!(b.skill_affecting(id));
        frames(&mut b, 90);
        let back = ulpia(&b).expect("back on the first tile");
        assert_eq!(b.root_tile(back), Some(FIRST));
        assert!(!b.skill_affecting(back) && !b.alive(token));
    }

    /// 31CA97C: the respawn takes the slot of the buff of which the next nodes run, and her token still comes.
    /// 274D738: this buff has started, so that who gave it gets none.
    #[test]
    fn monstr_leaves_her_token_after_the_respawn_has_taken_the_slot_of_the_buff() {
        let (mut b, card, _) = battle("char_4179_monstr");
        let at = GridPosition { row: 4, col: 3 };
        let id = place(&mut b, card, at);
        // She changes places with her token.
        let there = GridPosition { row: 3, col: 4 };
        let token = b.find_card(PlayerSide::Default, 0x4000_0001).unwrap();
        place(&mut b, token, there);
        let old = b.instance_uid(id);
        let id = cast(&mut b, id);
        assert_eq!(b.root_tile(id), Some(there));
        let token = b.bottom(at).expect("her token");
        assert_eq!(b.character_data(token).linked, b.character(id).card_uid);
        let none = Event::BuffOn { uid: old, buff: 0 };
        assert!(b.trace().unwrap().iter().any(|r| r.event == none));
    }

    /// 2A74798 and 2A747F0: somebody else on the first tile, without the buff of a token, takes the place.
    #[test]
    fn ulpia_dies_when_somebody_else_stands_on_the_first_place() {
        for taken in [true, false] {
            let (mut b, card, other) = battle(ULPIA_KEY);
            let id = place(&mut b, card, FIRST);
            let id = throw(&mut b, id);
            frames(&mut b, 60);
            if taken {
                place(&mut b, other, FIRST);
            } else {
                // The same with a free tile, which has nobody who keeps it: only the own token does.
                assert_eq!(b.bottom(FIRST), None);
            }
            b.stop_skill(id);
            assert!(!b.alive(id));
        }
    }

    /// 2A74A24: a death forgets the place, a move does not.
    #[test]
    fn ulpia_forgets_the_place_when_the_deployment_ends() {
        let (mut b, card, _) = battle(ULPIA_KEY);
        let id = place(&mut b, card, FIRST);
        put(&mut b, id, "ulpia_restore", 1.);
        b.unit_mut(id).dummy = true;
        leaving(&mut b, id, Reason::Withdraw);
        assert_eq!(shared(&b, id, "ulpia_located_col"), Some(5.));
        b.unit_mut(id).dummy = false;
        leaving(&mut b, id, Reason::MoveLikeRespawnSelf);
        assert_eq!(shared(&b, id, "ulpia_located_col"), Some(5.));
        assert_eq!(shared(&b, id, "ulpia_keep_tile_option"), Some(0.));
        put(&mut b, id, "ulpia_respawn_in_place", 1.);
        leaving(&mut b, id, Reason::MoveLikeRespawnSelf);
        assert_eq!(shared(&b, id, "ulpia_keep_tile_option"), Some(1.));
        leaving(&mut b, id, Reason::Withdraw);
        for (key, want) in [
            ("ulpia_located_col", -1.),
            ("ulpia_located_row", -1.),
            ("ulpia_restore", 0.),
            ("ulpia_keep_tile_option", 0.),
        ] {
            assert_eq!(shared(&b, id, key), Some(want), "{key}");
        }
    }

    const DEMETR: &str = "char_4037_demetr";
    /// Without an enemy, to which she would fly and leave her token on the first place.
    fn alone(b: &mut Battle, count: u32) {
        for _ in 0..count {
            let enemies: Vec<_> = b.enemies().map(|(id, _)| id).collect();
            for id in enemies {
                b.suicide(id, true, true);
            }
            frames(b, 1);
        }
    }
    /// She has moved like a respawn, with half of the skill gone, and her token holds the first place or does not.
    fn demetr(held: bool) -> (Battle, Id) {
        let (mut b, card, _) = battle(DEMETR);
        let id = place(&mut b, card, FIRST);
        assert_eq!(shared(&b, id, "demetr_located_col"), Some(5.));
        assert!(!b.skill_affecting(id));
        put(&mut b, id, "demetr_respawn", 1.);
        put(&mut b, id, "demetr_s3_progress", 0.5);
        let done = b.move_like_respawn(id, SECOND, 1, false, false);
        let SpawnResult::Succeeded(Some(id)) = done else {
            panic!("no respawn")
        };
        assert_eq!(b.bottom(FIRST), None);
        if held {
            let token = b.token_card(id).expect("her token");
            place(&mut b, token, FIRST);
        } else {
            alone(&mut b, 60);
        }
        (b, id)
    }

    /// 2A6A7A4 to 2A6AD2C: the rest of the skill is what is left of the timer, and its end brings her back.
    #[test]
    fn demetr_returns_only_where_her_token_is_and_not_while_she_is_locked() {
        for (held, locked) in [(true, false), (false, false), (true, true)] {
            let (mut b, id) = demetr(held);
            assert!(b.skill_affecting(id));
            assert_eq!(shared(&b, id, "demetr_respawn"), Some(0.));
            assert_eq!(shared(&b, id, "demetr_located_col"), Some(5.));
            let left = (b.skill_progress(id) * b.cooldown(&b.main_skill(id))).as_float();
            assert!((12.0..15.0).contains(&left), "{left}");
            put(
                &mut b,
                id,
                "demetr_interrupt_lock",
                f32::from(u8::from(locked)),
            );
            alone(&mut b, (left * 30.) as u32 - 2);
            assert!(b.alive(id) && b.skill_affecting(id));
            assert_eq!(shared(&b, id, "demetr_restore"), Some(0.));
            alone(&mut b, 4);
            assert_eq!(b.alive(id), held);
            if locked {
                // 2A6ADFC: the timer is over for good, she stays as she is.
                assert!(b.skill_affecting(id));
                assert_eq!(shared(&b, id, "demetr_restore"), Some(0.));
            } else if held {
                assert_eq!(shared(&b, id, "demetr_restore"), Some(1.));
                let a = super::super::extra_ability(&b, id, 2660647247979046267).unwrap();
                assert_eq!(b.ability(&a).meta.name.as_ref(), "RespawnEnd");
                assert!(b.ability(&a).cast.active);
            }
        }
    }

    /// 2A6AE50: her token goes with her, and the next deployment starts with nothing of this one.
    #[test]
    fn demetr_forgets_the_place_when_the_deployment_ends() {
        let (mut b, id) = demetr(true);
        let token = b.bottom(FIRST).unwrap();
        // The patch of the skill has put 1 there.
        assert_eq!(shared(&b, id, "demetr_respawn_in_place"), Some(1.));
        put(&mut b, id, "demetr_respawn_in_place", 0.);
        put(&mut b, id, "demetr_restore", 1.);
        leaving(&mut b, id, Reason::MoveLikeRespawnSelf);
        assert_eq!(shared(&b, id, "respawn_keep_tile_option"), Some(0.));
        put(&mut b, id, "demetr_respawn_in_place", 1.);
        leaving(&mut b, id, Reason::MoveLikeRespawnSelf);
        assert_eq!(shared(&b, id, "respawn_keep_tile_option"), Some(1.));
        assert!(b.alive(token));
        leaving(&mut b, id, Reason::Withdraw);
        assert!(!b.alive(token));
        for (key, want) in [
            ("demetr_located_col", -1.),
            ("demetr_restore", 0.),
            ("respawn_keep_tile_option", 0.),
        ] {
            assert_eq!(shared(&b, id, key), Some(want), "{key}");
        }
    }
}
