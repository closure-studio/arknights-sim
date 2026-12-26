//! CardHoldTalent.GetModifier. Only values copied out of the preview survive it.
use super::{B, CardRef, Class, Fields, Fp, Result, TalentClass, TalentSpec, Unused, Value};
use crate::entity::card::{CardBuff, CardState, Hold, HoldClass, Lifetime};
use std::sync::Arc;

#[derive(Debug)]
struct Period {
    period: f32,
    init: String,
    add: String,
    max: String,
    value: String,
}
pub(in crate::parts) fn periodic(f: &mut dyn Fields) -> Result<Class> {
    f.ignore(Unused::Battle, &["_cardEffectPluginName"]);
    Ok(Arc::new(Period {
        period: f.real("_period")?,
        init: f.word("_initKey")?.unwrap_or_default(),
        add: f.word("_addKey")?.unwrap_or_default(),
        max: f.word("_maxKey")?.unwrap_or_default(),
        value: f.word("_valueKey")?.unwrap_or_default(),
    }))
}
struct Accumulate {
    period: Fp,
    add: f32,
    max: f32,
    key: String,
}
impl TalentClass for Period {
    fn hold(&self, b: &mut B, c: CardRef, spec: &TalentSpec) {
        let board = &spec.data.board;
        let period = Fp::from_float(board.number("interval").unwrap_or(self.period));
        let read = |k: &str| board.number(k).unwrap_or_default();
        b.card_board(c)
            .put(&self.value, Value::Number(read(&self.init)));
        b.card_mut(c).holds.push(Hold {
            class: Arc::new(Accumulate {
                period,
                add: read(&self.add),
                max: read(&self.max),
                key: self.value.clone(),
            }),
            state: Box::new(Some(period)),
        });
    }
}
impl HoldClass for Accumulate {
    // 2A85E88 invalidates on USING. Leaving USING starts a new period, not the old remainder.
    fn tick(&self, b: &mut B, c: CardRef, state: &mut dyn std::any::Any, dt: Fp) {
        let remaining = state.downcast_mut::<Option<Fp>>().unwrap();
        if b.card(c).state == CardState::Using {
            *remaining = None;
            return;
        }
        let left = remaining.get_or_insert(self.period);
        *left = *left - dt;
        if left.at_most(Fp::default()) {
            let board = b.card_board(c);
            let value = (board.number(&self.key).unwrap_or(0.) + self.add).min(self.max);
            board.put(&self.key, Value::Number(value));
            *left = self.period;
        }
    }
}
#[derive(Debug)]
struct Available {
    key: String,
    mark: String,
}
pub(in crate::parts) fn available(f: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(Available {
        key: f.word("_cardBuffKey")?.unwrap_or_default(),
        mark: f.word("_hostAllowMark")?.unwrap_or_default(),
    }))
}
struct Deny {
    key: String,
    mark: String,
    board: Arc<crate::engine::Blackboard>,
}
impl TalentClass for Available {
    fn hold(&self, b: &mut B, c: CardRef, spec: &TalentSpec) {
        b.card_mut(c).holds.push(Hold {
            class: Arc::new(Deny {
                key: self.key.clone(),
                mark: self.mark.clone(),
                board: spec.raw.clone(),
            }),
            state: Box::new(false),
        });
    }
}
impl HoldClass for Deny {
    // 2A86670: a missing host card also closes the gate.
    fn tick(&self, b: &mut B, c: CardRef, state: &mut dyn std::any::Any, _: Fp) {
        let attached = state.downcast_mut::<bool>().unwrap();
        let allow = b.card_data(c).is_token()
            && b.find_card(c.side, b.card_data(c).linked)
                .is_some_and(|host| b.card(host).buffs.iter().any(|item| item.key == self.mark));
        if allow && *attached {
            *attached = false;
            b.card_mut(c).buffs.retain(|item| item.key != self.key);
            b.recompute_card(c);
        } else if !allow && !*attached {
            b.add_card_buff(
                c,
                CardBuff {
                    checker: None,
                    key: self.key.clone(),
                    board: (*self.board).clone(),
                    ratio: false,
                    owner: crate::engine::ObjectPtr::NULL,
                    stack_key: String::new(),
                    advance: 0,
                    uid: None,
                    source: None,
                    life: Lifetime::Permanent,
                },
            );
            *attached = true;
        }
    }
}
