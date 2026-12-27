//! DeckManagedCardBuffController (279E6FC, 279E8D0, 279EB10).
use super::*;
use crate::engine::ability::BehaviourClass;
use crate::entity::{
    AbilityEvent, AbilityRef, PartState, SkillBehaviour, SkillEvent,
    card::{Aura, DeckAura},
};
use crate::parts::target::tile::{compare, compare_type};

#[derive(Debug)]
struct ByPosition {
    rows: Vec<BuffRow>,
    buffs: crate::engine::ability::BuffList,
    key: String,
    group: String,
    card: bool,
    ratio: bool,
    comparison: i32,
}
pub(in crate::parts) fn aura(
    r: &mut crate::parts::ability::read::Row<'_>,
) -> Result<Arc<dyn BehaviourClass>> {
    Ok(Arc::new(ByPosition {
        rows: read_buffs(r)?,
        buffs: r.buffs("_deckBuffs")?,
        key: r.word("_cardBuffKey")?.unwrap_or_default(),
        group: r.word("_overrideId")?.unwrap_or_default(),
        card: r.truth("_containsCardBuff")?,
        ratio: r.truth("_cardBuffIsRatio")?,
        comparison: compare_type(r, "_compareType")?,
    }))
}
struct Active {
    group: String,
    key: String,
    grants: Vec<Grant>,
    buff: Option<CardBuff>,
    side: crate::engine::PlayerSide,
    token: u32,
    comparison: i32,
}
impl BehaviourClass for ByPosition {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(None::<Aura>)
    }
    /// Svash2DeckAuraBehaviour.OnEvent 311EAB4; freeze the ability board on attachment.
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, event: AbilityEvent) {
        let Some(id) = b
            .ability(a)
            .owner
            .lock(b)
            .filter(|&id| b.is_character(id) && !b.unit(id).dummy)
        else {
            return;
        };
        let side = b.unit(id).player_side;
        if event == AbilityEvent::Detached {
            if let Some(old) = b.behaviour_mut::<Option<Aura>>(a, i).take() {
                b.deck_aura(side, old, false);
            }
        } else if event == AbilityEvent::Attached {
            let board = Arc::new(b.board(Some(&b.ability(a).board)).clone());
            let key = format!("{}#{}", self.key, b.character(id).card_uid);
            let grants = self
                .rows
                .iter()
                .zip(self.buffs.iter())
                .map(|(r, d)| Grant {
                    key: key.clone(),
                    given: AbilityBuff {
                        data: d.clone(),
                        board: board.clone(),
                    },
                    in_hand: r.in_hand,
                    off_hand: r.off_hand,
                    next: r.next,
                    ignore_special: r.ignore_special,
                    on_switch: r.on_switch,
                })
                .collect();
            let buff = self.card.then(|| {
                Definition {
                    key: key.clone(),
                    life: 0,
                    ratio: self.ratio,
                }
                .make((*board).clone())
            });
            let aura: Aura = Arc::new(Active {
                key,
                group: self.group.clone(),
                grants,
                buff,
                side,
                token: b.character_data(id).linked,
                comparison: self.comparison,
            });
            *b.behaviour_mut::<Option<Aura>>(a, i) = Some(aura.clone());
            b.deck_aura(side, aura, true);
        }
    }
}
impl DeckAura for Active {
    fn group(&self) -> &str {
        &self.group
    }
    fn enable(&self, b: &mut B) {
        self.dirty(b);
    }
    /// 311F23C/311F6A8: add missing keys only. OnDisable 311FA30 is empty.
    fn dirty(&self, b: &mut B) {
        let cards: Vec<_> = b.hand(self.side).collect();
        let Some(t) = cards
            .iter()
            .position(|&c| b.card_data(c).is_token() && b.card_data(c).member.card == self.token)
        else {
            return;
        };
        for (i, c) in cards.into_iter().enumerate() {
            if !b.shown_in_list(c)
                || b.card_data(c).is_token()
                || !compare(Fp::from(i as i32), self.comparison, Fp::from(t as i32))
            {
                continue;
            }
            if let Some(grant) = self
                .grants
                .first()
                .filter(|_| !b.card(c).grants.iter().any(|g| g.key == self.key))
            {
                b.card_mut(c).grants.push(grant.clone());
                b.refresh_card_snapshot(c);
            }
            if let Some(buff) = self
                .buff
                .as_ref()
                .filter(|_| !b.card(c).buffs.iter().any(|v| v.key == self.key))
            {
                let mut buff = buff.clone();
                let data = b.card_data(c);
                buff.uid = Some(data.member.card);
                buff.stack_key = data.member.character.clone();
                b.add_card_buff(c, buff);
            }
        }
    }
}

#[derive(Debug)]
struct Definition {
    key: String,
    life: i32,
    ratio: bool,
}
impl Definition {
    fn read(d: &mut dyn Fields, ratio: bool) -> Result<Self> {
        Ok(Self {
            key: d.word("_cardBuffKey")?.unwrap_or_default(),
            ratio,
            life: d.member(
                "_lifeType",
                &[
                    ("UNTIL_NEXT_SPAWN", 0),
                    ("ALL_THE_TIME", 2),
                    ("IMMEDIATELY", 4),
                    ("UNTIL_NEXT_SPAWN_DECK_TRIGGER_ONCE", 5),
                    ("LIMITED", 6),
                ],
                Cards("require a card lifetime without a source buff"),
            )?,
        })
    }
    fn make(&self, board: Blackboard) -> CardBuff {
        CardBuff {
            key: self.key.clone(),
            life: match self.life {
                0 => Lifetime::Next,
                2 => Lifetime::Permanent,
                4 => Lifetime::Immediate,
                5 => Lifetime::AllNext,
                _ => Lifetime::Limited(Fp::from_float(board.number("duration").unwrap_or(0.))),
            },
            board,
            ratio: self.ratio,
            checker: None,
            owner: ObjectPtr::NULL,
            uid: None,
            source: None,
            advance: 0,
            stack_key: String::new(),
        }
    }
}
#[derive(Debug)]
struct Managed {
    buff: Definition,
    board: bool,
    combo: Option<Arc<Selector>>,
    exclude: bool,
}
pub(in crate::parts) fn talent(d: &mut dyn Fields) -> Result<Class> {
    let combo = d.member(
        "_manageType",
        &[("ALL_THE_TIME", 0), ("COMBO_DRAW", 1)],
        Data("require a card management type"),
    )? == 1;
    let ratio = d.truth("_isRatio")?;
    let selector = if combo {
        Some(Arc::new(Selector::read(d, "_selector")?))
    } else {
        d.ignore(Unused::Native, &["_selector"]);
        None
    };
    Ok(Arc::new(Managed {
        buff: Definition::read(d, ratio)?,
        board: d.truth("_createCardBuffByBlackboard")?,
        combo: selector,
        exclude: d.truth("_excludeTokenAndTrap")?,
    }))
}
impl TalentClass for Managed {
    fn hold(&self, b: &mut B, c: CardRef, spec: &TalentSpec) {
        if self.buff.key.is_empty() {
            return;
        }
        let mut buff = self.buff.make(if self.board {
            (*spec.data.board).clone()
        } else {
            Blackboard::default()
        });
        if self.board {
            let d = b.card_data(c);
            buff.uid = Some(d.member.card);
            buff.stack_key = d.member.character.clone();
        }
        if let Some(selector) = &self.combo {
            b.register_combo(
                c,
                Combo {
                    owner: c,
                    selector: selector.clone(),
                    buff,
                    exclude: self.exclude,
                    active: false,
                },
            );
        } else {
            b.card_mut(c).buffs.push(buff);
        }
    }
}
#[derive(Clone)]
pub(crate) struct Combo {
    owner: CardRef,
    selector: Arc<Selector>,
    buff: CardBuff,
    exclude: bool,
    active: bool,
}
#[test]
fn combo_draw_only_changes_on_a_selector_edge() {
    let (mut b, id, other) = crate::engine::edited_neighbours(|_| {});
    let c = b.card_of(id).unwrap();
    let d = b.card_of(other).unwrap();
    let buff = Definition {
        key: "combo".into(),
        life: 2,
        ratio: false,
    }
    .make(Blackboard::default());
    let mut combo = Combo {
        owner: c,
        selector: Arc::new(Selector {
            except: true,
            ..Default::default()
        }),
        buff,
        exclude: false,
        active: false,
    };
    combo.drawn(&mut b, d);
    assert!(b.card(c).combo && !b.card(c).combo_unchanged);
    combo.drawn(&mut b, d);
    assert!(b.card(c).combo_unchanged);
    assert_eq!(
        b.card(c).buffs.iter().filter(|v| v.key == "combo").count(),
        1
    );
    combo.drawn(&mut b, c);
    assert!(!b.card(c).combo && !b.card(c).combo_unchanged);
    assert!(!b.card(c).buffs.iter().any(|v| v.key == "combo"));
}
impl Combo {
    /// ManagedComboDrawCardBuff.OnCardDrawn 279ECA0.
    pub(crate) fn drawn(&mut self, b: &mut B, c: CardRef) {
        if self.exclude && b.card_data(c).profession & (128 | 256) != 0 {
            return;
        }
        let next = self.selector.verify(b, Some(self.owner), c);
        let card = b.card_mut(self.owner);
        card.combo_unchanged = self.active == next || card.combo == next;
        if self.active != next {
            self.active = next;
            card.combo = next;
            if next {
                card.buffs.push(self.buff.clone());
            } else if let Some(i) = card.buffs.iter().position(|v| {
                v.key == self.buff.key && v.uid == self.buff.uid && v.source.is_none()
            }) {
                card.buffs.remove(i);
            }
            b.recompute_card(self.owner);
        }
        if c == self.owner {
            b.card_mut(c).combo_unchanged = false;
        }
    }
}
#[derive(Debug)]
struct WithSkill(Definition, Blackboard);
pub(in crate::parts) fn skill(d: &mut dyn Fields) -> Result<Arc<dyn SkillBehaviour>> {
    let mut board = Blackboard::default();
    for (key, n) in [
        (
            "dont_occupy_deploy_cnt",
            i32::from(d.truth("_dontOccupyDeployCnt")?),
        ),
        ("buildable_type", d.whole("_additionBuildableType")?),
        (
            "advanced_buildable_mask",
            d.whole("_additionalBuildableMask")?,
        ),
    ] {
        board.put(key, Value::Number(n as f32));
    }
    Ok(Arc::new(WithSkill(Definition::read(d, false)?, board)))
}
impl SkillBehaviour for WithSkill {
    /// CardBuffWithSkill.DealAttachInDummy 2E2A208.
    fn event(&self, b: &mut B, _: crate::engine::InstanceId, _: usize, event: SkillEvent) {
        if let SkillEvent::Dummy(c) = event {
            b.card_mut(c).buffs.push(self.0.make(self.1.clone()));
        }
    }
}
