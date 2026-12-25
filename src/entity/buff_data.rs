use super::buff::{Attribute, Buff, Flag, Modifier, Operation};
use crate::engine::{Blackboard, BlackboardValue, Fp, PrecisePeriodicTimer};
use std::sync::Arc;

/// The entry of the board that has the remaining time of a buff whose data name no other.
const REMAINING_TIME: &str = "buff_remaining_time";

/// Torappu.LifeType (cs 642609).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LifeType {
    /// It is over with its start.
    Immediately,
    Limited,
    Infinity,
}

/// One AttributeModifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub attribute: Attribute,
    pub operation: Operation,
    /// The entry of the board that replaces `value`, for `loadFromBlackboard` (27403D4-46C).
    pub key: Option<&'static str>,
    pub value: Fp,
}

/// BuffData.OverrideType (cs 290020): what a group does with the next buff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverrideType {
    /// All of them stay, and one of them acts.
    Default,
    /// The next one goes into the stack of the first.
    Stack,
    /// Only the first one stays.
    Unique,
    /// The first one lasts as long as the next one would.
    Extend,
    /// The lifetime of the next one comes on top.
    ExtendTime,
}

/// What an OverrideGroup takes from its first buff (274C574).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub kind: OverrideType,
    /// m_maxStackCnt, below zero without a limit.
    pub most: i32,
    /// m_maxValidStackCnt: how much of a stack counts, below zero all of it.
    pub valid: i32,
}

/// When a buff triggers by itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Trigger {
    /// `triggerCnt`, or -1 without a limit for a `triggerLifeType` of INFINITY (273F8EC).
    pub count: i32,
    pub interval: Fp,
    /// `firstTriggerInterval`, which counts from zero up.
    pub first: Fp,
    /// `waitFirstTriggerInterval`.
    pub waits: bool,
}

/// Torappu.BuffData (cs 289967): a buff as the data describe it. The board of whoever gives it decides
/// the rest once there is one.
#[derive(Clone, Debug, PartialEq)]
pub struct BuffData {
    pub(crate) key: String,
    /// `templateKey`, by which the run has its nodes. A buff of `add_buff` has none.
    pub(crate) template: Option<String>,
    pub(crate) life: LifeType,
    pub(crate) lifetime: Fp,
    /// `durationKey`, if it is another one than `duration`.
    pub(crate) duration_key: Option<String>,
    /// `remainingTimeKey`, if it is another one than `buff_remaining_time`.
    pub(crate) remaining_key: Option<String>,
    /// None for a `triggerLifeType` of IMMEDIATELY.
    pub(crate) trigger: Option<Trigger>,
    /// `stripBlackboardParamsWithBuffKey`.
    pub(crate) strips: bool,
    /// Its own `blackboard`.
    pub(crate) board: Blackboard,
    pub(crate) changes: Vec<Change>,
    pub(crate) flags: Vec<Flag>,
    /// `disableOverride`: it acts beside any other.
    pub(crate) alone: bool,
    /// `overrideKey`: its group, if that is not its key.
    pub(crate) named: Option<String>,
    /// `overrideType`, `maxStackCnt` and `maxValidStackCnt`.
    pub(crate) limits: Limits,
    /// `refreshRemainingTimeWhenStackMax`.
    pub(crate) refills: bool,
    /// `clearAllStackCntWhenTimeUp`.
    pub(crate) empties: bool,
    /// `independentCharacterSource`.
    pub(crate) by_card: bool,
    /// `priority`, unless it is negative (43546AC).
    pub(crate) priority: Option<i32>,
    /// `priorityBBKeys`.
    pub(crate) priority_keys: Vec<String>,
    /// `onEventPriority` with `overrideOnEventPriority`, which takes the place of that of the template.
    pub(crate) event_priority: Option<i32>,
    /// `isDurableBuff`.
    pub(crate) durable: bool,
    /// `isStunnable`: it does not act while its unit is stunned.
    pub(crate) stunnable: bool,
}

impl BuffData {
    /// The entry of the board that has the lifetime (273F6E0).
    pub(crate) fn duration_key(&self) -> &str {
        self.duration_key.as_deref().unwrap_or("duration")
    }

    /// The entry that has the time that a new buff has left (273F710).
    pub(crate) fn remaining_key(&self) -> &str {
        self.remaining_key.as_deref().unwrap_or(REMAINING_TIME)
    }

    /// The board of a new buff: that of whoever gives it, and over it its own entries (273F764-7D8).
    /// One that `strips` takes only the entries addressed to its key (273FB64-C54), but the lifetime
    /// falls back to the whole board (273FC68-FE80).
    pub(crate) fn join(&self, given: &Blackboard) -> Blackboard {
        if !self.strips {
            let mut board = given.clone();
            board.assign(&self.board);
            return board;
        }
        let mut board = given.talent(&self.key);
        board.assign(&self.board);
        let key = self.duration_key();
        if let (false, Some(value)) = (board.has(key), given.number(key)) {
            board.put(key, BlackboardValue::Number(value));
        }
        board
    }

    /// What a buff of these data is if whoever gives it has this board.
    pub fn with(&self, given: &Blackboard) -> Buff {
        let board = self.join(given);
        let lifetime = self.lifetime(&board);
        Buff {
            key: self.key.clone(),
            lifetime: (lifetime >= Fp::from(0)).then_some(lifetime),
            modifiers: self.modifiers(&board, 1),
            flags: self.flags.clone(),
        }
    }

    /// Its nominal lifetime with the `board` of the buff itself, which without an end is -1 (273F7F0-870).
    pub(crate) fn lifetime(&self, board: &Blackboard) -> Fp {
        match self.life {
            LifeType::Immediately => Fp::from(0),
            LifeType::Limited => number(board, self.duration_key()).unwrap_or(self.lifetime),
            LifeType::Infinity => Fp::from(-1),
        }
    }

    /// How often it triggers by itself, below zero without a limit, and when (273F8EC-273FA40).
    pub(crate) fn trigger(&self, board: &Blackboard) -> (i32, PrecisePeriodicTimer) {
        let Some(trigger) = &self.trigger else {
            return (0, PrecisePeriodicTimer::new(Fp::from(0)));
        };
        let interval = number(board, "interval").unwrap_or(trigger.interval);
        let mut timer = PrecisePeriodicTimer::new(interval);
        if !trigger.waits {
            timer.make_ready();
        }
        let first = number(board, "first_trigger_interval").unwrap_or(trigger.first);
        if !first.below(Fp::from(0)) {
            timer.set_remaining(first);
        }
        (board.int("trig_cnt").unwrap_or(trigger.count), timer)
    }

    /// 274015C: each counts as often as the `stack` says.
    pub(crate) fn modifiers(&self, board: &Blackboard, stack: i32) -> Vec<Modifier> {
        let modifier = |change: &Change| {
            let own = change.key.and_then(|key| number(board, key));
            Modifier {
                attribute: change.attribute,
                operation: change.operation,
                value: own.unwrap_or(change.value) * Fp::from(stack),
            }
        };
        self.changes.iter().map(modifier).collect()
    }

    /// Buff._CalculatePriority 2742CE0, whether or not it can meet others. Without a `priority` it is the
    /// sum of the sizes of the entries that the data name, or else that of the `modifiers`.
    pub(crate) fn priority(&self, board: &Blackboard, modifiers: &[Modifier]) -> i32 {
        if let Some(priority) = self.priority {
            return priority;
        }
        let zero = Fp::from(0);
        let sum = if self.priority_keys.is_empty() {
            let sums = |m: &&Modifier| m.operation != Operation::FinalScaler;
            let values = modifiers.iter().filter(sums).map(|m| m.value);
            values.fold(zero, |sum, value| sum + value)
        } else {
            let values = self.priority_keys.iter();
            let values = values.map(|key| number(board, key).unwrap_or(zero));
            values.fold(zero, |sum, value| sum + value.max(-value))
        };
        (sum * Fp::from(1000)).round().as_int()
    }

    /// OverrideGroup._LoadFromInitialBuff 274C574.
    pub(crate) fn limits(&self, board: &Blackboard) -> Limits {
        let Limits { kind, most, valid } = self.limits;
        let (most, valid) = match kind {
            OverrideType::Stack => (
                board.int("max_stack_cnt").unwrap_or(most),
                board.int("max_valid_stack_cnt").unwrap_or(valid),
            ),
            _ => (1, -1),
        };
        Limits { kind, most, valid }
    }

    /// BuffData.GetOverrideKey 4354718: the group in which it competes with others.
    pub(crate) fn group(&self) -> Option<&str> {
        let own = self.named.as_ref().unwrap_or(&self.key);
        (!self.alone).then_some(own)
    }
}

/// Blackboard.TryGetFP.
fn number(board: &Blackboard, key: &str) -> Option<Fp> {
    board.number(key).map(Fp::from_float)
}

/// One of `add_buff`, which names neither a group nor a priority.
impl From<Buff> for BuffData {
    fn from(buff: Buff) -> Self {
        let change = |m: &Modifier| Change {
            attribute: m.attribute,
            operation: m.operation,
            key: None,
            value: m.value,
        };
        Self {
            template: None,
            life: match buff.lifetime {
                Some(_) => LifeType::Limited,
                None => LifeType::Infinity,
            },
            lifetime: buff.lifetime.unwrap_or(Fp::from(0)),
            duration_key: None,
            remaining_key: None,
            trigger: None,
            strips: false,
            board: Blackboard::default(),
            changes: buff.modifiers.iter().map(change).collect(),
            flags: buff.flags,
            alone: false,
            named: None,
            limits: Limits {
                kind: OverrideType::Default,
                most: 1,
                valid: -1,
            },
            refills: false,
            empties: false,
            by_card: false,
            priority: None,
            priority_keys: Vec::new(),
            event_priority: None,
            durable: false,
            stunnable: false,
            key: buff.key,
        }
    }
}

/// A buff as an ability, a talent, a hit or a node gives it.
#[derive(Clone, Debug)]
pub(crate) struct AbilityBuff {
    pub data: Arc<BuffData>,
    /// The board of whoever gives it.
    pub board: Arc<Blackboard>,
}
