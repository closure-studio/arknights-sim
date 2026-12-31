//! CardHoldTalent.GetModifier. Only values copied out of the preview survive it.
use super::{B, CardRef, Class, Fields, Fp, Result, TalentClass, TalentSpec, Unused, Value};
use crate::entity::card::{CardBuff, CardState, Hold, HoldClass, Lifetime};
use std::sync::Arc;

#[derive(Debug)]
struct Thorn {
    count: i32,
    motion: crate::stage::map::MotionMode,
}
pub(in crate::parts) fn thorn(f: &mut dyn Fields) -> Result<Class> {
    use crate::stage::map::MotionMode;
    // CardHoldTalent exposes this only to the card UI (2A790AC, 2A7F100).
    f.ignore(Unused::Battle, &["_cardEffectPluginName"]);
    let motion = match f.whole("_motion")? {
        0 => MotionMode::Walk,
        1 => MotionMode::Fly,
        _ => return Err(f.reject("_motion", crate::read::Rule::Data("require a MotionMode"))),
    };
    Ok(Arc::new(Thorn {
        count: f.whole("_passableCnt")?,
        motion,
    }))
}
impl TalentClass for Thorn {
    fn hold(&self, b: &mut B, c: CardRef, spec: &TalentSpec) {
        use crate::parts::projectile::extra::Tiles;
        let count = spec.data.board.int("cnt").unwrap_or(self.count);
        if count < 1 {
            return;
        }
        let mut tiles = Tiles::default();
        // 2A7F29C/7BC: include the entire passable run, not just its first count cells.
        for (axis, line) in tiles.lines.iter_mut().enumerate() {
            let step = |mut p: crate::stage::GridPosition, by| {
                if axis == 0 {
                    p.col += by;
                } else {
                    p.row += by;
                }
                p
            };
            let valid = |p| b.on_map(p) && b.map().passable(p, self.motion);
            for from in b.all_tiles().filter(|&p| valid(p) && !valid(step(p, -1))) {
                let mut n = 1;
                while valid(step(from, n)) {
                    n += 1;
                }
                if n >= count {
                    line.extend((0..n).map(|i| step(from, i)));
                }
            }
        }
        let handle = b.extra_data.insert(Box::new(tiles));
        b.card_shared(c).extra = Some(handle);
    }
}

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
    // 2A864D0 only draws on the card.
    f.ignore(Unused::Battle, &["_cardEffectPluginName"]);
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
