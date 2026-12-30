use super::{Site, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
enum Options {
    Restore,
    Night(i32),
    Set(i32, Option<i32>),
}

#[derive(Debug)]
struct Rewrite {
    from: ActionTargetType,
    range: String,
    options: Options,
}

pub(in crate::parts) fn rewrite(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let options = if n.bool("_restoreTileOptions")? {
        n.ignore(
            Unused::Native,
            &[
                "_nightMode",
                "_advancedBuildableMask",
                "_buildableChange",
                "_buildableType",
            ],
        );
        Options::Restore
    } else {
        let mask = n.mask("_advancedBuildableMask", crate::parts::tile::ADVANCED)?;
        if n.bool("_nightMode")? {
            n.ignore(Unused::Native, &["_buildableChange", "_buildableType"]);
            Options::Night(mask)
        } else if n.bool("_buildableChange")? {
            Options::Set(
                mask,
                Some(n.mask("_buildableType", crate::parts::target::options::BUILDABLE)?),
            )
        } else {
            n.ignore(Unused::Native, &["_buildableType"]);
            Options::Set(mask, None)
        }
    };
    Ok(Box::new(Rewrite {
        from: target(n, "_sourceType")?,
        range: n.string("_rangeId")?.into(),
        options,
    }))
}

impl ActionNode for Rewrite {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 32BF570–8C4: an empty result from FindTilesInBox is still success.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.from) else {
            return false;
        };
        if board.is_none() && self.range.is_empty() {
            return false;
        }
        let key = board
            .and_then(|_| b.board(board).text("range_id"))
            .unwrap_or(&self.range);
        for g in super::envs::box_of(b, (b.grid(id), b.unit(id).direction), key) {
            match self.options {
                Options::Restore => b.restore_tile(g),
                Options::Night(mask) => crate::parts::tile::Night::rewrite(b, g, mask),
                Options::Set(mask, build) => {
                    let mut tile = b.tile(g).clone();
                    tile.conditions = mask;
                    tile.buildable = build.unwrap_or(tile.buildable);
                    b.try_tile(g, tile, false);
                }
            }
        }
        true
    }
}

#[derive(Debug)]
enum Change {
    Index(usize),
    Flip,
    Decrement(String),
}
#[derive(Debug)]
struct Switch {
    from: ActionTargetType,
    range: String,
    radius: Option<(String, f32)>,
    keys: Vec<String>,
    empty: bool,
    change: Change,
    count: Option<String>,
    effect: String,
    index: Arc<crate::parts::effect::Index>,
}

pub(in crate::parts) fn switch(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let change = match n.string("_operation")? {
        "INDEX" => {
            n.ignore(Unused::Native, &["_decBbKey"]);
            Change::Index(
                n.int("_modeIndex")?
                    .try_into()
                    .map_err(|_| n.reject("_modeIndex", Data("require a nonnegative tile mode")))?,
            )
        }
        "DEC_INDEX" => {
            n.ignore(Unused::Native, &["_modeIndex"]);
            Change::Decrement(n.string("_decBbKey")?.into())
        }
        "FLIP_BOOL" => {
            n.ignore(Unused::Native, &["_modeIndex", "_decBbKey"]);
            Change::Flip
        }
        _ => return Err(n.reject("_operation", Data("require INDEX, DEC_INDEX or FLIP_BOOL"))),
    };
    let radius = if n.bool("_useRangeRadius")? {
        Some((
            n.string("_rangeRadiusKey")?.into(),
            n.float("_rangeRadius")?,
        ))
    } else {
        n.ignore(Unused::Native, &["_rangeRadiusKey", "_rangeRadius"]);
        None
    };
    let count = if n.bool("_assignChangedCountToBb")? {
        Some(n.string("_countBbKey")?.into())
    } else {
        n.ignore(Unused::Native, &["_countBbKey"]);
        None
    };
    let effect = optional_key(n, "_effectKeyOnTile")?.unwrap_or_default();
    let index = super::damage::effect_index(
        n,
        site,
        site.board.text("effect").unwrap_or(&effect),
        "_effectKeyOnTile",
    )?;
    Ok(Box::new(Switch {
        from: target(n, "_sourceType")?,
        range: n.string("_rangeId")?.into(),
        radius,
        keys: n.words("_checkTileKeys")?,
        empty: n.bool("_requireCharacterNotOn")?,
        change,
        count,
        effect,
        index,
    }))
}

impl ActionNode for Switch {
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
        let Some(id) = b.action_target(s, self.from) else {
            return false;
        };
        if board.is_none() && self.range.is_empty() {
            return false;
        }
        let bb = board.map(|_| b.board(board));
        let effect = bb
            .and_then(|bb| bb.text("effect"))
            .unwrap_or(&self.effect)
            .to_owned();
        let tiles = if let Some((key, default)) = &self.radius {
            let radius = bb.and_then(|bb| bb.number(key)).unwrap_or(*default).max(0.);
            let [x, y, _] = b.root_position(id);
            let map = &b.game().unwrap().stage().map;
            // 2AAA788 visits columns first, unlike all_tiles.
            let mut cells = Vec::new();
            for col in 0..map.width as i32 {
                for row in 0..map.height as i32 {
                    let g = GridPosition { row, col };
                    let (a, z) = g.center();
                    if ((x - a) * (x - a) + (y - z) * (y - z)).sqrt() - radius <= crate::math::EPS {
                        cells.push(g);
                    }
                }
            }
            cells
        } else {
            let key = bb.and_then(|bb| bb.text("range_id")).unwrap_or(&self.range);
            super::envs::box_of(b, (b.grid(id), b.unit(id).direction), key)
        };
        let mut count = 0;
        for g in tiles {
            let Some(mode) = b.tile_mode(g) else {
                continue;
            };
            if self.empty && b.bottom(g).is_some()
                || !self.keys.is_empty() && !self.keys.iter().any(|k| k == b.tile(g).key.as_ref())
            {
                continue;
            }
            let next = match &self.change {
                Change::Index(index) => *index,
                Change::Flip => (mode + 1) % 2,
                Change::Decrement(key) => {
                    let amount = board.and_then(|_| b.board(board).int(key)).unwrap_or(1);
                    (mode as i32).wrapping_sub(amount).max(0) as usize
                }
            };
            if b.switch_tile(g, next) {
                count += 1;
            }
            // 32BA16C plays even on an unchanged tile.
            if !effect.is_empty() {
                if self.index.knows(&effect) {
                    self.index.create(b, &effect, None, None, false);
                } else {
                    b.refuse_effect(effect.clone());
                }
            }
        }
        if let Some(key) = &self.count {
            b.write(board, key, BlackboardValue::Number(count as f32));
        }
        true
    }
}
