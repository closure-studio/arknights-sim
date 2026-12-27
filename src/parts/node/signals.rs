use super::{Site, one_of, target};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, ObjectPtr, PlayerSide as Side,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;
#[derive(Debug)]
enum Signal {
    Assign(String, String, String),
    Speed(i32, bool),
    Plugin {
        event: i32,
        text: String,
        int: i32,
        float: f32,
        key: Option<String>,
        target: Option<Target>,
    },
    Gain {
        target: Target,
        side: bool,
        split: bool,
        finish: bool,
        effects: Vec<String>,
        index: Option<Arc<crate::parts::effect::Index>>,
    },
}
pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Signal::Assign(
        o.string("_globalBuffKey")?.into(),
        o.string("_globalBuffBlackboardKey")?.into(),
        o.string("_blackboardKey")?.into(),
    )))
}
pub(in crate::parts) fn speed(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let level = one_of(
        o,
        "_speedLevel",
        &[
            ("SLOW_MOTION", 0),
            ("STANDARD", 1),
            ("FAST", 2),
            ("SUPER_FAST", 3),
        ],
        Data("require a SpeedLevel"),
    )?;
    Ok(Box::new(Signal::Speed(level, o.bool("_setPause")?)))
}
pub(in crate::parts) fn plugin(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let from = o.bool("_floatValFromBlackboard")?;
    let key = o.word("_floatValBlackboardKey")?;
    let emit = o.bool("_emitWithTarget")?;
    let t = target(o, "_target")?;
    Ok(Box::new(Signal::Plugin {
        event: o.int("_eventId")?,
        text: o.word("_strVal")?.unwrap_or_default(),
        int: o.int("_intVal")?,
        float: o.float("_floatVal")?,
        key: key.filter(|_| from),
        target: emit.then_some(t),
    }))
}
pub(in crate::parts) fn gain(o: &mut Object<'_>, s: &mut Site<'_, '_>) -> Node {
    let finish = one_of(
        o,
        "_rechargeTiming",
        &[("NORMAL", false), ("ON_FINISH", true)],
        Data("require a RechargeTiming"),
    )?;
    o.ignore(Unused::Battle, &["_extraLogKey", "_extraAudioKey"]);
    let effects = o.words("_effectKeys")?;
    let index = s.t.prefabs.effects.clone();
    if effects
        .iter()
        .any(|k| !k.is_empty() && !index.as_ref().is_some_and(|i| i.knows(k)))
    {
        return Err(o.reject("_effectKeys", Data("require an effect or explicit null")));
    }
    Ok(Box::new(Signal::Gain {
        target: target(o, "_targetType")?,
        side: o.bool("_getPlayerSideFromActionTargetType")?,
        split: o.bool("_spiltTokenKey")?,
        finish,
        effects,
        index,
    }))
}
impl ActionNode for Signal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        src: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::Assign(key, from, to) => {
                if key.is_empty() || from.is_empty() || to.is_empty() || src.is_none() {
                    return false;
                }
                let Some(board) = b
                    .first_global(key)
                    .and_then(|id| b.global(id)?.board.as_ref())
                else {
                    return false;
                };
                let Some((_, v)) = b
                    .board(Some(board))
                    .entries()
                    .iter()
                    .rev()
                    .find(|(k, _)| k.eq_ignore_ascii_case(from))
                else {
                    return false;
                };
                b.write(src, to, v.clone());
            }
            Self::Speed(level, on) => {
                b.set_speed_level(*level);
                b.set_paused("GAMEMODE_UI_CONTROLLER", *on);
            }
            Self::Plugin {
                event,
                text,
                int,
                float,
                key,
                target,
            } => {
                if *event < 1 {
                    return false;
                }
                let ptr = if let Some(t) = target {
                    let Some(id) = b.action_target(s, *t) else {
                        return false;
                    };
                    Some(ObjectPtr::new(b, id))
                } else {
                    None
                };
                let value = key
                    .as_ref()
                    .and_then(|k| b.board(src).number(k))
                    .unwrap_or(*float);
                b.emit(
                    BattleEvent::Plugin(*event),
                    None,
                    Arg::Plugin(text.clone(), *int, value, ptr),
                );
            }
            Self::Gain {
                target,
                side,
                split,
                finish,
                effects,
                index,
            } => {
                let id = b.action_target(s, *target).filter(|&id| b.is_character(id));
                let bb = b.board(src);
                let who = if *side {
                    id.map(|id| b.unit(id).player_side).unwrap_or_default()
                } else {
                    match bb.text("player_side") {
                        Some("A") => Side::SideA,
                        Some("B") => Side::SideB,
                        _ => Side::Default,
                    }
                };
                let Some(key) = bb
                    .text("token_key")
                    .filter(|k| !k.is_empty())
                    .map(str::to_owned)
                else {
                    return false;
                };
                let n = bb.int("cnt").unwrap_or(1);
                if *split {
                    for k in key.split('|').filter(|s| !s.is_empty()) {
                        b.gain_token(who, k, 1, *finish);
                    }
                } else {
                    b.gain_token(who, &key, n, *finish);
                }
                if let Some(index) = index {
                    for k in effects {
                        index.create(b, k, id, id, false);
                    }
                }
            }
        }
        true
    }
}
