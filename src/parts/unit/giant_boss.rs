//! Torappu.Battle.EnemyGiantBoss (cs 487586): it can wait for others to leave, and then for some time, before it
//! is born. The bars and the avatar beside it are for the eye.
use super::enemy::EnemyClass;
use crate::engine::event_pool::Told;
use crate::engine::{
    BattleController, BattleEvent, Direct, Fp, InstanceId, Listener, Reason, UnitClass,
};
use crate::read::Rule::Enemies;
use crate::read::{Fields, Result, Unused};
use crate::stage::squad::Member;
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct GiantBoss {
    /// `_delayToAppear`.
    delay: f32,
    /// `_tokenToSpawn`, if it puts that on each tile where it is born.
    token: Option<Member>,
}

/// SharedConsts.Direction.LEFT.
const LEFT: u8 = 3;

/// What is left of its wait.
#[derive(Clone)]
struct Wait {
    /// m_delayToAppear and m_delayToAppearRemain.
    delay: Fp,
    left: Fp,
    /// m_delayToWaitOtherFinish.
    others: i32,
    listener: Option<Listener>,
}

impl GiantBoss {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        let shown = &[
            "_lockHudPosition",
            "_bossHudOffset",
            "_bossHudScale",
            "_bossAvatarOffset",
            "_bossAvatarSize",
            "_hideAvatarBackground",
            "_enableSpSliderWarning",
            "_hudDelayToAppear",
            "_hideHpSlider",
            "_hideSpSlider",
            "_giantBossInfoType",
        ];
        d.ignore(Unused::Battle, shown);
        // _DoBorn 2BA3584: without the effect it looks at no tile.
        let token = if d.word("_locateTileEffectKey")?.is_some() {
            token(d, "favorBattlePhase")?
        } else {
            d.ignore(Unused::Native, &["_tokenToSpawn"]);
            None
        };
        Ok(Arc::new(Self {
            delay: d.real("_delayToAppear")?,
            token,
        }))
    }
}

/// An AdvancedCharacterInst, unless it names nobody (get_isValid 4429B6C).
pub(in crate::parts) fn token(
    d: &mut (impl Fields + ?Sized),
    favor: &'static str,
) -> Result<Option<Member>> {
    let mut own = None;
    d.below("_tokenToSpawn", &mut |d| {
        let mut inst = None;
        d.below("inst", &mut |d| {
            let Some(character) = d.word("characterKey")? else {
                let others = &["level", "phase", favor, "potentialRank"];
                d.ignore(Unused::Native, others);
                return Ok(());
            };
            if d.whole(favor)? != 0 {
                d.reject(favor, Enemies("require a token without trust"));
            }
            let phase = d.number("phase", &[("PHASE_0", 0), ("PHASE_1", 1), ("PHASE_2", 2)])?;
            let nonnegative = Enemies("require a nonnegative number");
            let phase = usize::try_from(phase).map_err(|_| d.reject("phase", nonnegative))?;
            let potential = u32::try_from(d.whole("potentialRank")?)
                .map_err(|_| d.reject("potentialRank", nonnegative))?;
            inst = Some(Member {
                card: 0,
                character,
                phase,
                level: d.whole("level")?,
                favor: 0,
                potential,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            });
            Ok(())
        })?;
        d.ignore(Unused::Battle, &["skinId", "showSpIllust"]);
        let Some(mut inst) = inst else {
            let others = &[
                "skillIndex",
                "mainSkillLvl",
                "tmplId",
                "overrideSkillBlackboard",
                "overrideTalents",
                "uniEquipIds",
                "masterInfos",
            ];
            d.ignore(Unused::Native, others);
            return Ok(());
        };
        inst.skill = d.whole("skillIndex")?;
        let level = d.whole("mainSkillLvl")?;
        inst.skill_level = if inst.skill < 0 { 0 } else { level };
        let plain = Enemies("require a token as its table has it");
        if d.word("tmplId")?.is_some() {
            d.reject("tmplId", plain);
        }
        if !d.words("uniEquipIds")?.is_empty() {
            d.reject("uniEquipIds", plain);
        }
        // Its class has no serialized field, so that no prefab can have anything there.
        d.ignore(Unused::Native, &["overrideSkillBlackboard"]);
        for list in ["overrideTalents", "masterInfos"] {
            d.each(list, &mut |d| Err(d.reject("", plain)))?;
        }
        own = Some(inst);
        Ok(())
    })?;
    Ok(own)
}

fn wait(battle: &BattleController, id: InstanceId) -> &Wait {
    battle.unit(id).own.get()
}
fn wait_mut(battle: &mut BattleController, id: InstanceId) -> &mut Wait {
    battle.unit_mut(id).own.get_mut()
}

impl GiantBoss {
    /// _DoBorn 2BA34B4. The effect at each tile is for the eye.
    fn bear(&self, battle: &mut BattleController, id: InstanceId) {
        EnemyClass.bear_unit(battle, id);
        let Some(token) = &self.token else {
            return;
        };
        let squad = &battle.running_game().run.squad;
        let data = squad.iter().position(|own| own.member == *token);
        let data = data.expect("a run loads the token of each enemy");
        for tile in battle.located_tiles(id) {
            // Whatever has its key can stay.
            let there = battle
                .bottom(tile)
                .map(|own| &battle.character_data(own).member);
            if there.is_some_and(|own| own.character == token.character) {
                continue;
            }
            battle.clear_characters(tile);
            let side = battle.unit(id).side;
            let options = Direct {
                allegiance: Some(side),
                ..Default::default()
            };
            let player = battle.unit(id).player_side;
            battle.create_runtime_instance(data, tile, LEFT, player, options);
        }
    }

    /// _DoDelayAppear 2BA3C18.
    fn appear(&self, battle: &mut BattleController, id: InstanceId) {
        battle.show_object(id, true); // 2BA3C98, before UnregisterUnit
        battle.unregister_unit(id);
        self.bear(battle, id);
        if let Some(data) = battle.enemy(id).spec.sp {
            battle.unit_mut(id).start_sp(&data);
        }
    }
}

impl UnitClass for GiantBoss {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn token(&self) -> Option<&Member> {
        self.token.as_ref()
    }
    fn is_giant_boss(&self, _: &BattleController, _: InstanceId) -> bool {
        true
    }

    /// 2BA25F8.
    fn alive(&self, battle: &BattleController, id: InstanceId) -> bool {
        wait(battle, id).left > Fp::from(0) || EnemyClass.alive(battle, id)
    }
    /// 2BA258C.
    fn max_es(&self, battle: &BattleController, id: InstanceId) -> Fp {
        battle.unit(id).max_hp()
    }

    /// 2BA3114.
    fn init_unit(&self, battle: &mut BattleController, id: InstanceId, dummy: bool) {
        let zero = Fp::from(0);
        let none = Wait {
            delay: zero,
            left: zero,
            others: 0,
            listener: None,
        };
        battle.unit_mut(id).own.add(none);
        EnemyClass.init_unit(battle, id, dummy);
        let board = &battle.enemy(id).data.parameters.talent;
        let delay = Fp::from_float(
            board
                .blackboard
                .number("delay_to_appear")
                .unwrap_or(self.delay),
        );
        let others = board.blackboard.int("wait_other_finish").unwrap_or(0);
        let own = wait_mut(battle, id);
        (own.delay, own.others) = (delay, others);
        own.left = delay.max(zero);
        if delay > zero {
            battle.show_object(id, false); // 2BA3294
        }
    }

    /// 2BA3364. Until it appears it is one of the units, but is not born.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        if wait(battle, id).delay > Fp::from(0) {
            battle.register_unit(id);
            battle.unit_mut(id).drop_sp();
        } else {
            self.bear(battle, id);
        }
        // _OnOtherUnitDestroyed 2BA396C.
        let listener: Listener =
            Arc::new(move |battle: &mut BattleController, (other, _): Told| {
                let other = other.expect("a unit has finished");
                if other != id && battle.is_enemy(other) {
                    let own = wait_mut(battle, id);
                    own.others -= i32::from(own.others > 0);
                }
            });
        battle
            .events
            .listen(BattleEvent::UnitFinish, false, &listener);
        wait_mut(battle, id).listener = Some(listener);
    }

    /// 2BA3840.
    fn on_finish(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        EnemyClass.on_finish(battle, id, reason);
        if let Some(listener) = wait_mut(battle, id).listener.take() {
            battle.events.forget(BattleEvent::UnitFinish, &listener);
        }
    }

    /// 2BA3AD0.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        EnemyClass.tick_unit(battle, id, dt);
        let zero = Fp::from(0);
        let own = wait_mut(battle, id);
        if own.others > 0 || own.left <= zero {
            return;
        }
        own.left = own.left - dt;
        if own.left <= zero {
            self.appear(battle, id);
        }
    }
}
