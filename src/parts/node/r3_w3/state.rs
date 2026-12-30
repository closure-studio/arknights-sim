//! Character checks and the animation gated by them.
use super::*;
use crate::engine::action::BUFF;
use crate::entity::Character;

#[derive(Debug)]
enum Check {
    State(Target, i32),
    Play(Target, String),
    Available(Target),
}

pub(in crate::parts) fn idle(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Check::State(
        target(o, "_ownerType")?,
        Character::IDLE,
    )))
}
// CheckCharacterInBornState 32F1B08 / 2B5EB18.
pub(in crate::parts) fn born(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Check::State(
        target(o, "_ownerType")?,
        Character::BORN,
    )))
}
pub(in crate::parts) fn play(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = o.string("_animation")?;
    if key.is_empty() {
        return Err(o.reject("_animation", Data("require an animation key")));
    }
    Ok(Box::new(Check::Play(target(o, "_target")?, key.into())))
}
pub(in crate::parts) fn available(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Check::Available(target(o, "_targetType")?)))
}
impl ActionNode for Check {
    fn allowed_source(&self) -> SourceType {
        if matches!(self, Self::State(..)) {
            BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 32F1CA8 / 2B5DB7C.
            Self::State(who, state) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_character(id) && b.character(id).state() == *state),
            // 32EE084 calls the skill, not the player operation gate.
            Self::Available(who) => b
                .action_target(s, *who)
                .is_some_and(|id| b.is_character(id) && b.skill_available(id)),
            // 3353CF8: only a missing animator fails, not a missing clip.
            Self::Play(who, key) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let clips = &b.unit(id).clips;
                if clips.0.is_empty() && clips.mesh().is_none() {
                    return false;
                }
                b.play_animation(id, key, true);
                true
            }
        }
    }
}
