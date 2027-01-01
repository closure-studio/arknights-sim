//! Behaviour after assembly: these tests start battles, not component readers.
use super::super::ability_component_tests::{animated, install, spec};
use super::*;
use crate::engine::{AttributeModifier, Buff, BuffData, Operation, ability::AbilityClass};
use crate::entity::{
    AbilityBuff,
    card::{Grant, Lifetime, Policy},
};
use crate::parts::tile::TileHandler;

fn grant(key: &str, template: &str, change: i32) -> Grant {
    let mut data = BuffData::from(Buff {
        key: key.into(),
        flags: vec![],
        lifetime: None,
        modifiers: vec![AttributeModifier {
            attribute: Attribute::Cost,
            operation: Operation::Addition,
            value: Fp::from(change),
        }],
    });
    data.template = Some(template.into());
    data.board.put(
        "cost",
        crate::engine::BlackboardValue::Number(change as f32),
    );
    Grant {
        given: AbilityBuff {
            data: Arc::new(data),
            board: Arc::default(),
        },
        key: key.into(),
        next: true,
        in_hand: false,
        off_hand: false,
        on_switch: true,
        ignore_special: false,
    }
}

// DealWithFaceDirection 3046970 runs the animated step even with no tile, then applies force to the first tile.
