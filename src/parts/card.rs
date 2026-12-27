//! Modifiers made by card talents. Targets are cards, not the current incarnation of their owner.
pub(super) mod hold;
pub(crate) mod managed;
pub(crate) mod modifier;
use crate::engine::{
    BattleController as B, Blackboard, BlackboardValue as Value, CardRef, Fp, ObjectPtr,
};
use crate::entity::card::{Card, CardClass, Policy, TokenData};
use crate::entity::{
    AbilityBuff, TalentClass, TalentSpec,
    card::{CardBuff, Grant, Lifetime},
};
use crate::read::{
    Fields, Result,
    Rule::{Cards, Data},
    Unused,
};
use std::sync::Arc;

// Deck creates these classes directly (2784C7C); neither is a serialized MonoBehaviour.
pub(crate) const CARDS: &[(&str, CardClass)] = &[
    (
        "CharacterCard",
        CardClass {
            policy: |_| Policy::Unique,
            price: operator_price,
        },
    ),
    (
        "TokenCard",
        CardClass {
            policy: |token| token.unwrap().policy,
            price: |card, _, _, _| card.snapshot.int(crate::entity::Attribute::Cost),
        },
    ),
];
pub(crate) fn class(token: Option<&TokenData>) -> CardClass {
    let name = if token.is_some() {
        "TokenCard"
    } else {
        "CharacterCard"
    };
    super::find(CARDS, name).unwrap()
}
/// 278CB78: exchange raw cost before either floor and do not touch the refund base.
fn operator_price(card: &Card, step: Fp, cap: Fp, overridden: Option<(i32, i32)>) -> i32 {
    let raw = match overridden {
        Some((price, min)) if min > 0 => price.max(min),
        Some((price, _)) => price,
        None => card.snapshot.int(crate::entity::Attribute::Cost),
    };
    let cap = (cap + card.cap_offset).max(Fp::from(1));
    let mult = (Fp::from(1) + step * Fp::from(card.finishes as i32)).min(cap);
    (Fp::from(raw) * mult).as_int()
}

type Class = Arc<dyn TalentClass>;
#[derive(Debug, Default)]
pub(crate) struct Selector {
    map_tags: Vec<String>,
    categories: i32,
    group: Option<String>,
    branch: Option<String>,
    only: bool,
    except: bool,
    shown: bool,
    state: bool,
    in_hand: bool,
    overrides: bool,
}
impl Selector {
    pub(super) fn read(d: &mut dyn Fields, name: &'static str) -> Result<Self> {
        let mut s = Self::default();
        d.below(name, &mut |v| {
            s.categories = v.mask("categoryMask", crate::parts::target::options::PROFESSIONS)?;
            s.only = v.truth("onlySelectMe")?;
            s.except = v.truth("excludeMe")?;
            s.group = v.word("filterTag")?;
            s.branch = v.word("subprofessionTag")?;
            s.shown = v.truth("excludeNotShowInCardList")?;
            s.state = v.truth("excludeHiddenByCardState")?;
            s.in_hand = v.truth("excludeNotInHand")?;
            s.overrides = v.truth("enableOverride")?;
            s.map_tags = v.words("mapTags")?;
            Ok(())
        })?;
        Ok(s)
    }
    /// Deck.CardSelector.Verify 279F204. The source really is a card, even during preview.
    pub(crate) fn verify(&self, b: &B, source: Option<CardRef>, target: CardRef) -> bool {
        let data = b.card_data(target);
        if self.shown && !b.shown_in_list(target) {
            return false;
        }
        if self.state && b.hidden_by_state(target) {
            return false;
        }
        if !self.map_tags.is_empty() && !b.contains_map_tag(&self.map_tags) {
            return false;
        }
        if source == Some(target) && self.except {
            return false;
        }
        if self.only {
            return source == Some(target);
        }
        (self.categories == 0 || self.categories & data.profession != 0)
            && self
                .group
                .as_ref()
                .is_none_or(|tag| data.tags.contains(tag))
            && (!self.in_hand || b.in_hand(target))
            && self
                .branch
                .as_ref()
                .is_none_or(|tag| data.sub_profession == *tag)
    }
}
#[derive(Debug, Default)]
struct Targets {
    count: Selector,
    min: usize,
    track: bool,
    apply: Option<Selector>,
}
impl Targets {
    fn read(d: &mut dyn Fields, kind: &Kind) -> Result<Self> {
        let mut t = Self::default();
        d.below("_options", &mut |v| {
            t.count = Selector::read(v, "selector")?;
            t.min = v.whole("minCntToTrig")?.max(0) as usize;
            if matches!(kind, Kind::Buffs(..) | Kind::Minimum(..) | Kind::Heal(..)) {
                if v.truth("useOtherSelectorWhenGetBuff")? {
                    t.apply = Some(Selector::read(v, "selectorWhenGetBuff")?);
                } else {
                    v.ignore(Unused::Native, &["selectorWhenGetBuff"]);
                }
            } else if matches!(kind, Kind::Runtime(..)) {
                t.track = v.truth("trackSourceCardInCardBuff")?;
            }
            Ok(())
        })?;
        Ok(t)
    }
}
#[derive(Debug)]
struct BuffRow {
    in_hand: bool,
    off_hand: bool,
    next: bool,
    ignore_special: bool,
    on_switch: bool,
}
fn read_buffs(d: &mut (impl Fields + ?Sized)) -> Result<Vec<BuffRow>> {
    let mut list = Vec::new();
    d.each("_deckBuffs", &mut |v| {
        let life = v.member(
            "lifeType",
            &[("ALL_THE_TIME", 0), ("UNTIL_NEXT_SPAWN", 1)],
            Data("require a DeckBuffLifeType"),
        )?;
        v.ignore(
            Unused::Battle,
            &["cardAnimWhenDeckbuffAdd", "showToastWhenAffect"],
        );
        if v.whole("cardEffectType")? != 0 {
            return Err(v.reject("cardEffectType", Cards("require no durance effect")));
        }
        list.push(BuffRow {
            in_hand: v.truth("affectInHand")?,
            off_hand: v.truth("affectOutOfHand")?,
            next: life == 1,
            ignore_special: v.truth("ignoreSpecialBuild")?,
            on_switch: !v.truth("wontSpawnWhenRallyPointSwitch")?,
        });
        Ok(())
    })?;
    Ok(list)
}
#[derive(Debug)]
struct Talent {
    targets: Targets,
    kind: Kind,
}
#[derive(Debug)]
enum Kind {
    Cost,
    Initial,
    Scale,
    Minimum(i32, Option<String>, bool, Vec<BuffRow>),
    Buffs(Vec<BuffRow>),
    Heal(i32, Vec<BuffRow>),
    Runtime(i32, Fp, Fp, i32),
    Misc(bool, i32, i32, i32),
}
fn part(kind: Kind, targets: Targets) -> Class {
    Arc::new(Talent { kind, targets })
}
pub(super) fn avatar(d: &mut dyn Fields) -> Result<Class> {
    d.ignore(
        Unused::Battle,
        &[
            "_overrideAvatarIdViaLevel",
            "_overrideAvatarIdViaSkillLevel",
        ],
    );
    super::talent::ordinary(d)
}
pub(super) fn initial(_: &mut dyn Fields) -> Result<Class> {
    Ok(part(Kind::Initial, Targets::default()))
}
pub(super) fn scale(_: &mut dyn Fields) -> Result<Class> {
    Ok(part(Kind::Scale, Targets::default()))
}
pub(super) fn cost(d: &mut dyn Fields) -> Result<Class> {
    Ok(part(
        Kind::Cost,
        Targets {
            count: Selector::read(d, "_selector")?,
            ..Targets::default()
        },
    ))
}
pub(super) fn minimum(d: &mut dyn Fields) -> Result<Class> {
    let delta = d.whole("_minCostDelta")?;
    let rows = read_buffs(d)?;
    let mut key = None;
    let mut max = false;
    d.below("_minCostExtremeSetting", &mut |v| {
        key = v.word("key")?;
        max = v.truth("takeMax")?;
        Ok(())
    })?;
    targeted(d, Kind::Minimum(delta, key, max, rows))
}
fn targeted(d: &mut dyn Fields, kind: Kind) -> Result<Class> {
    let targets = Targets::read(d, &kind)?;
    Ok(part(kind, targets))
}
pub(super) fn buffs(d: &mut dyn Fields) -> Result<Class> {
    let rows = read_buffs(d)?;
    targeted(d, Kind::Buffs(rows))
}
pub(super) fn heal(d: &mut dyn Fields) -> Result<Class> {
    let kind = Kind::Heal(d.whole("_maxCost")?, read_buffs(d)?);
    targeted(d, kind)
}
pub(in crate::parts) fn fixed(d: &mut dyn Fields, name: &'static str) -> Result<Fp> {
    let mut n = 0;
    d.below(name, &mut |v| {
        n = v.wide("_serializedValue")?;
        Ok(())
    })?;
    Ok(Fp::from_raw(n))
}
pub(super) fn runtime(d: &mut dyn Fields) -> Result<Class> {
    let kind = Kind::Runtime(
        d.whole("_runtimeCost")?,
        fixed(d, "_costScale")?,
        fixed(d, "_multiplierOffset")?,
        d.whole("_advancedCardBuildState")?,
    );
    targeted(d, kind)
}
pub(super) fn misc(d: &mut dyn Fields) -> Result<Class> {
    let kind = Kind::Misc(
        d.truth("_dontOccupyDeployCnt")?,
        d.whole("_additionBuildableType")?,
        d.whole("_additionMask")?,
        d.whole("_ignoreBuildableTypeTileTypes")?,
    );
    targeted(d, kind)
}
/// DeckTakeExtraEnemyTalent 2A7ACF8, whose modifier does nothing but that.
#[derive(Debug)]
struct ExtraEnemies;
pub(super) fn extra_enemies(_: &mut dyn Fields) -> Result<Class> {
    Ok(Arc::new(ExtraEnemies))
}
impl TalentClass for ExtraEnemies {
    /// GetEnemyDbRefListFromTalentData 2BF9DC8.
    fn extra_enemies<'a>(&self, board: &'a Blackboard) -> Vec<&'a str> {
        let keys = board.text("take_extra_enemy_key").unwrap_or_default();
        keys.split('|').filter(|_| !keys.is_empty()).collect()
    }
}
impl TalentClass for Talent {
    fn deck_modifier(&self) -> Option<&dyn crate::entity::card::DeckModifier> {
        Some(self)
    }
}
impl crate::entity::card::DeckModifier for Talent {
    fn price_first(&self) -> bool {
        matches!(self.kind, Kind::Cost)
    }
    fn priority(&self, board: &Blackboard) -> Option<i32> {
        match self.kind {
            Kind::Cost if self.targets.count.overrides => {
                Some(board.int("cost").unwrap_or(0).saturating_abs())
            }
            Kind::Runtime(n, ..) if self.targets.track && self.targets.count.overrides => {
                Some(board.int("runtime_cost").unwrap_or(n).saturating_abs())
            }
            _ => None,
        }
    }
    fn init(&self, board: &Blackboard, init: &mut crate::entity::card::DeckInit) {
        // ProcessDeckModifier 278A1D4 restores the default on every unsuccessful hook.
        if !matches!(self.kind, Kind::Runtime(..)) {
            init.cap = None;
        }
        let cost = |default| board.int("cost").unwrap_or(default);
        match &self.kind {
            Kind::Initial => init.initial += cost(0),
            Kind::Minimum(n, key, max, _) => init.add_min(key.as_deref(), *max, cost(*n)),
            Kind::Scale => init.cap = Some(Fp::from_float(board.number("scale").unwrap_or(2.))),
            _ => {}
        }
    }
    fn apply(&self, b: &mut B, source: CardRef, target: CardRef, spec: &TalentSpec) {
        let t = &self.targets;
        if !t
            .apply
            .as_ref()
            .unwrap_or(&t.count)
            .verify(b, Some(source), target)
        {
            return;
        }
        if t.min > 0
            && b.hand(target.side)
                .filter(|&c| t.count.verify(b, Some(source), c))
                .take(t.min)
                .count()
                < t.min
        {
            return;
        }
        let board = &spec.data.board;
        let key = if t.track {
            b.card_data(source).member.character.clone()
        } else {
            String::new()
        };
        let card = b.card_mut(target);
        let rows = match &self.kind {
            Kind::Cost => {
                let a = crate::entity::Attribute::Cost;
                card.snapshot.set(
                    a,
                    card.snapshot.get(a) + Fp::from(board.int("cost").unwrap_or(0)),
                );
                return;
            }
            Kind::Misc(free, kind, mask, ignore) => {
                if board.truth("dont_occupy_deploy_cnt").unwrap_or(*free) {
                    card.base.occupy = 0;
                }
                card.base.buildable |= board.int("buildable_type").unwrap_or(*kind);
                card.base.advanced |= board.int("advanced_buildable_mask").unwrap_or(*mask);
                card.base.ignore_types |= board
                    .int("ignore_buildable_type_tile_types")
                    .unwrap_or(*ignore);
                return;
            }
            Kind::Runtime(cost, scale, offset, state) => {
                let mut data = Blackboard::default();
                for (key, n) in [
                    ("value", board.int("runtime_cost").unwrap_or(*cost) as f32),
                    (
                        "cost_scale",
                        board.number("cost_scale").unwrap_or(scale.as_float()),
                    ),
                    ("multiplier_max_offset", offset.as_float()),
                ] {
                    data.put(key, Value::Number(n));
                }
                card.buffs.push(CardBuff {
                    checker: None,
                    key,
                    advance: *state,
                    stack_key: String::new(),
                    board: data,
                    ratio: false,
                    owner: ObjectPtr::NULL,
                    uid: None,
                    source: None,
                    life: Lifetime::Next,
                });
                return;
            }
            Kind::Buffs(rows) | Kind::Minimum(_, _, _, rows) => rows,
            Kind::Heal(max, rows)
                if card.snapshot.int(crate::entity::Attribute::Cost)
                    <= board.int("cost").unwrap_or(*max) =>
            {
                rows
            }
            _ => return,
        };
        for (row, data) in rows.iter().zip(spec.grants.iter().flatten()) {
            card.grants.push(Grant {
                key: data.key.to_string(),
                given: AbilityBuff {
                    data: data.clone(),
                    board: board.clone(),
                },
                ignore_special: row.ignore_special,
                on_switch: row.on_switch,
                next: row.next,
                in_hand: row.in_hand,
                off_hand: row.off_hand,
            });
        }
    }
}
