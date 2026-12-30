//! The seven independent global boards (27365CC). A channel is an index, not its mask.
use super::{Site, one_of};
use crate::engine::{
    BattleController as B, BlackboardValue as Value, Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::Snapshot,
};
use crate::read::{Fields, Object, Result, Rule::Data};

pub(crate) const CHANNELS: &[(&str, usize)] = &[
    ("CHARACTER", 0),
    ("ENEMY", 1),
    ("LEVEL", 2),
    ("ROGUELIKE", 3),
    ("AUTOCHESS", 4),
    ("COOPERATE", 5),
    ("SANDBOXV3", 6),
    ("E_NUM", 7),
];
#[derive(Debug)]
enum Op {
    Put {
        default: Value,
        from: Option<String>,
        overwrite: bool,
    },
    Remove,
    Copy {
        into: String,
        text: bool,
    },
    Compare {
        cond: [bool; 3],
        value: f32,
        from: Option<String>,
    },
}
#[derive(Debug)]
enum Fever {
    Ensure,
    Add,
    Start(super::ActionTargetType),
    Full,
    Active,
}
#[derive(Clone)]
struct Act20Score(i32);

#[derive(Debug)]
enum Node {
    Fever(String, Fever),
    Board {
        ch: usize,
        key: String,
        from: Option<String>,
        op: Op,
    },
    Circuit(Option<(super::ActionTargetType, bool)>),
    FireRain,
    RemoveAlias,
    Mode(i32),
    IncreaseScore(i32),
    MapTags(Vec<String>),
    SetTag(String, bool),
    HasEnv(String),
    Env {
        key: String,
        target: super::ActionTargetType,
        load: bool,
        event: Option<String>,
        pass: bool,
        result: bool,
    },
    Signal(bool, bool),
    Grade(
        crate::engine::context::ActionTargetType,
        bool,
        bool,
        bool,
        bool,
        String,
    ),
}
fn board(o: &mut Object<'_>, op: Op) -> Result<Box<dyn ActionNode>> {
    let (key, from) = match op {
        Op::Copy { .. } => ("_globalblackboardKey", Some("_globalBbKeyFormBb")),
        Op::Remove => ("_blackboardKey", None),
        _ => ("_blackboardKey", Some("_bbKeyFormBb")),
    };
    let key = o.word(key)?.unwrap_or_default();
    let from = from.map(|k| o.word(k)).transpose()?.flatten();
    let ch = one_of(o, "_channel", CHANNELS, Data("require a BlackboardChannel"))?;
    Ok(Box::new(Node::Board { ch, key, from, op }))
}
pub(in crate::parts) fn add(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let text = o.bool("_addString")?;
    let value = o.float("_value")?;
    let string = o.word("_valueStr")?.unwrap_or_default();
    let op = Op::Put {
        default: if text {
            Value::String(string)
        } else {
            Value::Number(value)
        },
        from: o.word("_valueBlackboardKey")?,
        overwrite: o.bool("_overwrite")?,
    };
    board(o, op)
}
pub(in crate::parts) fn remove(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    board(o, Op::Remove)
}
pub(in crate::parts) fn copy(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let op = Op::Copy {
        into: o.word("_blackboardKey")?.unwrap_or_default(),
        text: o.bool("_assignString")?,
    };
    board(o, op)
}
pub(in crate::parts) fn compare(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let op = Op::Compare {
        cond: one_of(
            o,
            "_condType",
            &crate::parts::COMPARE,
            Data("require a comparison"),
        )?,
        value: o.float("_valueToCompare")?,
        from: o.word("_valueKey")?,
    };
    board(o, op)
}
pub(in crate::parts) fn register(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Circuit(Some((
        super::target(o, "_targetType")?,
        true,
    )))))
}
pub(in crate::parts) fn unregister(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Circuit(Some((
        super::target(o, "_targetType")?,
        false,
    )))))
}
pub(in crate::parts) fn refresh(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Circuit(None)))
}
fn fever(o: &mut Object<'_>, site: &mut Site<'_, '_>, op: Fever) -> Result<Box<dyn ActionNode>> {
    let key = o.string("_feverKey")?.to_owned();
    site.t.environments.insert(key.clone());
    Ok(Box::new(Node::Fever(key, op)))
}
pub(in crate::parts) fn ensure_fever(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    fever(o, site, Fever::Ensure)
}
pub(in crate::parts) fn add_fever(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // 323E59C passes BUFF_OWNER (3), never the serialized target type.
    o.ignore(crate::read::Unused::Native, &["_sourceType"]);
    fever(o, site, Fever::Add)
}
pub(in crate::parts) fn start_fever(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = super::target(o, "_sourceType")?;
    fever(o, site, Fever::Start(source))
}
pub(in crate::parts) fn in_fever(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    fever(o, site, Fever::Active)
}
pub(in crate::parts) fn full_fever(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    fever(o, site, Fever::Full)
}
pub(in crate::parts) fn fire_rain(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::FireRain))
}
pub(in crate::parts) fn alias(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::RemoveAlias))
}
pub(in crate::parts) fn increase_score(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::IncreaseScore(o.int("_value")?)))
}
pub(in crate::parts) fn mode(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Mode(
        o.number("_gameModeType", crate::stage::rune::MODES)?,
    )))
}
pub(in crate::parts) fn tags(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::MapTags(o.words("_mapTags")?)))
}
pub(in crate::parts) fn set_tag(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::SetTag(
        o.word("_tag")?.unwrap_or_default(),
        o.bool("_isSet")?,
    )))
}
pub(in crate::parts) fn has_env(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::HasEnv(o.string("_envSysKey")?.to_owned())))
}
pub(in crate::parts) fn trigger_env(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = o.string("_envKey")?.to_owned();
    let load = o.truth("_tryRuntimeLoad")?;
    if load {
        site.t.environments.insert(key.clone());
    }
    // 334E940/988: even an unnamed EnvEvent carries the board. None means a direct entity.
    let event = if o.truth("_triggerWithEvent")? {
        Some(o.word("_eventName")?.unwrap_or_default())
    } else {
        o.ignore(crate::read::Unused::Native, &["_eventName"]);
        None
    };
    Ok(Box::new(Node::Env {
        key,
        load,
        target: super::target(o, "_target")?,
        event,
        pass: o.truth("_triggerWithBlackboard")?,
        result: o.truth("_readResultFromBlackboard")?,
    }))
}
pub(in crate::parts) fn signal(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Signal(
        o.bool("_isAppearDialog")?,
        o.bool("_doNotCheckSource")?,
    )))
}
pub(in crate::parts) fn grade(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Node::Grade(
        super::target(o, "_targetType")?,
        o.bool("_isAllyGainGrade")?,
        o.bool("_isEnemyGainGrade")?,
        o.bool("_isCollideGainGrade")?,
        o.bool("_isFallDownGainGrade")?,
        o.word("_hitCountKey")?.unwrap_or_default(),
    )))
}
#[test]
fn durcar_only_increases_the_act20_mode_score() {
    use super::event_tests::{node, owner};
    struct Act20;
    impl crate::engine::GameMode for Act20 {
        fn kind(&self) -> i32 {
            6
        }
    }
    let list = node(
        "enemy_durcar_damage",
        "Act20SideModeOnlyIncreaseScore",
        "_value",
    );
    let (mut b, _, _, mut s) = owner();
    assert!(!b.run_actions(&list, None, crate::engine::action::BUFF, &mut s));
    assert!(b.mode_state.find::<Act20Score>().is_none());
    b.mode = std::sync::Arc::new(Act20);
    for score in 1..=2 {
        assert!(b.run_actions(&list, None, crate::engine::action::BUFF, &mut s));
        assert_eq!(b.mode_state.get::<Act20Score>().0, score);
    }
}

impl ActionNode for Node {
    fn allowed_source(&self) -> SourceType {
        if matches!(self, Self::FireRain) {
            crate::engine::action::BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        src: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let empty = crate::engine::Blackboard::default();
        let local = src.map(|v| b.board(Some(v))).unwrap_or(&empty);
        let (ch, key, from, op) = match self {
            Self::Grade(target, ally, enemy, collide, fall, key) => {
                let Some(id) = b.action_target(s, *target) else {
                    return false;
                };
                if *ally && b.is_character(id) {
                    b.level_event("touch_character", id, None);
                } else if *enemy && b.is_enemy(id) {
                    if *collide {
                        b.level_event("collide_enemy", id, Some(local.int(key).unwrap_or(1)));
                    } else if *fall {
                        b.level_event("enemy_falldown", id, None);
                    }
                }
                return true;
            }
            Self::Fever(key, op) => {
                if matches!(op, Fever::Add) && s.buff.is_none() {
                    return false;
                }
                let by = Fp::from_float(local.number("cnt").unwrap_or(0.));
                b.ensure_environment(key);
                return match op {
                    Fever::Ensure => b.fever(key).is_some(),
                    Fever::Add => s
                        .buff
                        .is_some_and(|p| b.change_fever(key, p.target, Some(by))),
                    Fever::Start(from) => b
                        .action_target(s, *from)
                        .is_some_and(|id| b.change_fever(key, id, None)),
                    Fever::Full => b.fever(key).is_some_and(|f| f.0),
                    Fever::Active => b.fever(key).is_some_and(|f| f.1),
                };
            }
            Self::FireRain => return s.buff.is_some_and(|buff| b.has_fire_rain_slot(buff.target)),
            Self::Mode(mode) => return b.mode.kind() == *mode,
            // 3259194 / 2D16A5C: the mode's score is independent of life and the time limit.
            Self::IncreaseScore(value) => {
                if b.mode.kind() != 6 {
                    return false;
                }
                if b.mode_state.find::<Act20Score>().is_none() {
                    b.mode_state.add(Act20Score(0));
                }
                let score = &mut b.mode_state.get_mut::<Act20Score>().0;
                *score = score.wrapping_add(*value);
                return true;
            }
            Self::MapTags(tags) => return b.contains_map_tag(tags),
            Self::SetTag(tag, set) => {
                if tag.is_empty() {
                    return false;
                }
                b.set_map_tag(tag, *set);
                return true;
            }
            Self::Circuit(route) => {
                if let Some((target, on)) = route {
                    let Some(id) = b.action_target(s, *target).filter(|&id| !b.is_enemy(id)) else {
                        return false;
                    };
                    b.set_circuit(id, *on);
                } else {
                    b.refresh_circuits();
                }
                return true;
            }
            Self::RemoveAlias => {
                if let Some(alias) = local.text("alias").map(str::to_owned) {
                    b.remove_globals_by_alias(&alias);
                }
                return true;
            }
            // 32F7700 / 28122E8: a lookup never instantiates an on-demand system.
            Self::HasEnv(key) => return b.env(key).is_some(),
            Self::Env {
                key,
                target,
                load,
                event,
                pass,
                result,
            } => {
                if *load {
                    b.ensure_environment_with(key, src);
                }
                let Some(id) = b.action_target(s, *target) else {
                    return false;
                };
                if b.env_board(key).is_none() {
                    return false;
                }
                let board = src.filter(|_| *pass && event.is_some());
                b.trigger_unit_env(key, event.as_deref(), id, board);
                return !*result
                    || board.is_none_or(|v| b.board(Some(v)).number("value").unwrap_or(1.) > 0.);
            }
            Self::Signal(appear, optional) => {
                let key = if *appear {
                    "dialogue_config_signal_key_appear"
                } else {
                    "dialogue_config_signal_key"
                };
                let Some(signal) = local
                    .text(key)
                    .filter(|s| !s.is_empty())
                    .map(std::sync::Arc::from)
                else {
                    return false;
                };
                let delay = local.number("delay").unwrap_or(0.);
                let source = if *optional {
                    None
                } else {
                    let Some(id) = s.source.filter(|id| b.alive(*id)) else {
                        return true;
                    };
                    Some(crate::engine::ObjectPtr::new(b, id))
                };
                b.queue_dialog(signal, source, if *optional { delay } else { 0. });
                return true;
            }
            Self::Board { ch, key, from, op } => (*ch, key, from, op),
        };
        let key = from
            .as_deref()
            .and_then(|k| local.text(k))
            .unwrap_or(key)
            .to_owned();
        if ch == 7 || key.is_empty() {
            return false;
        }
        let global = b.global_board(ch);
        let local = src.map(|v| b.board(Some(v))).unwrap_or(&empty);
        let value = b.board(Some(&global)).number(&key).unwrap_or(0.);
        match op {
            Op::Remove => b.remove_board_key(&global, &key),
            Op::Put {
                default,
                from,
                overwrite,
            } => {
                let new = match default {
                    Value::String(v) => Value::String(
                        from.as_deref()
                            .and_then(|k| local.text(k))
                            .unwrap_or(v)
                            .to_owned(),
                    ),
                    Value::Number(v) => Value::Number(
                        from.as_deref().and_then(|k| local.number(k)).unwrap_or(*v)
                            + if *overwrite { 0. } else { value },
                    ),
                };
                b.write(Some(&global), &key, new);
            }
            Op::Copy { into, text } => {
                if into.is_empty() {
                    return false;
                }
                if *text {
                    if let Some(s) = b.board(Some(&global)).text(&key) {
                        b.write(src, into, Value::String(s.to_owned()));
                    }
                } else {
                    b.write(src, into, Value::Number(Fp::from_float(value).as_float()));
                }
            }
            Op::Compare {
                cond,
                value: default,
                from,
            } => {
                let rhs = Fp::from_float(
                    from.as_deref()
                        .and_then(|k| local.number(k))
                        .unwrap_or(*default),
                );
                let lhs = Fp::from_float(value);
                return cond[if lhs.below(rhs) {
                    0
                } else if lhs.above(rhs) {
                    2
                } else {
                    1
                }];
            }
        }
        true
    }
}
