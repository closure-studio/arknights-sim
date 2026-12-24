use super::read::Result;
use super::squad::Member;
use crate::engine::Fp;
use crate::entity::{Buff, Modifier, Operation};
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
}

enum Rank {
    /// Of a skill. Its start can bring other buffs, which then join a group before it does (274D708,
    /// 274D7A4), so it shares its key with none.
    Skill,
    /// The sum that Buff._CalculatePriority 2742CE0 multiplies by a thousand and rounds: that of the
    /// modifiers, or that of the entries that the buff names for it (2742DEC). DEFAULT lets
    /// the buff with the highest priority of a group act, and of those the first (274C914).
    Grouped(Fp),
    /// `disableOverride`: it is in no group.
    Alone,
    /// A push. It is over before it could join a group (274D72C-AC), but its end lets the group with
    /// its key decide again who acts (2741AD8, 27420A4), which a run does not execute.
    Push,
}

/// A buff that an operator can give in a battle.
pub(super) struct Grant {
    key: String,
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
    pub fn skill(buff: &Buff, source: String) -> Self {
        Self {
            key: buff.key.clone(),
            independent: false,
            holder: Holder::Own,
            rank: Rank::Skill,
            source,
        }
    }

    pub fn push(key: &str, source: String) -> Self {
        Self {
            key: key.into(),
            independent: false,
            holder: Holder::Enemies,
            rank: Rank::Push,
            source,
        }
    }

    pub fn new(buff: &Buff, grouped: bool, holder: Holder, source: String) -> Self {
        let sums = |m: &&Modifier| m.operation != Operation::FinalScaler;
        let values = buff.modifiers.iter().filter(sums).map(|m| m.value);
        let sum = values.fold(Fp::from(0), |sum, value| sum + value);
        Self {
            key: buff.key.clone(),
            independent: false,
            holder,
            rank: if grouped {
                Rank::Grouped(sum)
            } else {
                Rank::Alone
            },
            source,
        }
    }

    /// With the priority `sum` in place of that of its modifiers.
    pub fn ranked(mut self, sum: Fp) -> Self {
        if let Rank::Grouped(own) = &mut self.rank {
            *own = sum;
        }
        self
    }
}

/// Every buff that a squad can give, with the card of the operator that does.
#[derive(Default)]
pub(super) struct Grants(Vec<(u32, Grant)>);

impl Grants {
    /// Adds those of `m`. A run executes a group only as long as its first buff is the one that acts,
    /// so all with one key that can meet on a unit must have one priority.
    pub fn add(&mut self, m: &Member, grants: Vec<Grant>, file: &Path) -> Result<()> {
        for grant in grants {
            if !grant.independent && grant.key.contains('^') {
                let field = format!("{} buff {}", grant.source, grant.key);
                let rule = "require no ^, behind which native puts the card of a source";
                return Err(m.reject(file, &field, rule));
            }
            let meets = |(other, known): &&(u32, Grant)| {
                let same = *other == m.card;
                known.key == grant.key
                    && match (known.holder, grant.holder) {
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
                    (Rank::Grouped(_), Rank::Grouped(_))
                        if known.independent != grant.independent
                            || known.independent && *other != m.card =>
                    {
                        "require one value of independentCharacterSource and, if it is 1, one source"
                    }
                    (Rank::Grouped(one), Rank::Grouped(another)) if one != another => {
                        "require one priority for the buffs with one key on a unit"
                    }
                    _ => continue,
                };
                let beside = format!("squad[{other}].{}", known.source);
                let field = format!("{} beside {beside} buff {}", grant.source, grant.key);
                return Err(m.reject(file, &field, rule));
            }
            self.0.push((m.card, grant));
        }
        Ok(())
    }

    /// Whether the operator with `card`, or an enemy if it is `None`, can get a buff with `key`.
    pub fn gives(&self, card: Option<u32>, key: &str) -> bool {
        self.0.iter().any(|(source, grant)| {
            grant.key == key
                && match (grant.holder, card) {
                    (Holder::Enemies, card) => card.is_none(),
                    (Holder::Own, card) => card == Some(*source),
                    (Holder::Others, card) => card.is_some_and(|card| card != *source),
                    (Holder::Healed | Holder::Tagged, card) => card.is_some(),
                }
        })
    }
}
