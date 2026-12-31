use super::{Site, one_of, target};
use crate::engine::{
    BattleController as B,
    BlackboardValue::Number,
    Fp, PlayerSide,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::{COMPARE, mode::Sandbox};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};

#[derive(Clone, Copy, Debug)]
enum Clock {
    Frame,
    User,
    Fixed,
}

#[derive(Debug)]
enum Live {
    Time(String, Clock),
    Timeline(String, bool),
    Prd(String, String, String),
    Cost(String, bool, [bool; 3]),
    Progress(Target, String, [bool; 3]),
    Collect(Target),
    Resource(Target, bool),
    Placed(Target),
    AddTile {
        root: bool,
        old: bool,
        who: Target,
        key: String,
        addition: f32,
        from: Option<String>,
    },
    Rewrite {
        owner: bool,
        old: bool,
        kill: bool,
        edit: Option<Edit>,
    },
    TileOptions(Option<i32>),
    TileMode(Vec<i32>, bool),
    RefreshTile(Target),
    Switch {
        owner: bool,
        reed: bool,
        result: bool,
        op: Operation,
    },
    Trigger(Target, String, Option<Vec<String>>),
}
#[derive(Debug)]
pub(super) struct Edit {
    advanced: Option<i32>,
    build: Option<i32>,
    pass: Option<u8>,
    obstacle: Option<bool>,
    high: Option<bool>,
    overlap: Option<f32>,
}
#[derive(Debug)]
enum Operation {
    Index(i32),
    Dec(String),
    Flip,
}

type Node = Result<Box<dyn ActionNode>>;
pub(in crate::parts) fn time(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = super::optional_key(o, "_blackboardKey")?.unwrap_or_default();
    let clock = one_of(
        o,
        "_clock",
        &[
            ("FIXED_FRAME_COUNT", Clock::Frame),
            ("USER_FIXED_PLAY_TIME", Clock::User),
            ("FIXED_PLAY_TIME", Clock::Fixed),
        ],
        Data("require a play clock"),
    )?;
    Ok(Box::new(Live::Time(key, clock)))
}

pub(in crate::parts) fn timeline(o: &mut Object<'_>, start: bool) -> Node {
    let key = super::optional_key(o, "_timelineKey")?.unwrap_or_default();
    Ok(Box::new(Live::Timeline(
        format!("dynamic_var@{key}"),
        start,
    )))
}

pub(in crate::parts) fn prd(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Prd(
        o.string("_probKey")?.into(),
        o.string("_prdKey")?.into(),
        o.string("_prdKeyFromBb")?.into(),
    )))
}
pub(in crate::parts) fn cost(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Cost(
        o.string("_blackboardKey")?.into(),
        o.bool("_considerNegativeCost")?,
        one_of(o, "_compareType", &COMPARE, Data("require CompareType"))?,
    )))
}
pub(in crate::parts) fn progress(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Progress(
        target(o, "_ownerType")?,
        o.string("_levelProgressKey")?.into(),
        one_of(o, "_condType", &COMPARE, Data("require CompareType"))?,
    )))
}
pub(in crate::parts) fn collect(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Collect(target(o, "_target")?)))
}
pub(in crate::parts) fn resource(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Resource(
        target(o, "_target")?,
        o.bool("_checkFull")?,
    )))
}
pub(in crate::parts) fn placed(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::Placed(target(o, "_targetType")?)))
}
pub(in crate::parts) fn add_tile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::AddTile {
        root: o.bool("_useTargetRootTile")?,
        old: o.bool("_useTargetOldTile")?,
        who: target(o, "_targetType")?,
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        addition: o.float("_addition")?,
        from: o.word("_additionKey")?,
    }))
}
pub(super) fn action_tile(
    b: &B,
    s: &Snapshot,
    who: Target,
    root: bool,
    old: bool,
) -> Option<crate::stage::GridPosition> {
    if root {
        b.root_tile(b.action_target(s, who)?)
    } else if old {
        let id = b.action_target(s, who)?;
        b.is_enemy(id).then(|| b.enemy(id).old_tile).flatten()
    } else {
        s.tile
    }
}
pub(in crate::parts) fn rewrite(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let edit = if o.bool("_restoreTileOptions")? {
        o.ignore(
            Unused::Battle,
            &[
                "_keepCurrentAdvancedBuildableMask",
                "_advancedBuildableMask",
                "_keepCurrentPassableMask",
                "_passableMask",
                "_keepCurrentBuildableType",
                "_buildableType",
                "_keepCurrentObstacleLike",
                "_isObstacleLike",
                "_keepCurrentHeightType",
                "_heightType",
                "_keepCurrentOverlapHeight",
                "_overlapHeight",
            ],
        );
        None
    } else {
        Some(Edit::read(o, true)?)
    };
    Ok(Box::new(Live::Rewrite {
        owner: o.bool("_useOwnerRootTile")?,
        old: o.bool("_useTargetOldTile")?,
        kill: o.bool("_killLocatedIfNotBuildable")?,
        edit,
    }))
}

impl Edit {
    pub(super) fn read(o: &mut Object<'_>, height: bool) -> Result<Self> {
        macro_rules! field {
            ($flag:literal, $name:literal, $read:expr) => {
                if o.bool($flag)? {
                    o.leave(&[$name]);
                    None
                } else {
                    Some($read)
                }
            };
        }
        Ok(Self {
            advanced: field!(
                "_keepCurrentAdvancedBuildableMask",
                "_advancedBuildableMask",
                o.mask("_advancedBuildableMask", crate::parts::tile::ADVANCED)?
            ),
            build: field!(
                "_keepCurrentBuildableType",
                "_buildableType",
                o.mask("_buildableType", crate::parts::target::options::BUILDABLE)?
            ),
            pass: field!(
                "_keepCurrentPassableMask",
                "_passableMask",
                o.mask(
                    "_passableMask",
                    &[("NONE", 0), ("WALK_ONLY", 1), ("FLY_ONLY", 2), ("ALL", 3)]
                )? as u8
            ),
            obstacle: field!(
                "_keepCurrentObstacleLike",
                "_isObstacleLike",
                o.bool("_isObstacleLike")?
            ),
            high: if height {
                field!(
                    "_keepCurrentHeightType",
                    "_heightType",
                    one_of(
                        o,
                        "_heightType",
                        &[("HIGHLAND", true), ("LOWLAND", false)],
                        Data("require HeightType")
                    )?
                )
            } else {
                None
            },
            overlap: if height {
                field!(
                    "_keepCurrentOverlapHeight",
                    "_overlapHeight",
                    o.float("_overlapHeight")?
                )
            } else {
                None
            },
        })
    }
}

pub(super) fn edit_tile(
    b: &mut B,
    at: crate::stage::GridPosition,
    edit: Option<&Edit>,
    kill: bool,
) -> bool {
    let ok = if let Some(e) = edit {
        let mut tile = b.tile(at).clone();
        if let Some(mask) = e.advanced {
            tile.conditions = mask
        }
        if let Some(mask) = e.pass {
            tile.passable = mask
        }
        if let Some(build) = e.build {
            tile.buildable = build
        }
        if let Some(high) = e.high {
            tile.highland = high
        }
        if let Some(block) = e.obstacle {
            tile.cost = tile.class.move_cost(block)
        }
        let ok = b.try_tile(at, tile, e.obstacle == Some(true));
        if let Some(h) = e.overlap.filter(|_| ok) {
            b.tile_mut(at).overlap_height = Some(h)
        }
        ok
    } else {
        b.restore_tile(at);
        true
    };
    if let Some(id) = b
        .bottom(at)
        .filter(|&id| kill && !b.located_buildable(at, id))
    {
        b.suicide(id, true, true);
    }
    ok
}
pub(in crate::parts) fn refresh_tile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::RefreshTile(target(o, "_targetType")?)))
}

pub(in crate::parts) fn tile_options(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mask = if o.bool("_ignoreAdvancedBuildableMask")? {
        o.ignore(Unused::Native, &["_advancedBuildableMask"]);
        None
    } else {
        Some(o.mask("_advancedBuildableMask", crate::parts::tile::ADVANCED)?)
    };
    Ok(Box::new(Live::TileOptions(mask)))
}

pub(in crate::parts) fn tile_mode(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Live::TileMode(
        o.numbers("_modes")?,
        o.bool("_exclude")?,
    )))
}
pub(in crate::parts) fn switch(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let op = match o.string("_operation")? {
        "INDEX" => Operation::Index(o.int("_modeIndex")?),
        "DEC_INDEX" => Operation::Dec(o.string("_decBbKey")?.into()),
        "FLIP_BOOL" => Operation::Flip,
        _ => return Err(o.reject("_operation", Data("require dynamic tile operation"))),
    };
    let reed = o.bool("_specifyTileType")? && o.string("_tileType")? == "REED_TILE";
    o.leave(&["_modeIndex", "_decBbKey", "_tileType"]);
    Ok(Box::new(Live::Switch {
        owner: o.bool("_useOwnerRootTile")?,
        reed,
        result: o.bool("_useSwitchResult")?,
        op,
    }))
}
pub(in crate::parts) fn trigger(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let keys = if o.bool("_isTriggerSpecificTiles")? {
        Some(o.words("_tileKeys")?)
    } else {
        o.leave(&["_tileKeys"]);
        None
    };
    Ok(Box::new(Live::Trigger(
        target(o, "_sourceType")?,
        o.string("_rangeId")?.into(),
        keys,
    )))
}
pub(super) fn compare(cond: &[bool; 3], lhs: Fp, rhs: Fp) -> bool {
    cond[if lhs.below(rhs) {
        0
    } else if lhs.above(rhs) {
        2
    } else {
        1
    }]
}
fn base(table: &[f32], p: Fp) -> f32 {
    let index = (p * Fp::from(100)).round().as_int();
    if index < 0 {
        return 0.;
    }
    table
        .get(index as usize)
        .or_else(|| table.last())
        .copied()
        .unwrap_or_default()
}
impl ActionNode for Live {
    fn allowed_source(&self) -> SourceType {
        if matches!(self, Self::Progress(..)) {
            BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut B,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 31A8A78: user time excludes the battle's ignored play time.
            Self::Time(key, clock) => {
                if key.is_empty() {
                    return false;
                }
                let value = match clock {
                    Clock::Frame => b.fixed_frame_cnt() as f32,
                    Clock::User => b.user_fixed_play_time().0.as_float(),
                    Clock::Fixed => b.fixed_play_time().as_float(),
                };
                b.write(board, key, Number(value));
                true
            }
            // 32E57AC / 32E2D84 / 4352A90: EnsureBool creates a missing zero even on failure.
            Self::Timeline(key, start) => {
                if *start {
                    b.write(board, key, Number(1.));
                    return true;
                }
                let active = b.board(board).truth(key);
                if active != Some(false) {
                    b.write(board, key, Number(0.));
                }
                active.unwrap_or(false)
            }
            Self::Prd(prob, literal, from) => {
                if literal.is_empty() && from.is_empty() {
                    return false;
                }
                let p = b.fp(board, prob, 0.);
                if p.at_most(Fp::from(0)) {
                    return false;
                }
                let rate = base(&b.game().unwrap().run.prd, p);
                if rate <= 0. {
                    return false;
                }
                let key = if from.is_empty() {
                    literal
                } else {
                    b.board(board).text(from).unwrap_or(literal)
                };
                if key.is_empty() {
                    return false;
                }
                let key = format!("prd#{key}");
                // 32860DC shares the counter on LEVEL, not RandomExtensions' private PRD map.
                let level = b.global_board(2);
                let next = b.board(Some(&level)).int(&key).unwrap_or(0).wrapping_add(1);
                let hit = b.random_imp().dice(rate * next as f32).hit;
                b.write(
                    Some(&level),
                    &key,
                    Number(if hit { 0. } else { next as f32 }),
                );
                hit
            }
            Self::Cost(key, negative, cond) => {
                let side = b
                    .action_target(s, Target::BuffSource)
                    .filter(|&id| b.is_character(id))
                    .map_or(PlayerSide::Default, |id| b.unit(id).player_side);
                let p = b.game().unwrap().player(side);
                let amount = b.fp(board, key, 0.);
                let amount = amount.max(-amount);
                if *negative {
                    compare(cond, Fp::from(p.cost) - amount, Fp::from(p.min_cost))
                } else {
                    compare(cond, Fp::from(p.cost), amount)
                }
            }
            Self::Progress(who, key, cond) => {
                if b.action_target(s, *who).is_none() {
                    return false;
                }
                let input = b.board(board).number(key);
                let value = me.value(b, Fp::from(1));
                if let Some(n) = input {
                    *value = Fp::from_float(n)
                }
                let threshold = *value;
                let scheduler = b.scheduler(b.current_sid());
                // 32D0F14 counts finishes, unlike the killed ratio of the mode.
                let ratio = if scheduler.total == 0 {
                    Fp::from(0)
                } else {
                    Fp::from(scheduler.counts.finished) / Fp::from(scheduler.total)
                };
                compare(cond, ratio, threshold)
            }
            // 3294BE8, 3002054
            Self::Collect(who) => b
                .action_target(s, *who)
                .is_some_and(|id| Sandbox::collect(b, id)),
            Self::Resource(who, full) => b
                .action_target(s, *who)
                .is_some_and(|id| Sandbox::has_resource(b, id, *full)),
            Self::Placed(who) => b
                .action_target(s, *who)
                .is_some_and(|id| Sandbox::placed(b, id)),
            // 32C37A0 / 2996094: add to the live tile board, not the action board.
            Self::AddTile {
                root,
                old,
                who,
                key,
                addition,
                from,
            } => {
                let Some(at) = action_tile(b, s, *who, *root, *old) else {
                    return false;
                };
                let Some(tile) = b.tile_board(at).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let delta = from
                    .as_ref()
                    .and_then(|k| b.board(board).number(k))
                    .unwrap_or(*addition);
                let value = tile.number(key).unwrap_or_default() + delta;
                b.tile_mut(at).board.put(key, Number(value));
                true
            }
            Self::Rewrite {
                owner,
                old,
                kill,
                edit,
            } => {
                let at = action_tile(b, s, Target::BuffOwner, *owner, *old);
                let Some(at) = at else { return false };
                edit_tile(b, at, edit.as_ref(), *kill)
            }
            // 32B8D54 → 2987C34/298D3C0: refresh tile grants, not reborn events or auras.
            Self::RefreshTile(who) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.alive(id)) else {
                    return false;
                };
                let Some(at) = b.root_tile(id) else {
                    return false;
                };
                if let Some(def) = &b.tile(at).terrain {
                    let options = crate::engine::TargetOptions::bind_from(
                        def.options.clone(),
                        b,
                        def.side,
                        crate::engine::ObjectPtr::NULL,
                    );
                    if options.verify(b, id) {
                        b.grant_tile(at, id, false, false);
                        b.grant_tile(at, id, true, false);
                    }
                }
                true
            }
            // 32C2A88: even an ignored mask requires a tile.
            Self::TileOptions(mask) => s
                .tile
                .is_some_and(|at| mask.is_none_or(|m| b.tile(at).conditions == m)),
            // 32B9130–9214: exclusion inverts membership, not the dynamic-tile check.
            Self::TileMode(modes, exclude) => s
                .tile
                .and_then(|g| b.tile_mode(g))
                .is_some_and(|mode| modes.contains(&(mode as i32)) != *exclude),
            Self::Switch {
                owner,
                reed,
                result,
                op,
            } => {
                let at = if *owner {
                    b.action_target(s, Target::BuffOwner)
                        .and_then(|id| b.root_tile(id))
                } else {
                    s.tile
                };
                let Some(at) = at else { return false };
                let Some(mode) = b.tile_mode(at) else {
                    return false;
                };
                if *reed && b.cell(at).find::<crate::parts::tile::Fire>().is_none() {
                    return false;
                }
                let next = match op {
                    Operation::Index(n) => *n,
                    Operation::Flip => (mode as i32 + 1) % 2,
                    Operation::Dec(key) => (mode as i32)
                        .wrapping_sub(if key.is_empty() {
                            1
                        } else {
                            b.board(board).int(key).unwrap_or(1)
                        })
                        .max(0),
                };
                b.switch_tile(at, next as usize) || !result
            }
            Self::Trigger(who, range, keys) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let range = board
                    .and_then(|v| b.board(Some(v)).text("range_id"))
                    .unwrap_or(range);
                if !b.game().unwrap().run.ranges.contains_key(range) {
                    return false;
                }
                for g in b.footprint(range, b.grid(id), b.unit(id).direction) {
                    if b.on_map(g)
                        && keys
                            .as_ref()
                            .is_none_or(|keys| keys.iter().any(|k| k == b.tile(g).key.as_ref()))
                    {
                        b.trigger_tile(g);
                    }
                }
                true
            }
        }
    }
}
