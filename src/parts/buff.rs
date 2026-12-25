//! What the data of a buff makes of the board of its source.
use crate::engine::{Blackboard, BlackboardValue, Fp};
use crate::entity::{Attribute, Modifier, Operation};
use crate::read::Rule::{Data, Nodes};
use crate::read::{Faults, Result, every};

/// AttributeType: the blackboard key of a modifier is the name of its enum member, in any case
/// (2740418), and its number is the panel slot.
pub(crate) const ATTRIBUTES: [(Attribute, &str); 10] = [
    (Attribute::MaxHp, "max_hp"),
    (Attribute::Atk, "atk"),
    (Attribute::Def, "def"),
    (Attribute::Res, "magic_resistance"),
    (Attribute::AttackSpeed, "attack_speed"),
    (Attribute::BaseAttackTime, "base_attack_time"),
    (Attribute::HpRecovery, "hp_recovery_per_sec"),
    (
        Attribute::HpRecoveryByMaxHp,
        "hp_recovery_per_sec_by_max_hp_ratio",
    ),
    (Attribute::TauntLevel, "taunt_level"),
    (Attribute::BlockCnt, "block_cnt"),
];

/// Of a buff with an end.
pub(crate) const LIFETIME: &str = "require at least 42950 raw (10 us)";

/// The entry that has the lifetime of a buff.
pub(crate) const DURATION: &str = "duration";

/// One AttributeModifier.
pub(crate) struct Change {
    pub attribute: Attribute,
    pub operation: Operation,
    /// The entry of the board that replaces `value`, for `loadFromBlackboard` (27403D4-46C).
    pub key: Option<&'static str>,
    pub value: f32,
}

/// The number under `key`, or `absent` without such an entry.
pub(crate) fn number(f: &Faults<'_>, board: &Blackboard, key: &str, absent: f32) -> Result<Fp> {
    let field = format!("blackboard[{key}]");
    let value = match board.get(key) {
        Some(BlackboardValue::Number(n)) => *n,
        Some(BlackboardValue::String(_)) => {
            return Err(f.reject(&field, Data("require a number")));
        }
        None => absent,
    };
    if value.abs() < 2147483648. {
        Ok(Fp::from_float(value))
    } else {
        let rule = Data("require binary32 within FP range");
        Err(f.reject(&field, rule))
    }
}

/// The modifiers of a buff with this `board`.
pub(crate) fn modifiers(
    f: &Faults<'_>,
    changes: &[Change],
    board: &Blackboard,
) -> Result<Vec<Modifier>> {
    every(changes.iter().map(|change| {
        let value = match change.key {
            Some(key) => number(f, board, key, change.value)?,
            None => Fp::from_float(change.value),
        };
        Ok(Modifier {
            attribute: change.attribute,
            operation: change.operation,
            value,
        })
    }))
}

/// The entry that the action Knockback reads (327A4BC).
pub(crate) const FORCE: &str = "force";

/// The level of a push: none without an entry.
pub(crate) fn force(f: &Faults<'_>, board: &Blackboard) -> Result<i32> {
    let level = number(f, board, FORCE, 0.)?;
    let force = level.as_float() as i32;
    if Fp::from(force) == level {
        Ok(force)
    } else {
        let field = format!("blackboard[{FORCE}]");
        Err(f.reject(&field, Nodes("require a whole number")))
    }
}
