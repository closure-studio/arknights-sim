//! WangS3CastSkillWithLimitTimes 2A75698–2A759A4: it also ends as soon as no stone is left to place.
use super::*;
use crate::parts::ability::stone::{clear_requests, is_building};

#[derive(Debug)]
struct Stones {
    base: Ammo,
    /// Path of `_ctrlAbility`
    ability: i64,
    /// `_bulletDiscardCntKey`
    key: String,
}
/// m_delayToCheckStopSkill.
#[derive(Clone, Default)]
struct Delay(i32);

pub(in crate::parts) fn stones(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Stones {
        base: fields(d, None)?,
        ability: extra(d, "_ctrlAbility")?,
        key: d.word("_bulletDiscardCntKey")?.unwrap_or_default(),
    }))
}
impl Stones {
    fn control(&self, b: &Battle, id: Id) -> AbilityRef {
        extra_ability(b, id, self.ability).expect("checked by the loader")
    }
    /// OnDiscard 2A75870
    fn told(&self, b: &mut Battle, id: Id) {
        let left = b.skill(id).state.own.get::<Ammunition>().remaining(b);
        if left < 1 {
            return;
        }
        let board = Arc::make_mut(&mut b.skill_mut(id).board);
        board.put(&self.key, BlackboardValue::Number(left as f32));
        let source = crate::entity::AbilityPtr::new(b, &b.main_skill(id));
        discard_buffs(b, id, Some(&source));
    }
    fn stop(&self, b: &mut Battle, id: Id) -> bool {
        self.base.discard_rest(b, id, |b| self.told(b, id))
    }
}
impl SkillClass for Stones {
    fn init(&self, b: &mut Battle, id: Id) {
        self.base.init(b, id);
        b.skill_mut(id).state.own.add(Delay::default());
    }
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        self.base.progress(b, id)
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        self.base.available(b, id)
    }
    fn cast_finish(&self, b: &mut Battle, id: Id, a: &AbilityRef, r: FinishReason, reset: bool) {
        self.base.cast_finish(b, id, a, r, reset);
    }
    fn before(&self, b: &mut Battle, id: Id, channel: Channel, a: &AbilityRef) -> bool {
        self.base.before(b, id, channel, a)
    }
    fn discardable(&self, b: &Battle, id: Id) -> bool {
        self.base.discardable(b, id)
    }
    /// 2A75698
    fn use_skill(&self, b: &mut Battle, id: Id) -> bool {
        b.skill_mut(id).state.own.get_mut::<Delay>().0 = 1;
        if self.base.discard && b.skill_affecting(id) {
            return self.stop(b, id);
        }
        self.base.use_skill(b, id)
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        self.base.do_cast(b, id, state)
    }
    /// 2A75720
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        self.base.tick(b, id, dt);
        if !b.skill_affecting(id) {
            return;
        }
        let delay = &mut b.skill_mut(id).state.own.get_mut::<Delay>().0;
        if *delay >= 1 {
            *delay -= 1;
            return;
        }
        // 2A75438
        let card = b.related_card(id, true);
        let card = card.filter(|&card| b.card_data(card).is_token());
        let more = card
            .is_some_and(|card| b.card(card).stock != 0 || is_building(b, &self.control(b, id)));
        if !more {
            self.stop(b, id);
        }
    }
    /// OnSkillEnd 2A759A4
    fn ended(&self, b: &mut Battle, id: Id) {
        self.base.ended(b, id);
        clear_requests(b, &self.control(b, id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::node::event_tests::token_projectile::deploy;
    use crate::stage::GridPosition;

    fn advance(b: &mut Battle, frames: u32) {
        for _ in 0..frames {
            b.on_tick(|_, _| {});
        }
    }
    /// 2A75720 with the shipped third skill of 望: it goes on while her card has a token, or while a stone still
    /// comes after the last one, and what it has left of its `trigger_time` 20 goes to the card (2A75870).
    #[test]
    fn the_skill_ends_with_the_last_token_and_the_last_stone() {
        let (mut b, id, how) = deploy("char_2027_wang", 2);
        advance(&mut b, 45);
        let cost = Fp::from(b.unit(id).sp.max);
        b.unit_mut(id).sp.set(cost);
        assert!(b.op_trig_skill(id, false, false));
        advance(&mut b, 60);
        assert!(b.skill_affecting(id));
        let card = b.token_card(id).unwrap();
        let mut idle = b.clone();
        idle.card_mut(card).stock = 0;
        // The counter is spent in this tick, and the next one finds that.
        advance(&mut idle, 2);
        assert!(!idle.skill_affecting(id));
        assert_eq!(idle.skill(id).board.int("ammo_cnt"), Some(20));

        // The first stones of the skill go, so that the cells beside the token are free. 望 is on the fourth.
        for cell in b.all_tiles() {
            (0..3).for_each(|kind| b.clear_stone(kind, cell));
        }
        let at = GridPosition { row: 3, col: 5 };
        let spawned = b.spawn_card(card, at, 1, how);
        assert!(matches!(
            spawned,
            crate::engine::SpawnResult::Succeeded(Some(_))
        ));
        let ctrl = b.unit(id).parts[b.skill(id).extra[0].0].clone();
        let mut waited = 0;
        while !is_building(&b, &ctrl) {
            waited += 1;
            assert!(waited < 60, "nothing is built");
            advance(&mut b, 1);
        }
        b.card_mut(card).stock = 0;
        while is_building(&b, &ctrl) {
            assert!(b.skill_affecting(id));
            waited += 1;
            assert!(waited < 200, "it never ends");
            advance(&mut b, 1);
        }
        advance(&mut b, 2);
        assert!(!b.skill_affecting(id));
        for (row, col) in [(3, 5), (3, 6), (2, 5), (3, 4)] {
            assert!(!b.stone_markable(GridPosition { row, col }));
        }
        // Two of the three marks count: the first is free (3121454).
        assert_eq!(b.skill(id).board.int("ammo_cnt"), Some(18));
    }
}
