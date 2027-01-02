//! Chen3S2CastSkill: after she has moved like a respawn, a buff of its own shows how long the skill still acts.
use super::*;

#[derive(Debug)]
struct Redeploy {
    /// Path of `_redeployAbility`
    ability: i64,
    /// `_respawnBlackboardKey`
    key: String,
}
pub(in crate::parts) fn chen3(d: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Redeploy {
        ability: extra(d, "_redeployAbility")?,
        key: d.word("_respawnBlackboardKey")?.unwrap_or_default(),
    }))
}
impl Redeploy {
    /// 2A69774
    fn acting(&self, b: &Battle, id: Id) -> Option<AbilityRef> {
        let a = extra_ability(b, id, self.ability)?;
        (b.ability(&a).attached && b.affecting(&a)).then_some(a)
    }
}
impl SkillClass for Redeploy {
    // 2A69698
    fn progress(&self, b: &Battle, id: Id) -> Option<Fp> {
        let a = self.acting(b, id)?;
        Some(Fp::from(1) - b.ability(&a).cooldown.progress())
    }
    // 2A69828
    fn affecting(&self, b: &Battle, id: Id) -> bool {
        self.acting(b, id).is_some() || Cast.affecting(b, id)
    }
    // 2A698B0
    fn born(&self, b: &mut Battle, id: Id) {
        let count = b.shared(id).board.int(&self.key);
        if count.is_none_or(|count| count < 1) {
            return;
        }
        if let Some(a) = extra_ability(b, id, self.ability) {
            b.cast_on(&a, Some(id), None, true);
        }
    }
    fn available(&self, b: &mut Battle, id: Id) -> bool {
        Cast.available(b, id)
    }
    fn tick(&self, b: &mut Battle, id: Id, dt: Fp) {
        Cast.tick(b, id, dt);
    }
    fn do_cast(&self, b: &mut Battle, id: Id, state: bool) -> bool {
        Cast.do_cast(b, id, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{BlackboardValue, By, PlayerSide, Spawn, SpawnResult};
    use crate::stage::prefab::shipped::LEVEL_INPUTS;
    use crate::stage::{GameData, GridPosition, Input, Member, Run};

    /// 2A698B0: only a deployment that follows her own move casts it, and it lasts as long as the skill says.
    #[test]
    fn chen3_has_her_buff_after_a_respawn_only() {
        let data = GameData::open("data/gamedata".as_ref()).unwrap();
        let member = Member {
            card: 1,
            character: "char_1050_chen3".into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 1,
            skill_level: 7,
            skin: None,
            module: None,
        };
        let input = Input {
            squad: vec![member],
            ..Default::default()
        };
        let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
        for (count, given) in [(None, 0), (Some(0.), 0), (Some(1.), 1)] {
            let mut b = Battle::new(0);
            b.start_game(run.clone().into());
            let card = b.find_card(PlayerSide::Default, 1).unwrap();
            if let Some(count) = count {
                let value = BlackboardValue::Number(count);
                b.card_board(card).put("chen3_respawn", value);
            }
            let free = Spawn {
                free: true,
                ..Default::default()
            };
            let at = GridPosition { row: 3, col: 5 };
            let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card, at, 3, free) else {
                panic!("not deployed")
            };
            let mut step = |frames| {
                for _ in 0..frames {
                    b.on_tick(|_, _| {});
                }
                let buffs = b
                    .enabled_buffs(id, "chen3_s2[respawn_buff]", By::Anyone)
                    .count();
                assert_eq!(b.skill_affecting(id), buffs == 1);
                (buffs, b.skill_progress(id).as_float())
            };
            let (now, left) = step(90);
            assert_eq!(now, given, "{count:?}");
            if given == 1 {
                assert!((0.45..0.55).contains(&left), "{left}");
            }
            // The skill lasts six seconds.
            assert_eq!(step(120).0, 0);
        }
    }
}
