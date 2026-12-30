//! Conditions on the current mode, the deployed direction and the attached abilities.
use super::{Site, one_of, target};
use crate::engine::{
    BattleController, Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data};

pub(in crate::parts) mod fear;
pub(in crate::parts) mod skill;
pub(in crate::parts) mod state;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum TileFilter {
    Height(bool),
    Count { ignore_occupied: bool },
}

#[derive(Debug)]
enum Action {
    Tiles(TileFilter, Comparison),
    Front(Target, Target, bool),
    Extend {
        owner: Target,
        name: String,
        key: String,
        wait: bool,
        keep: bool,
    },
}

pub(in crate::parts) fn tiles(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Tiles(
        TileFilter::Height(one_of(
            o,
            "_targetTileType",
            &[("LOWLAND", false), ("HIGHLAND", true)],
            Data("require a tile height"),
        )?),
        Comparison::read(o, "_condType")?,
    )))
}

pub(in crate::parts) fn tile_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Tiles(
        TileFilter::Count {
            ignore_occupied: o.bool("_ignoreContainsCharacter")?,
        },
        Comparison::read(o, "_condType")?,
    )))
}

pub(in crate::parts) fn front(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Front(
        target(o, "_source")?,
        target(o, "_target")?,
        o.bool("_includeSameLine")?,
    )))
}

pub(in crate::parts) fn extend(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Extend {
        owner: target(o, "_ownerType")?,
        name: o.string("_abilityName")?.into(),
        key: o.string("_extendTimeKey")?.into(),
        wait: o.bool("_waitFirstPeriod")?,
        keep: o.bool("_keepPassedTime")?,
    }))
}

impl ActionNode for Action {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 32ED204 / 32ED5B4 and 32EC6A8 / 32ECB6C: both sources are BUFF_OWNER.
            Self::Tiles(filter, cmp) => {
                let (Some(board), Some(id)) = (
                    board,
                    b.action_target(s, Target::BuffOwner)
                        .filter(|&id| b.is_character(id)),
                ) else {
                    return false;
                };
                let Some(selector) = b.mode_selector(id) else {
                    return false;
                };
                let count = b
                    .find_tiles(&selector)
                    .into_iter()
                    .filter(|&at| match filter {
                        TileFilter::Height(high) => b.tile(at).highland == *high,
                        TileFilter::Count { ignore_occupied } => {
                            !ignore_occupied || b.bottom(at).is_none()
                        }
                    })
                    .count();
                cmp.test(
                    Fp::from(count as i32),
                    Fp::from(b.board(Some(board)).int("cnt").unwrap_or(0)),
                )
            }
            // 32DE57C: facing is independent of which way the attack animation looks.
            Self::Front(source, target, same) => {
                let (Some(from), Some(to)) =
                    (b.action_target(s, *source), b.action_target(s, *target))
                else {
                    return false;
                };
                let (r, c) = crate::stage::map::FOUR[b.unit(from).direction as usize];
                let (a, t) = (b.grid(from), b.grid(to));
                let dot = (t.row - a.row) * r + (t.col - a.col) * c;
                dot > 0 || *same && dot == 0
            }
            // 32FEA64: a valid owner succeeds even when the ability isn't attached.
            Self::Extend {
                owner,
                name,
                key,
                wait,
                keep,
            } => {
                let Some(id) = b.action_target(s, *owner) else {
                    return false;
                };
                if let Some(a) = b.named_ability(id, name) {
                    let period = b.fp(board, key, 0.) + b.ability(&a).cooldown.period;
                    b.update_cooldown(&a, period, *wait, *keep);
                }
                true
            }
        }
    }
}
