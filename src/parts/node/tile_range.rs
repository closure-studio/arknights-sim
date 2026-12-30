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
    Dynamic {
        modes: Option<Vec<i32>>,
        exclude: bool,
        edit: super::live::Edit,
        kill: bool,
    },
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

pub(in crate::parts) fn dynamic(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let modes = n.get("_modes")?;
    let modes = if modes.value.is_null() {
        None
    } else {
        Some(crate::read::every(modes.items()?.map(|m| m.int()))?)
    };
    Ok(Box::new(Rewrite {
        from: target(n, "_sourceType")?,
        range: optional_key(n, "_rangeId")?.unwrap_or_default(),
        options: Options::Dynamic {
            modes,
            exclude: n.bool("_exclude")?,
            edit: super::live::Edit::read(n, false)?,
            kill: n.bool("_killLocatedIfNotBuildable")?,
        },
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
        if board.is_none() && self.range.is_empty()
            || matches!(self.options, Options::Dynamic { modes: None, .. })
        {
            return false;
        }
        let mut ok = true;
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
                // 32BFCD8 / 32BFF90 / 32C00DC: a failed update does not stop the box scan.
                Options::Dynamic {
                    ref modes,
                    exclude,
                    ref edit,
                    kill,
                } => {
                    if b.tile_mode(g).is_some_and(|mode| {
                        modes.as_ref().unwrap().contains(&(mode as i32)) != exclude
                    }) {
                        ok &= super::live::edit_tile(b, g, Some(edit), kill);
                    }
                }
            }
        }
        ok
    }
}

#[derive(Debug)]
struct TileEffect {
    source: ActionTargetType,
    range: String,
    attack: bool,
    build: Option<i32>,
    key: String,
    index: Arc<crate::parts::effect::Index>,
}

pub(in crate::parts) fn effect(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    n.ignore(Unused::Native, &["_verifyBeforeCreate"]);
    if n.bool("_holdIt")? {
        return Err(n.reject(
            "_holdIt",
            Data("require an effect not retained by the tile"),
        ));
    }
    let build = if n.bool("_specifyBuildType")? {
        Some(n.mask("_buildableType", crate::parts::target::options::BUILDABLE)?)
    } else {
        n.ignore(Unused::Native, &["_buildableType"]);
        None
    };
    let key = optional_key(n, "_effectKey")?.unwrap_or_default();
    let index = if key.is_empty() {
        super::damage::effect_index(
            n,
            site,
            site.board.text("effect").unwrap_or(""),
            "blackboard[effect]",
        )?
    } else {
        super::damage::effect_index(n, site, &key, "_effectKey")?
    };
    Ok(Box::new(TileEffect {
        source: target(n, "_sourceType")?,
        range: optional_key(n, "_rangeId")?.unwrap_or_default(),
        attack: n.bool("_useAttackRange")?,
        build,
        key,
        index,
    }))
}

impl ActionNode for TileEffect {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 32BCFE0: the board/range gate precedes even the attack-selector branch.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.source) else {
            return false;
        };
        if board.is_none() && self.range.is_empty() {
            return false;
        }
        let bb = board.map(|h| b.board(Some(h)));
        let tiles = if self.attack {
            // 32BD354 / 2BC4058: attack (including overrides), not the display selector.
            let Some(attack) = b.raw_channel(id, crate::engine::ability::Channel::Attack) else {
                return true;
            };
            let Some(range) = b
                .ability_selector(&attack)
                .and_then(|sel| b.selector(&sel).range.as_ref())
            else {
                return false;
            };
            b.find_tiles_in_range(range, b.ability_position(id))
        } else {
            let key = bb.and_then(|bb| bb.text("range_id")).unwrap_or(&self.range);
            super::envs::box_of(b, (b.grid(id), b.unit(id).direction), key)
        };
        let key = if self.key.is_empty() {
            bb.and_then(|bb| bb.text("effect")).unwrap_or("").to_owned()
        } else {
            self.key.clone()
        };
        for g in tiles {
            if self.build.is_some_and(|kind| b.tile(g).buildable != kind) {
                continue;
            }
            // 32BD624: CreateEffectAtMapPos has neither a source nor an owner.
            if !key.is_empty() && !self.index.knows(&key) {
                b.refuse_effect(key);
                break;
            }
            self.index.create(b, &key, None, None, false);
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
