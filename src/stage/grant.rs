use super::squad::Member;
use crate::entity::{AbilityBuff, LifeType};
use crate::read::Log;
use crate::read::Rule::Buffs;
use std::path::Path;

/// Whom an operator gives a buff.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Holder {
    Own,
    /// Whoever its aura enters: any other operator.
    Others,
    /// Whoever it heals: any operator.
    Healed,
    /// Whoever its global aura reaches: any operator.
    Tagged,
    Enemies,
    /// Whoever a node finds in a battle.
    Anyone,
}

#[derive(Clone)]
enum Rank {
    /// Of a skill. Its start can bring other buffs, which then join a group before it does (274D708,
    /// 274D7A4), so it shares its key with none.
    Skill,
    /// Its priority. DEFAULT lets the buff with the highest one of a group act, and of those the first
    /// (274C914).
    Grouped(i32),
    /// Of a group that takes one buff at a time, whatever its priority.
    Unique,
    /// `disableOverride`: it is in no group.
    Alone,
    /// A push. It is over before it could join a group (274D72C-AC), but its end lets the group with
    /// its key decide again who acts (2741AD8, 27420A4), which a run does not execute.
    Push,
}

/// A buff that an operator can give in a battle.
#[derive(Clone)]
pub(super) struct Grant {
    key: String,
    /// That of its group, which only `overrideKey` makes another one.
    group: String,
    /// Whether `overrideKey` names its group.
    pub named: bool,
    /// `independentCharacterSource`: the native key is `<key>^<card of the source>` (273FB18,
    /// 273FDD8, 94-p56c #2585192). So the buffs of two operators never share it, nor does one without
    /// this flag. A run knows only `key`, so it must not meet such another buff.
    pub independent: bool,
    holder: Holder,
    rank: Rank,
    /// The row that it comes from.
    source: String,
}

impl Grant {
    pub fn skill(given: &AbilityBuff, source: String) -> Self {
        Self {
            named: false,
            independent: false,
            rank: Rank::Skill,
            ..Self::new(given, Holder::Own, source)
        }
    }

    /// What a hit puts on its target.
    pub fn hit(given: &AbilityBuff, source: String) -> Self {
        let mut grant = Self::new(given, Holder::Enemies, source);
        if given.data.life == LifeType::Immediately {
            grant.rank = Rank::Push;
        }
        grant
    }

    pub fn new(given: &AbilityBuff, holder: Holder, source: String) -> Self {
        let AbilityBuff { data, board } = given;
        let board = data.join(board);
        let priority = data.priority(&board, &data.modifiers(&board));
        Self {
            key: data.key.clone(),
            group: data.group().unwrap_or(&data.key).into(),
            named: data.named.is_some(),
            independent: data.by_card,
            holder,
            rank: match data.unique {
                _ if data.alone => Rank::Alone,
                true => Rank::Unique,
                false => Rank::Grouped(priority),
            },
            source,
        }
    }
}

/// Every buff that a squad can give, with the card of the operator that does.
#[derive(Clone, Default)]
pub(super) struct Grants(Vec<(u32, Grant)>);

impl Grants {
    /// Adds those of `m`. Priorities decide only within a group that every buff in it names: all
    /// others with one key that can meet on a unit must have one priority.
    pub fn add(&mut self, log: &Log, m: &Member, grants: Vec<Grant>, file: &Path) {
        for grant in grants {
            if !grant.independent && (grant.key.contains('^') || grant.group.contains('^')) {
                let field = format!("{} buff {}", grant.source, grant.key);
                let rule = "require no ^, behind which native puts the card of a source";
                m.reject(log, file, &field, Buffs(rule));
            }
            let meets = |(other, known): &&(u32, Grant)| {
                let same = *other == m.card;
                known.group == grant.group
                    && match (known.holder, grant.holder) {
                        (Holder::Anyone, _) | (_, Holder::Anyone) => true,
                        (Holder::Enemies, holder) | (holder, Holder::Enemies) => {
                            holder == Holder::Enemies
                        }
                        (Holder::Own, Holder::Own) => same,
                        (Holder::Own, Holder::Others) | (Holder::Others, Holder::Own) => !same,
                        _ => true,
                    }
            };
            for (other, known) in self.0.iter().filter(meets) {
                let rule = match (&known.rank, &grant.rank) {
                    (Rank::Skill, _) | (_, Rank::Skill) => {
                        "require another key than the skill of the operator"
                    }
                    (Rank::Push, Rank::Push) => continue,
                    (Rank::Push, _) | (_, Rank::Push) => "require another key than a push",
                    // The first of them would decide how the group takes the others (274C574).
                    (Rank::Unique, Rank::Grouped(_)) | (Rank::Grouped(_), Rank::Unique) => {
                        "require one overrideType for the buffs with one key on a unit"
                    }
                    (Rank::Grouped(_), Rank::Grouped(_))
                        if known.independent != grant.independent
                            || known.independent && *other != m.card =>
                    {
                        "require one value of independentCharacterSource and, if it is 1, one source"
                    }
                    (Rank::Grouped(one), Rank::Grouped(another))
                        if one != another && !(known.named && grant.named) =>
                    {
                        "require one priority for the buffs with one key on a unit"
                    }
                    _ => continue,
                };
                let beside = format!("squad[{other}].{}", known.source);
                let field = format!("{} beside {beside} buff {}", grant.source, grant.key);
                m.reject(log, file, &field, Buffs(rule));
            }
            self.0.push((m.card, grant));
        }
    }

    /// Whether the operator with `card`, or an enemy if it is `None`, can get a buff with `key`.
    pub fn gives(&self, card: Option<u32>, key: &str) -> bool {
        self.0.iter().any(|(source, grant)| {
            (grant.key == key || grant.group == key)
                && match (grant.holder, card) {
                    (Holder::Anyone, _) => true,
                    (Holder::Enemies, card) => card.is_none(),
                    (Holder::Own, card) => card == Some(*source),
                    (Holder::Others, card) => card.is_some_and(|card| card != *source),
                    (Holder::Healed | Holder::Tagged, card) => card.is_some(),
                }
        })
    }
}
