//! The listeners that give buffs to whoever is on a tile of their ability.
use super::{Part, casted_times, own, own_mut};
use crate::engine::action::BoardRef;
use crate::engine::{
    BattleController as B, BlackboardValue::Number, BuffId, By, InstanceId as Id, TargetOptions,
    Validator, ability::BuffList,
};
use crate::entity::{AbilityPtr, AbilityRef, BattleSide, States};
use crate::parts::ability::read::Row;
use crate::read::{Result, Unused};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

type Me<'a> = (&'a AbilityRef, usize);
type Read = fn(&mut Row<'_>) -> Result<Arc<dyn Part>>;
pub(crate) const GIVERS: &[(&str, Read)] = &[
    ("BuffToEnemyTileListener", |r| {
        // Those that are gone count for nothing (3155220).
        r.ignore(Unused::Battle, &["_pruneInvalidBuffsBeforeApply"]);
        Ok(Arc::new(ToEnemies {
            check: r.validator("_targetValidator")?,
            cast: r.buffs("_buffsWhenCasted")?,
            enter: r.buffs("_buffsWhenEnemyEnter")?,
            leave: r.buffs("_buffsWhenEnemyLeave")?,
            until_detached: r.truth("_clearBuffWhenAbilityDetached")?,
            until_removed: r.truth("_clearBuffWhenTileListenerRemoved")?,
            until_left: r.truth("_clearEnterBuffWhenEnemyLeave")?,
        }))
    }),
    ("BuffToCharacterTileListener", |r| {
        Ok(Arc::new(ToCharacters {
            check: r.validator("_targetValidator")?,
            cast: r.buffs("_buffsWhenCasted")?,
            buffs: r.buffs("_buffs")?,
            takes: r.words("_whiteListBuffKeys")?,
            until_detached: r.truth("_clearBuffWhenAbilityDetached")?,
            until_removed: r.truth("_clearBuffWhenTileListenerRemoved")?,
            solid: r.truth("_useBlackList")?,
            all: r.truth("_includeAllBuildSlots")?,
        }))
    }),
];

/// m_buffs, each with whether it came as an enemy entered, and m_blackboard.
#[derive(Clone)]
struct Given {
    /// Of the owner when the ability got its data (315312C, 3154804).
    side: BattleSide,
    board: BoardRef,
    buffs: Vec<(BuffId, bool)>,
}
fn given(b: &mut B, a: &AbilityRef) -> States {
    let mut own = States::default();
    own.add(Given {
        side: b.unit(b.ability_owner(a)).side,
        board: b.boards.insert(Default::default()),
        buffs: vec![],
    });
    own
}
/// Whether the validator, if there is one, takes `id`. It goes by the side in [`Given`].
fn takes(b: &mut B, me: Me<'_>, v: Option<&Validator>, id: Id) -> bool {
    let Some(v) = v else { return true };
    let (side, owner) = (own::<Given>(b, me).side, b.ability(me.0).owner);
    let bind = |b: &B, data| Some(TargetOptions::bind_from(data, b, side, owner));
    let mut checks = std::mem::take(&mut b.ability_mut(me.0).validators);
    let result = b.checks_take(v, &mut checks, &bind, owner.lock(b), id, false);
    b.ability_mut(me.0).validators = checks;
    result
}
/// The common part of 3154FCC and 31539A4.
fn give(b: &mut B, me: Me<'_>, buffs: &BuffList, id: Id, entered: bool) {
    let a = me.0;
    let times = b.root_tile(id).and_then(|g| casted_times(b, a, g));
    let Some(times) = times.filter(|&n| n > 0) else {
        return;
    };
    let extra = own::<Given>(b, me).board.clone();
    b.write(Some(&extra), "casted_times", Number(times as f32));
    let (owner, board) = (b.ability(a).owner.lock(b), b.ability(a).board.clone());
    let by = AbilityPtr::new(b, a);
    for data in buffs.iter() {
        let new = b.new_buff_from_boards(id, owner, data, &board, Some(&extra), Some(&by));
        if let Some(new) = new {
            let mut all = std::mem::take(&mut own_mut::<Given>(b, me).buffs);
            all.retain(|&(buff, _)| b.has_buff(buff));
            all.push((new, entered));
            own_mut::<Given>(b, me).buffs = all;
        }
    }
}
fn owner_lives(b: &B, a: &AbilityRef) -> bool {
    b.ability(a).owner.lock(b).is_some_and(|id| b.alive(id))
}
/// Ends those that `ends` names, from the last to the first.
fn end(b: &mut B, me: Me<'_>, ends: impl Fn(&B, BuffId, bool) -> bool) {
    for n in (0..own::<Given>(b, me).buffs.len()).rev() {
        let Some(&(buff, entered)) = own::<Given>(b, me).buffs.get(n) else {
            continue;
        };
        if b.has_buff(buff) && ends(b, buff, entered) {
            b.mark_finish(buff, true);
            own_mut::<Given>(b, me).buffs.retain(|own| own.0 != buff);
        }
    }
}
/// _RemoveAttachedBuffs 3154A20 and 3153324, from the first on.
fn detach(b: &mut B, me: Me<'_>, ends: impl Fn(bool) -> bool) {
    for (buff, entered) in std::mem::take(&mut own_mut::<Given>(b, me).buffs) {
        if ends(entered) {
            b.mark_finish(buff, true);
        }
    }
}

#[derive(Debug)]
struct ToEnemies {
    check: Option<Validator>,
    cast: BuffList,
    enter: BuffList,
    leave: BuffList,
    until_detached: bool,
    until_removed: bool,
    until_left: bool,
}
impl ToEnemies {
    /// _BuffToEnemy 3154FCC
    fn give(&self, b: &mut B, me: Me<'_>, buffs: &BuffList, id: Id, entered: bool) {
        if !buffs.is_empty() && owner_lives(b, me.0) && takes(b, me, self.check.as_ref(), id) {
            give(b, me, buffs, id, entered);
        }
    }
    /// _BuffToEnemyOnEnter 31557EC: not to one that still has some of it, if they go as it leaves.
    fn enter(&self, b: &mut B, me: Me<'_>, id: Id) {
        let has =
            |&(buff, entered): &(BuffId, bool)| entered && buff.target == id && b.has_buff(buff);
        if !(self.until_left && own::<Given>(b, me).buffs.iter().any(has)) {
            self.give(b, me, &self.enter, id, true);
        }
    }
}
impl Part for ToEnemies {
    fn check(&self) -> Option<&Validator> {
        self.check.as_ref()
    }
    fn state(&self, b: &mut B, a: &AbilityRef) -> States {
        given(b, a)
    }
    fn refreshed(&self, b: &mut B, me: Me<'_>, g: Grid) {
        let here = b.enemies_on(g).to_vec();
        for id in here {
            self.enter(b, me, id);
        }
    }
    fn casted(&self, b: &mut B, me: Me<'_>, g: Grid) {
        let here = b.enemies_on(g).to_vec();
        for id in here {
            self.give(b, me, &self.cast, id, false);
        }
    }
    /// 31558D4 and 31559BC
    fn crossing(&self, b: &mut B, me: Me<'_>, id: Id, entered: bool) {
        if !b.is_enemy(id) {
            return;
        }
        if entered {
            return self.enter(b, me, id);
        }
        // _TryClearEnterBuffs 3155AC4 looks at the tile beneath it.
        if self.until_left && casted_times(b, me.0, b.grid(id)).is_none_or(|n| n < 1) {
            end(b, me, |_, buff, entered| entered && buff.target == id);
        }
        self.give(b, me, &self.leave, id, false);
    }
    /// 3155EFC
    fn removed(&self, b: &mut B, me: Me<'_>, g: Grid) {
        if self.until_removed || self.until_left {
            end(b, me, |b, buff, entered| {
                (self.until_removed || entered) && b.root_tile(buff.target) == Some(g)
            });
        }
    }
    /// 31548A0
    fn detached(&self, b: &mut B, me: Me<'_>) {
        detach(b, me, |entered| {
            self.until_detached || self.until_left && entered
        });
    }
}

#[derive(Debug)]
struct ToCharacters {
    check: Option<Validator>,
    cast: BuffList,
    buffs: BuffList,
    /// Who has one of these is not checked.
    takes: Vec<String>,
    until_detached: bool,
    until_removed: bool,
    /// Without devices that others can stand on.
    solid: bool,
    all: bool,
}
impl ToCharacters {
    /// _BuffToCharacter 31539A4, _IsTargetInvalidated 3153D4C and _CheckTargetInBlackList 3153EF8.
    fn give(&self, b: &mut B, me: Me<'_>, buffs: &BuffList, id: Id) {
        let has = |key: &String| b.enabled_buffs(id, key, By::Anyone).next().is_some();
        if buffs.is_empty()
            || !owner_lives(b, me.0)
            || !self.takes.iter().any(has) && !takes(b, me, self.check.as_ref(), id)
        {
            return;
        }
        let token = b.character_data(id).token.as_ref();
        if !(self.solid && token.is_some_and(|token| token.no_tile_buff)) {
            give(b, me, buffs, id, false);
        }
    }
    /// _BuffToCharactersOnTile 315358C
    fn give_on(&self, b: &mut B, me: Me<'_>, buffs: &BuffList, g: Grid) {
        let all: Vec<_> = if self.all {
            b.occupants(g).collect()
        } else {
            b.bottom(g).into_iter().collect()
        };
        for id in all {
            self.give(b, me, buffs, id);
        }
    }
}
impl Part for ToCharacters {
    fn check(&self) -> Option<&Validator> {
        self.check.as_ref()
    }
    fn state(&self, b: &mut B, a: &AbilityRef) -> States {
        given(b, a)
    }
    fn refreshed(&self, b: &mut B, me: Me<'_>, g: Grid) {
        self.give_on(b, me, &self.buffs, g);
    }
    fn casted(&self, b: &mut B, me: Me<'_>, g: Grid) {
        self.give_on(b, me, &self.cast, g);
    }
    fn located(&self, b: &mut B, me: Me<'_>, id: Id) {
        self.give(b, me, &self.buffs, id);
    }
    /// 31540BC
    fn removed(&self, b: &mut B, me: Me<'_>, g: Grid) {
        if self.until_removed {
            end(b, me, |b, buff, _| b.root_tile(buff.target) == Some(g));
        }
    }
    /// 31531C0
    fn detached(&self, b: &mut B, me: Me<'_>) {
        detach(b, me, |_| self.until_detached);
    }
}
