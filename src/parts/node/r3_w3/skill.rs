//! Skill nodes operating on the current skill, not the requested player operation.
use super::*;
use crate::engine::{BlackboardValue as Value, Modifier, ObjectPtr};
use crate::parts::skill::Ammunition;

#[derive(Debug)]
enum Skill {
    Fever {
        key: String,
        passed: String,
        remaining: String,
    },
    Restart(bool),
    Spare,
    Voice,
    Remaining(String),
    Maximum(String, bool),
}
#[derive(Debug)]
struct OnSkill(Target, Skill);

pub(in crate::parts) fn fever(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let key = o.string("_feverKey")?.to_owned();
    site.t.environments.insert(key.clone());
    Ok(Box::new(OnSkill(
        target(o, "_targetType")?,
        Skill::Fever {
            key,
            passed: o.string("_passedTimeBlackboardKey")?.into(),
            remaining: o.string("_targetBlackboardKey")?.into(),
        },
    )))
}

pub(in crate::parts) fn restart(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnSkill(
        target(o, "_targetType")?,
        Skill::Restart(o.bool("forceRechargeSP")?),
    )))
}

pub(in crate::parts) fn spare(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnSkill(target(o, "_targetType")?, Skill::Spare)))
}

pub(in crate::parts) fn voice(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnSkill(target(o, "_targetType")?, Skill::Voice)))
}

pub(in crate::parts) fn remaining(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnSkill(
        target(o, "_targetType")?,
        Skill::Remaining(o.string("_blackboardKey")?.into()),
    )))
}

pub(in crate::parts) fn maximum(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnSkill(
        target(o, "_targetType")?,
        Skill::Maximum(
            o.string("_blackboardKey")?.into(),
            o.bool("originalMaxCount")?,
        ),
    )))
}

impl ActionNode for OnSkill {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b
            .action_target(s, self.0)
            .filter(|&id| b.is_character(id) && b.has_skill(id))
        else {
            return false;
        };
        match &self.1 {
            // 323EFE8: Fever pauses the elapsed time but still publishes both values.
            Skill::Fever {
                key,
                passed,
                remaining,
            } => {
                b.ensure_environment(key);
                let (Some((_, active)), Some(own), Some(_)) = (b.fever(key), s.buff, board) else {
                    return false;
                };
                let Some(buff) = b.unit(own.target).buffs.state(own.uid) else {
                    return false;
                };
                let mut time = b.fp(board, passed, 0.);
                if !active {
                    time = time
                        + Fp::from_float(
                            b.delta_play_time().max(buff.trigger_interval().as_float()),
                        );
                }
                let duration = Fp::from_float(b.skill(id).board.number("duration").unwrap_or(-1.));
                b.write(board, passed, Value::Number(time.as_float()));
                b.write(
                    board,
                    remaining,
                    Value::Number(((duration - time) / duration).as_float()),
                );
                true
            }
            // 32ACBA8 → 2A59530: which voice line it plays.
            Skill::Voice => true,
            // 32ABBB8: a normal skill succeeds without rolling the dice.
            Skill::Spare => {
                if board.is_none() {
                    return false;
                }
                Ammunition::spare(b, id, b.fp(board, "prob", 1.));
                true
            }
            // 31A7EB0: a missing progress source and a missing skill are distinct.
            Skill::Remaining(key) | Skill::Maximum(key, _) => {
                let Some(ammo) = b.skill(id).state.own.find::<Ammunition>() else {
                    return false;
                };
                if key.is_empty() || board.is_none() {
                    return false;
                }
                let count = match self.1 {
                    // 31A93C0
                    Skill::Maximum(_, original) => ammo.maximum(b, original),
                    _ => ammo.remaining(b),
                };
                b.write(board, key, Value::Number(count as f32));
                true
            }
            // 3259940: recharge from snapshot.source, then call CastSkill.UseSkill directly.
            Skill::Restart(force) => {
                if !b.skill(id).fields.cast {
                    return false;
                }
                if b.skill_affecting(id) {
                    let a = b.main_skill(id);
                    b.stop_affect(&a);
                    b.reset_cooldown(&a, false);
                }
                let mut sp = Modifier::sp(
                    Fp::from(b.unit(id).sp.max),
                    s.source.map(|src| ObjectPtr::new(b, src)),
                    ObjectPtr::new(b, id),
                );
                sp.flags |= 4;
                b.apply_modifier(id, &mut sp, *force) && b.skill(id).class.clone().use_skill(b, id)
            }
        }
    }
}
