//! Torappu.Battle.FootballEnemy (cs 525080): a ball, which its talent sends on by the hits that it takes, and which
//! acts on whom it runs into. How fast it seems to roll is for the eye.
use super::enemy::EnemyClass;
use crate::engine::action::FROM_ABILITY;
use crate::engine::{BattleController, Fp, InstanceId, Modifier, ObjectPtr, TargetType, UnitClass};
use crate::entity::{EnemyState, Flag, Material, TalentClass};
use crate::math::{DIRECTIONS, Vec2, norm};
use crate::read::{Fields, Result, Unused};
use std::sync::Arc;

/// m_attenuation (2BA7580): what is left of a kick from farther away than the tile beside it.
const WEAKER: f32 = 0.2;

#[derive(Debug)]
pub(super) struct Football {
    /// `_contKnockInUnbalanceImmune`: what it has taken while nothing could push it pushes it afterwards.
    keeps_kicks: bool,
}

/// What it has taken since it was last pushed, with what its talent says of that.
#[derive(Clone, Default)]
struct Kicks {
    /// m_needCheckKnock.
    kept: bool,
    /// Whether FootBallHudPluginTalent.AssignData (2A8A4C8) has been here: m_maxValue, m_force, m_frictionFactor.
    known: bool,
    most: Fp,
    force: f32,
    friction: f32,
    /// m_currentValue, m_forceVectorX and m_forceVectorY.
    value: Fp,
    way: (Fp, Fp),
}

/// Torappu.Battle.FootBallHudPluginTalent (cs 524674) without its bar.
#[derive(Debug)]
struct Bar;
pub(crate) fn bar(d: &mut dyn Fields) -> Result<Arc<dyn TalentClass>> {
    d.ignore(Unused::Battle, &["_pluginName"]);
    Ok(Arc::new(Bar))
}
impl TalentClass for Bar {
    fn attach(&self, battle: &mut BattleController, id: InstanceId, i: usize) {
        battle.equip_talent(id, i, true);
        let board = &battle.unit(id).talents[i].spec.data.board;
        let read = |key| Fp::from_float(board.number(key).unwrap_or(0.)).as_float();
        let [most, force, friction, bounce] =
            ["value", "force", "friction_factor", "restitution_factor"].map(read);
        let Some(own) = battle
            .unit_mut(id)
            .own
            .find_mut::<Kicks>()
            .filter(|own| !own.known)
        else {
            return;
        };
        (own.known, own.most) = (true, Fp::from_float(most));
        (own.force, own.friction) = (force, friction);
        // UpdateRestitutionFactor 2BA6834.
        if let Some(solid) = &mut battle.enemy_mut(id).body.solid {
            solid.material = Material {
                friction: 0.,
                bounce,
            };
        }
    }
}

/// The second half of OnTakeDamage 2A8AD6C, and TryKnockBack 2A8B358: once full it goes.
fn go(battle: &mut BattleController, id: InstanceId) {
    let zero = Fp::from(0);
    let own = battle.unit_mut(id).own.get_mut::<Kicks>();
    if own.value != own.most {
        return;
    }
    if own.way == (zero, zero) {
        own.way = (Fp::from(1), zero);
    }
    let direction = norm((own.way.0.as_float(), own.way.1.as_float()));
    let force = own.force;
    battle.knock_back(id, direction, force, true);
    // Reset 2A8A774.
    let own = battle.unit_mut(id).own.get_mut::<Kicks>();
    (own.value, own.way) = (zero, (zero, zero));
}

impl Football {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        let heard = &[
            "_collideSignalId",
            "_takeDamageSignalId",
            "_unbalancedSignalId",
        ];
        d.ignore(Unused::Battle, heard);
        d.ignore(Unused::Battle, &["_disableIdleAnimation"]);
        // There is one at most, which is found by its class.
        d.ignore(Unused::Native, &["_footBallHudPluginTalent"]);
        Ok(Arc::new(Self {
            keeps_kicks: d.truth("_contKnockInUnbalanceImmune")?,
        }))
    }
}

impl UnitClass for Football {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn is_football(&self) -> bool {
        true
    }
    fn actions(&self) -> Option<&'static str> {
        Some("_actionsWhenCollide")
    }

    fn init_unit(&self, battle: &mut BattleController, id: InstanceId, dummy: bool) {
        battle.unit_mut(id).own.add(Kicks::default());
        EnemyClass.init_unit(battle, id, dummy);
    }

    /// 2BA5780.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        EnemyClass.tick_unit(battle, id, dt);
        let kept = battle.unit(id).own.get::<Kicks>().kept;
        if self.keeps_kicks && kept && !battle.unit(id).has(Flag::UnbalanceImmune) {
            go(battle, id);
            battle.unit_mut(id).own.get_mut::<Kicks>().kept = false;
        }
    }

    /// 2BA5AF4: an operator kicks it where the operator looks, or away from itself on the same tile.
    fn take_damage(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        modifier: &mut Modifier,
        force: bool,
    ) {
        EnemyClass.take_damage(battle, id, modifier, force);
        let unit = battle.unit(id);
        if battle.enemy(id).state() == Some(EnemyState::Unbalance)
            || modifier.target_type() != TargetType::Hp
            || unit.disappeared
        {
            return;
        }
        let source = modifier.source.and_then(|source| source.lock(battle));
        let source =
            source.filter(|&source| battle.any_unit(source).is_some() && !battle.is_enemy(source));
        let Some(source) = source else {
            return;
        };
        // _FindSurroundingTiles 2BA62DC.
        let tiles = battle.root_tile(id).zip(battle.root_tile(source));
        let near = tiles.is_some_and(|(own, from)| {
            (own.row - from.row).abs() + (own.col - from.col).abs() <= 1
        });
        let scale = if near {
            Fp::from(1)
        } else {
            Fp::from_float(WEAKER)
        };
        let (x, y) = if tiles.is_some_and(|(own, from)| own == from) {
            let [[a, b, _], [x, y, _]] = [id, source].map(|id| battle.root_position(id));
            norm((a - x, b - y))
        } else {
            DIRECTIONS[usize::from(battle.unit(source).direction)]
        };
        let value = modifier.value();
        let keeps = self.keeps_kicks && battle.unit(id).has(Flag::UnbalanceImmune);
        let own = battle.unit_mut(id).own.get_mut::<Kicks>();
        own.way.0 = own.way.0 + Fp::from_float(x) * scale;
        own.way.1 = own.way.1 + Fp::from_float(y) * scale;
        own.value = (own.value + value).min(own.most);
        // OnTakeDamageNotKnock 2A8B170.
        if keeps {
            own.kept = true;
        } else {
            go(battle, id);
        }
    }

    /// 2BA6478.
    fn knock_back(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        direction: Vec2,
        force: f32,
        turns: bool,
    ) {
        EnemyClass.knock_back(battle, id, direction, force, turns);
        // OnKnockBack 2A8B608.
        battle.enemy_mut(id).forced.friction = battle.unit(id).own.get::<Kicks>().friction;
    }

    /// OnCollisionEnter2D 2BA6F1C and _RunActionsWhenCollide 2BA718C.
    fn collision_enter(&self, battle: &mut BattleController, id: InstanceId, other: InstanceId) {
        if !battle.alive(other) {
            return;
        }
        let actions = battle.unit(id).combat.actions.clone();
        battle.trig_or_queue_fixed_entity_event(other, move |battle, other| {
            if !battle.alive(other) {
                return;
            }
            let [own, other] = [id, other].map(|id| ObjectPtr::new(battle, id));
            battle.within(
                |top| (top.source, top.target) = (Some(own), Some(other)),
                |battle| {
                    let mut snapshot = battle.snapshot();
                    battle.run_actions(&actions, None, FROM_ABILITY, &mut snapshot);
                },
            );
        });
    }
}
