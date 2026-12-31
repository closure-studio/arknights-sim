use super::{Site, target};
use crate::engine::{
    BattleController as B,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::AnimationChange;
use crate::parts::effect::{FILE, Index};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::GridPosition as Grid;
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug)]
enum Animator {
    Replace(Target, Option<AnimationChange>),
    Exclude(Target, Vec<String>, bool),
    RemoveExclude(Target, Vec<String>),
    Skin(Target, String, bool),
}

pub(in crate::parts) fn replace_pairs(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let who = target(o, "_target")?;
    let overwrite = o.bool("_isOverwrite")?;
    let pairs = crate::read::every(o.get("_replaceAnimPairs")?.indexed()?.map(|field| {
        let mut row = field.object()?;
        let keys = [
            row.string("fromAnimKey")?.into(),
            row.string("toAnimKey")?.into(),
        ];
        row.close();
        Ok(keys)
    }))?;
    let mode = if o.bool("_modifyCurrentMode")? {
        o.ignore(Unused::Native, &["_modeIndex"]);
        None
    } else {
        let Ok(i) = usize::try_from(o.int("_modeIndex")?) else {
            return Ok(Box::new(Animator::Replace(who, None)));
        };
        Some(i)
    };
    let change = AnimationChange {
        mode,
        pairs,
        overwrite,
    };
    // 33530C0: all possible destinations must be checked against the receiving unit at load.
    let changes = if site.owns(who) {
        let plan = site.t.animation.as_mut();
        plan.map(|plan| &mut plan.changes).ok_or_else(|| {
            o.reject(
                "_replaceAnimPairs",
                Data("require unit animation preflight"),
            )
        })?
    } else if site.t.on_token && who == Target::BuffOwner {
        &mut site.t.token_changes
    } else {
        return Err(o.reject(
            "_target",
            Data("require animation changes on the loaded unit"),
        ));
    };
    changes.push(change.clone());
    Ok(Box::new(Animator::Replace(who, Some(change))))
}

pub(in crate::parts) fn exclude_keys(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Animator::Exclude(
        target(o, "_target")?,
        o.words("_excludeAnimKeys")?,
        o.bool("_isOverwrite")?,
    )))
}

pub(in crate::parts) fn remove_exclude_keys(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Animator::RemoveExclude(
        target(o, "_target")?,
        o.words("_excludeAnimKeys")?,
    )))
}

pub(in crate::parts) fn skin(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Animator::Skin(
        target(o, "_target")?,
        o.string("_skinKey")?.into(),
        o.bool("_failIfUnchanged")?,
    )))
}

impl ActionNode for Animator {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Self::Replace(who, _)
        | Self::Exclude(who, ..)
        | Self::RemoveExclude(who, _)
        | Self::Skin(who, ..)) = self;
        let Some(id) = b
            .action_target(s, *who)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        match self {
            Self::Replace(_, change) => change
                .as_ref()
                .is_some_and(|c| b.change_animation_pairs(id, c)),
            Self::Exclude(_, keys, overwrite) => b.modify_animation_excluded(id, keys, *overwrite),
            Self::RemoveExclude(_, keys) => b.remove_animation_excluded(id, keys),
            Self::Skin(_, key, fail) => b.unit_mut(id).set_spine_skin(key, *fail),
        }
    }
}

#[derive(Debug)]
enum Where {
    Preview(String, i32),
    Surrounding(Target),
    Projectile {
        direction: Option<i32>,
        from_board: bool,
        collision: bool,
    },
    Unit {
        target: Target,
        source: Target,
        directed: bool,
        hold: bool,
    },
    Line {
        target: Target,
        source: Target,
        host: bool,
        from_target: bool,
    },
    Map {
        coords: Option<(String, String)>,
        source: Option<Target>,
        verify: bool,
        hold: bool,
    },
    Finish(Option<(String, String)>, Target),
    /// The tile where the route of an enemy ends, with whether its effect goes instead of coming.
    RouteEnd(Target, bool),
}
#[derive(Debug)]
struct Create {
    index: Arc<Index>,
    key: String,
    at: Where,
}
fn coords(o: &mut Object<'_>) -> Result<Option<(String, String)>> {
    let (row, col) = (o.string("_tileKeyRow")?, o.string("_tileKeyCol")?);
    Ok((!row.is_empty() && !col.is_empty()).then(|| (row.into(), col.into())))
}
/// Whether these actions put the effect on a tile that holds it (32BB738). Its end is then only FinishMe (299B2C4).
fn holds(actions: &Value, key: &str) -> bool {
    match actions {
        Value::Array(list) => list.iter().any(|v| holds(v, key)),
        Value::Object(fields) => {
            actions["$type"].as_str().map(super::node_name) == Some("CreateTileEffect")
                && actions["_holdIt"] == true
                && actions["_effectKey"] == key
                || fields.values().any(|v| holds(v, key))
        }
        _ => false,
    }
}
fn read(o: &mut Object<'_>, site: &Site<'_, '_>, at: Where) -> Result<Box<dyn ActionNode>> {
    let prefabs = site.t.prefabs;
    let preview = matches!(at, Where::Preview(..));
    let (field, key) = if preview {
        (
            "_overridePreviewEffect",
            o.get("_overridePreviewEffect")?
                .nullable_string()?
                .unwrap_or_default(),
        )
    } else {
        ("_effectKey", o.string("_effectKey")?)
    };
    let board_first = preview || matches!(at, Where::Surrounding(_));
    let dynamic = board_first || matches!(at, Where::Unit { .. } | Where::Line { .. });
    // 31D9C40 / 336410C / 3214CA0: consult the board even with a nonempty default.
    let requested = if board_first || dynamic && key.is_empty() {
        site.board.text("effect").unwrap_or(key)
    } else {
        key
    };
    // 32BB474: an empty tile key can still take an unverified value from the board.
    let action = dynamic
        || matches!(at, Where::Projectile { .. } | Where::RouteEnd(..))
        || matches!(at, Where::Map { .. }) && prefabs.visual_action(key)
        || matches!(at, Where::Finish(..)) && prefabs.visual_action(key) && {
            let own = site.names.last();
            own.is_some_and(|(name, _)| holds(&site.t.raw[*name]["eventToActions"], key))
        };
    let (index, file) = if action && prefabs.effects.is_none() {
        (
            &prefabs.action_effects,
            prefabs.manifest.with_file_name("actions").join(FILE),
        )
    } else {
        (&prefabs.effects, prefabs.manifest.with_file_name(FILE))
    };
    let missing = match index {
        None if !action || !requested.is_empty() => Some("require effect_index.json"),
        Some(i) if !requested.is_empty() && !i.knows(requested) => {
            Some("require an effect or explicit null")
        }
        _ => None,
    };
    if let Some(rule) = missing {
        return Err(site.user.log.refuse(
            &file,
            format!("{}.{field} ({requested})", site.user.path),
            Data(rule),
        ));
    }
    if matches!(at, Where::Line { .. }) && index.as_ref().is_some_and(|i| i.line_emitters.is_none())
    {
        return Err(site.user.log.refuse(
            &file.with_file_name("sources.json"),
            format!("{}.{field} ({requested})", site.user.path),
            Data("require the effect component inventory"),
        ));
    }
    Ok(Box::new(Create {
        index: index.clone().unwrap_or_default(),
        key: key.into(),
        at,
    }))
}
pub(in crate::parts) fn projectile(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // 3212F8C: an empty launch-time pair list keeps the literal key.
    if o.bool("_hookProjectileEffectReplacePairs")?
        && !matches!(site.t.launching.as_slice(), [(_, true)])
    {
        return Err(o.reject(
            "_hookProjectileEffectReplacePairs",
            Data("require a known launcher without skin _replaceEffectPairs"),
        ));
    }
    let at = if o.bool("_useAsParent")? {
        o.ignore(
            Unused::Native,
            &["_direction", "_loadDirectionFromBB", "_useCollisionTarget"],
        );
        Where::Projectile {
            direction: None,
            from_board: false,
            collision: false,
        }
    } else {
        Where::Projectile {
            direction: Some(super::spatial::cardinal(o, false)?),
            from_board: o.bool("_loadDirectionFromBB")?,
            collision: o.bool("_useCollisionTarget")?,
        }
    };
    read(o, site, at)
}

pub(in crate::parts) fn preview(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    if o.string("_showType")? != "FROM_BRANCH" {
        return Err(o.reject("_showType", Data("require a branch preview")));
    }
    o.ignore(Unused::Native, &["_targetType", "_fromCurrentPos"]);
    let at = Where::Preview(
        super::optional_key(o, "_branchId")?.unwrap_or_default(),
        o.int("_actionIndex")?,
    );
    read(o, site, at)
}

/// 3214004: actions.py checks every indexed literal against skin replacement sources.
pub(in crate::parts) fn hook_projectile(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = o.field.value.get("_effectKey").and_then(|v| v.as_str());
    let verified = site.t.prefabs.action_effects.as_ref();
    if !key.is_some_and(|k| !k.is_empty() && verified.is_some_and(|i| i.knows(k))) {
        return Err(o.reject(
            "_effectKey",
            Data("require a literal with verified projectile routing in actions/effect_index.json"),
        ));
    }
    create(o, site)
}

#[derive(Debug)]
struct RandomEffect {
    index: Arc<Index>,
    keys: Vec<String>,
    target: Target,
    source: Target,
}

pub(in crate::parts) fn random(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let index = site.t.prefabs.unit_effects();
    let list = o.get("_effectKeys")?;
    let mut keys = Vec::new();
    if !list.value.is_null() {
        for item in list.indexed()? {
            let key = item.nullable_string()?.unwrap_or_default();
            if !key.is_empty() && !index.is_some_and(|i| i.knows(key)) {
                return Err(item.reject(Data(
                    "require an effect or explicit null in effect_index.json",
                )));
            }
            keys.push(key.to_owned());
        }
    }
    // 26E2208 delegates to 26E235C: only the visual orientation differs.
    o.bool("_useSourceFaceVector")?;
    Ok(Box::new(RandomEffect {
        index: index.cloned().unwrap_or_default(),
        keys,
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
    }))
}

impl ActionNode for RandomEffect {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 3215B28 / 3215CB0: draw on the battle stream before testing the selected key.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        if self.keys.is_empty() {
            return false;
        }
        let source = b.action_target(s, self.source);
        let key = &self.keys[b.random_imp().range_int(0, self.keys.len() as i32) as usize];
        !key.is_empty()
            && self
                .index
                .create(b, key, source, Some(target), false)
                .is_some()
    }
}

pub(in crate::parts) fn create(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target_type = target(o, "_targetType")?;
    let source = target(o, "_sourceType")?;
    let directed = o.bool("_useSourceFaceVactor")? | o.bool("_useSourceToTargetDirection")?;
    let hold =
        o.bool("_createEffectConstDirectionHoldBySource")? | o.bool("_createEffectHoldBySource")?;
    o.ignore(
        Unused::Battle,
        &[
            "_useConstDirection",
            "_constDirection",
            "_useAttackPlaybackSpeed",
            "_manualSetPlaybackSpeed",
            "_blackboardKey",
            "_playbackSpeed",
        ],
    );
    read(
        o,
        site,
        Where::Unit {
            target: target_type,
            source,
            directed,
            hold,
        },
    )
}
pub(in crate::parts) fn line(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let at = Where::Line {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
        host: o.bool("_useHostAsTarget")?,
        from_target: o.bool("_useTargetAsEffectSource")?,
    };
    o.ignore(
        Unused::Battle,
        &["_useSourceFaceVactor", "_useAttackPlaybackSpeed"],
    );
    read(o, site, at)
}
pub(in crate::parts) fn surrounding(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let at = Where::Surrounding(target(o, "_targetType")?);
    read(o, site, at)
}
pub(in crate::parts) fn tile(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = if o.bool("_hasSource")? {
        Some(target(o, "_sourceType")?)
    } else {
        o.leave(&["_sourceType"]);
        None
    };
    let at = Where::Map {
        coords: coords(o)?,
        source,
        verify: o.bool("_verifyBeforeCreate")?,
        hold: o.bool("_holdIt")?,
    };
    read(o, site, at)
}
pub(in crate::parts) fn finish(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let at = Where::Finish(coords(o)?, target(o, "_targetType")?);
    read(o, site, at)
}
/// ShakeCamera 333B4EC, of which a run keeps only whether the next node comes.
#[derive(Debug)]
struct Shake {
    without_source: bool,
}
pub(in crate::parts) fn shake(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    o.ignore(
        Unused::Battle,
        &["_duration", "_strength", "_vibrato", "_randomness"],
    );
    Ok(Box::new(Shake {
        without_source: o.bool("_allowNoSource")?,
    }))
}
impl ActionNode for Shake {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        _: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        s.source.is_some() || self.without_source
    }
}
impl ActionNode for Create {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let grid = |coords: &Option<(String, String)>, default: Option<Grid>| match coords {
            Some((row, col)) => {
                let bb = b.board(Some(board?));
                let g = Grid {
                    row: bb.int(row)?,
                    col: bb.int(col)?,
                };
                b.on_map(g).then_some(g)
            }
            None => default,
        };
        let key = |b: &mut B| {
            if !self.key.is_empty() {
                return Some(self.key.clone());
            }
            let key = b
                .board(Some(board?))
                .text("effect")
                .filter(|k| !k.is_empty())?
                .to_owned();
            // A target whitelist must not disguise an unindexed board value as common_empty.
            if !self.index.knows(&key) {
                b.refuse_effect(key);
                return None;
            }
            Some(key)
        };
        match &self.at {
            Where::Projectile {
                direction,
                from_board,
                collision,
            } => {
                let Some(id) = s.projectile.filter(|_| !self.key.is_empty()) else {
                    return false;
                };
                if let Some(default) = direction {
                    if *from_board
                        && !(0..4).contains(&b.board(board).int("direction").unwrap_or(*default))
                    {
                        return false;
                    }
                    if *collision && s.target.is_none() {
                        return false;
                    }
                }
                // 3213028/3138, 26E09CC/1098: source hooks the key; neither Play sets an owner.
                self.index
                    .create(b, &self.key, b.shot_source(id), None, false)
                    .is_some()
            }
            Where::Unit {
                target,
                source,
                directed,
                hold,
            } => {
                let Some(target) = b.action_target(s, *target) else {
                    return false;
                };
                let Some(key) = key(b) else {
                    return false;
                };
                let source = b.action_target(s, *source);
                self.index
                    .create(
                        b,
                        &key,
                        source,
                        Some(target),
                        *hold && !*directed && source.is_some(),
                    )
                    .is_some()
            }
            Where::Line {
                target,
                source,
                host,
                from_target,
            } => {
                let Some(target) = b.action_target(s, *target) else {
                    return false;
                };
                let Some(key) = key(b) else { return false };
                let source = b.action_target(s, *source);
                let by = if *from_target { Some(target) } else { source };
                // 32145A8: Unit.FetchHost (slot 167) resolves summoned enemy hosts too (2B7FE50).
                let end = if *host {
                    let Some(id) = source.and_then(|id| b.host_of(id)) else {
                        return false;
                    };
                    id
                } else {
                    target
                };
                // 3214888: creation (including draws and replacement) precedes the component check.
                self.index
                    .create(b, &key, by, Some(end), false)
                    .is_some_and(|actual| {
                        self.index
                            .line_emitters
                            .as_ref()
                            .is_some_and(|lines| lines.contains(actual.as_ref()))
                    })
            }
            Where::Map {
                coords,
                source,
                verify,
                hold,
            } => {
                let Some(g) = grid(coords, s.tile) else {
                    return false;
                };
                let Some(key) = key(b) else {
                    return false;
                };
                if *verify && b.has_tile_effect(g, &key) {
                    return true;
                }
                let source = source.and_then(|who| b.action_target(s, who));
                let Some(effect) = self.index.create(b, &key, source, None, false) else {
                    return false;
                };
                if *hold {
                    b.hold_tile_effect(g, key, effect);
                }
                true
            }
            // 3214B54: row-major, axial neighbours only. Creation failure does not stop the node.
            Where::Surrounding(who) => {
                let Some(at) = b.action_target(s, *who).and_then(|id| b.root_tile(id)) else {
                    return false;
                };
                let key = b
                    .board(board)
                    .text("effect")
                    .unwrap_or(&self.key)
                    .to_owned();
                if key.is_empty() {
                    return false;
                }
                if !self.index.knows(&key) {
                    b.refuse_effect(key);
                    return false;
                }
                for (row, col) in [(-1, 0), (0, -1), (0, 1), (1, 0)] {
                    let g = Grid {
                        row: at.row + row,
                        col: at.col + col,
                    };
                    if !b.on_map(g)
                        || b.tile(g).highland && b.tile(g).buildable == 0
                        || b.bottom(g).is_some_and(|id| b.profession(id) == 256)
                    {
                        continue;
                    }
                    self.index.create(b, &key, None, None, false);
                }
                true
            }
            // 33642C8: picking the next phase advances the branch even on a bad index.
            Where::Preview(branch, index) => {
                let bb = b.board(board);
                let effect = bb.text("effect").unwrap_or(&self.key).to_owned();
                let name = bb.text("branch_id").unwrap_or(branch).to_owned();
                if name.is_empty() || b.game().is_none() {
                    return false;
                }
                let index = bb.int("action_index").unwrap_or(*index);
                let sid = b.current_sid();
                let Some((route, _)) = b.branch_route(sid, &name, index) else {
                    return false;
                };
                // 2C04B48: the anonymous trail runs before PreviewCreated; null uses the default.
                if !effect.is_empty() {
                    if !self.index.knows(&effect) {
                        b.refuse_effect(effect);
                        return false;
                    }
                    self.index.create(b, &effect, None, None, false);
                }
                b.spawn_preview(sid, route, None, None);
                true
            }
            Where::RouteEnd(source, delete) => {
                let who = b.action_target(s, *source).filter(|&id| b.is_enemy(id));
                let Some(id) = who.filter(|_| !self.key.is_empty()) else {
                    return false;
                };
                let route = &b.cursor(b.main_cursor(id)).route;
                let end = b.stage().routes.get(route).data.end;
                if !b.on_map(end) {
                    return false;
                }
                if *delete {
                    b.finish_tile_effect(end, &self.key, false);
                    return true;
                }
                // 32BE390: created on the holder of the tile without a source.
                let Some(effect) = self.index.create(b, &self.key, None, None, false) else {
                    return false;
                };
                b.hold_tile_effect(end, self.key.clone(), effect);
                true
            }
            Where::Finish(coords, target) => {
                if let Some(g) = grid(
                    coords,
                    b.action_target(s, *target).and_then(|id| b.root_tile(id)),
                ) {
                    b.finish_tile_effect(g, &self.key, false);
                }
                true
            }
        }
    }
}

/// ManageTileEffectAssociateWithTargetRoute 32BE110: without `_useRouteEndPosition` it does nothing.
pub(in crate::parts) fn route_end(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let field = o.get("_useRouteEndPosition")?;
    field.require(field.bool()?, Data("require true"))?;
    let at = Where::RouteEnd(target(o, "_source")?, o.bool("_isDelete")?);
    read(o, site, at)
}

/// FinishTargetRootTileHoldingEffect 32BDEB0.
#[derive(Debug)]
struct FinishRoot(Target);
pub(in crate::parts) fn finish_root(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(FinishRoot(target(o, "_targetType")?)))
}
impl ActionNode for FinishRoot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(at) = b.action_target(s, self.0).and_then(|id| b.root_tile(id)) else {
            return false;
        };
        b.finish_tile_effects(at);
        true
    }
}
