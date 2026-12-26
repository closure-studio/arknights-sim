//! Torappu.Battle.EnemyGiantBoss (cs 487586): it can wait for others to leave, and then for some time, before it
//! is born. The bars and the avatar beside it are for the eye.
use super::enemy::EnemyClass;
use crate::engine::event_pool::Told;
use crate::engine::{BattleController, BattleEvent, Fp, InstanceId, Listener, Reason, UnitClass};
use crate::entity::Sp;
use crate::read::Rule::Enemies;
use crate::read::{Fields, Result, Unused};
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct GiantBoss {
    /// `_delayToAppear`.
    delay: f32,
}

/// What is left of its wait.
#[derive(Clone)]
struct Wait {
    /// m_delayToAppear and m_delayToAppearRemain.
    delay: Fp,
    left: Fp,
    /// m_delayToWaitOtherFinish.
    others: i32,
    listener: Option<Listener>,
    /// The SP that it has once it is born.
    sp: Option<Sp>,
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
        // _DoBorn 2BA3584: without the effect it looks at no tile, and puts nothing there.
        if d.word("_locateTileEffectKey")?.is_some() {
            let rule = Enemies("require none: what it puts on its tiles is a token of T11");
            d.reject("_locateTileEffectKey", rule);
        }
        d.ignore(Unused::Native, &["_tokenToSpawn"]);
        Ok(Arc::new(Self {
            delay: d.real("_delayToAppear")?,
        }))
    }
}

fn wait(battle: &BattleController, id: InstanceId) -> &Wait {
    battle.unit(id).own.get()
}
fn wait_mut(battle: &mut BattleController, id: InstanceId) -> &mut Wait {
    battle.unit_mut(id).own.get_mut()
}

/// _DoDelayAppear 2BA3C18.
fn appear(battle: &mut BattleController, id: InstanceId) {
    battle.unregister_unit(id);
    EnemyClass.bear_unit(battle, id);
    if let Some(mut sp) = wait_mut(battle, id).sp.take() {
        sp.retime(battle.unit(id).sp_period());
        battle.unit_mut(id).sp = sp;
    }
}

impl UnitClass for GiantBoss {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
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
            sp: None,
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
    }

    /// 2BA3364. Until it appears it is one of the units, but is not born.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        if wait(battle, id).delay > Fp::from(0) {
            battle.register_unit(id);
            let sp = battle.unit_mut(id).drop_sp();
            wait_mut(battle, id).sp = Some(sp);
        } else {
            EnemyClass.bear_unit(battle, id);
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
            appear(battle, id);
        }
    }
}
