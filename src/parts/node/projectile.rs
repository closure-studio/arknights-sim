//! Nodes that launch projectiles and that end those of a unit (cs 729129).
use super::buff::new_buff;
use super::{Site, User, list, one_of, optional_key, require, target, wants};
use crate::engine::action::{
    ALL, ActionList, ActionNode, BUFF, BoardRef, FROM_ABILITY, FROM_PROJECTILE, NodeRef, SourceType,
};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{BattleController, BlackboardValue, InstanceId, ObjectPtr};
use crate::entity::{AbilityRef, Aim, BuffData, MountKind, ProjectileData, ProjectileEvent};
use crate::math::{norm, round4};
use crate::parts::ability::ranged::MountGroup;
use crate::read::Rule::{Data, Projectiles};
use crate::read::{Field, Object, Result, Unused, every};
use crate::stage::GridPosition;
use std::sync::Arc;

mod to_tiles;
pub(in crate::parts) use to_tiles::read as to_tiles;

/// The entry that takes the place of the `_projectileKey` of a node.
pub(super) const KEY: &str = "projectile";

const MOUNTS: [&str; 15] = [
    "FOOT",
    "HIT",
    "MUZZLE",
    "HEAD",
    "UI",
    "SPECIAL_0",
    "SPECIAL_1",
    "GROUND",
    "SPECIAL_2",
    "SPECIAL_3",
    "SPECIAL_4",
    "SPECIAL_5",
    "SPECIAL_6",
    "SPECIAL_7",
    "SPECIAL_8",
];

/// `_projectileKey`, with every projectile read that it can come to mean.
pub(super) fn key(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    owned: bool,
) -> Result<Option<String>> {
    let own = optional_key(node, "_projectileKey")?;
    let given = site.board.text(KEY).filter(|key| !key.is_empty());
    let given = given.map(str::to_owned);
    let path = format!("{} ", node.path("_projectileKey"));
    let user = User {
        path: &path,
        ..site.user
    };
    every(
        own.iter()
            .chain(&given)
            .map(|key| site.t.read_shot(key, site.board, user, owned)),
    )?;
    Ok(own)
}
/// The same for a node without a key of its own, whose template gives the entry a default.
pub(super) fn on_board(node: &Object<'_>, site: &mut Site<'_, '_>) -> Result<()> {
    let mut keys: Vec<_> = site.board.text(KEY).into_iter().collect();
    for (name, _) in site.names {
        super::buff::defaults(&site.t.raw[*name]["eventToActions"], KEY, &mut keys);
    }
    let path = node.path(KEY);
    let user = User {
        path: &path,
        ..site.user
    };
    let mut keys = keys.into_iter().filter(|key| !key.is_empty());
    every(
        keys.by_ref()
            .map(|key| site.t.projectile(key, site.board, user)),
    )?;
    Ok(())
}
pub(super) fn data(
    b: &BattleController,
    board: Option<&BoardRef>,
    own: Option<&String>,
) -> Option<Arc<ProjectileData>> {
    let given = b.board(board).text(KEY);
    let key = given.or(own.map(String::as_str))?;
    b.projectile_data(key)
}

#[derive(Debug)]
struct Emit {
    key: Option<String>,
    source: ActionTargetType,
    target: ActionTargetType,
    mount: MountKind,
    /// Where it starts: first the tile of the source, then the target, then the projectile that runs the node.
    from_tile: bool,
    from_target: bool,
    from_projectile: bool,
    /// `_targetPosFromBB`, and whether that has to be a tile of the map.
    to_place: Option<bool>,
    to_projectile: bool,
    /// `_useTileAsTarget`, and whether that of the target comes first.
    to_tile: Option<bool>,
    tile_selector: Option<(String, Option<ActionTargetType>)>,
    /// `_useSourceAsProjectileSource`.
    by_source: bool,
    snapshot_ability: bool,
    registration: Registration,
    /// `_dealHitTargetAfterCreate`, and whether by force.
    hits: Option<bool>,
}

#[derive(Debug)]
struct Registration {
    event: ProjectileEvent,
    actions: ActionList,
    more_actions: bool,
    caches: bool,
    buffs: Vec<Arc<BuffData>>,
    more_buffs: bool,
    /// `_extraBlackboard`, and whether it goes into the board of the projectile.
    board: Option<bool>,
}

fn mount(field: Field<'_>) -> Result<MountKind> {
    let name = field.string()?;
    MOUNTS
        .iter()
        .position(|&s| s == name)
        .map(|i| MountKind(i as u8))
        .ok_or_else(|| field.reject(Data("require a MountPointType")))
}

pub(in crate::parts) fn emit(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    require(node, Projectiles, wants! { "_startPosFromBB": "false", });
    use crate::read::Unused::Native;
    node.ignore(Native, &["_startPosRowKey", "_startPosColKey"]);
    let tile_selector = if node.bool("_useAbilityTileSelector")? {
        let owner = if node.bool("_useAbilityFromOther")? {
            Some(target(node, "_abilityOwner")?)
        } else {
            node.ignore(Native, &["_abilityOwner"]);
            None
        };
        Some((
            optional_key(node, "_abilityName")?.unwrap_or_default(),
            owner,
        ))
    } else {
        node.ignore(
            Native,
            &["_abilityName", "_useAbilityFromOther", "_abilityOwner"],
        );
        None
    };
    let mount = node.get("_mountPoint").and_then(mount);
    let registration = registration(node, site);
    let (source, to) = (target(node, "_sourceType"), target(node, "_targetType"));
    let mut flag = |name: &str| node.bool(name);
    let (tile, root) = (flag("_useTileAsTarget")?, flag("_useTargetRootTile")?);
    let (place, checked) = (flag("_targetPosFromBB")?, flag("_checkPosAsTile")?);
    let (hits, force) = (
        flag("_dealHitTargetAfterCreate")?,
        flag("_forceDealHitTarget")?,
    );
    Ok(Box::new(Emit {
        source: source?,
        target: to?,
        from_tile: flag("_emitOnRootTile")?,
        from_target: flag("_useTargetAsStartPoint")?,
        from_projectile: flag("_useSourceProjectileAsStartPoint")?,
        to_place: place.then_some(checked),
        to_projectile: flag("_useProjectileAsTarget")?,
        to_tile: tile.then_some(root),
        tile_selector,
        by_source: flag("_useSourceAsProjectileSource")?,
        snapshot_ability: flag("_useSnapshotAbilityWhenFromBuff")?,
        registration: registration?,
        hits: hits.then_some(force),
        mount: mount?,
        key: key(node, site, false)?,
    }))
}

fn registration(node: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Registration> {
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    let event = one_of(
        node,
        "_ev",
        &events,
        Data("require an event of a projectile"),
    );
    let caches = node.bool("_cacheAtkToActions")?;
    let actions = node
        .get("_actions")
        .and_then(|field| list(field, &mut site.nested(caches)));
    let mut buffs = Vec::new();
    let given = node.get("_buffDataList")?;
    if !given.value.is_null() {
        buffs = every(given.indexed()?.map(|field| {
            // On whomever it hits.
            new_buff(
                node,
                field.object()?,
                ActionTargetType::ProjectileTraceTarget,
                site,
            )
        }))?;
    }
    let (extra, own_board) = (
        node.bool("_extraBlackboard")?,
        node.bool("_overwriteBlackboard")?,
    );
    Ok(Registration {
        event: event?,
        actions: actions?,
        more_actions: !node.bool("_overwriteActions")?,
        caches,
        buffs,
        more_buffs: !node.bool("_overwriteBuffs")?,
        board: extra.then_some(!own_board),
    })
}

impl Registration {
    fn apply(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        ability: &AbilityRef,
        board: Option<&BoardRef>,
        register_empty: bool,
    ) {
        let actions = if self.caches {
            b.bind_shared_hits(ability, &self.actions)
        } else {
            self.actions.clone()
        };
        b.register_actions(id, self.event, &actions, self.more_actions, self.caches);
        if register_empty || !self.buffs.is_empty() {
            b.register_buffs(id, &self.buffs, self.more_buffs);
        }
        if let (Some(additive), Some(board)) = (self.board, board) {
            b.register_board(id, board, additive);
        }
    }
}
impl Emit {
    /// _TryGetProjectileTarget 327C6BC. None ends the node.
    fn aim(
        &self,
        b: &mut BattleController,
        board: Option<&BoardRef>,
        source: InstanceId,
        target: Option<InstanceId>,
        snapshot: &Snapshot,
    ) -> Option<Aim> {
        let mut aim = target.map_or(Aim::None, |id| b.hit_mount(id));
        if let Some(checked) = self.to_place {
            let board = b.board(board);
            let (row, col) = (board.int("row")?, board.int("col")?);
            let tile = GridPosition { row, col };
            if checked && !b.on_map(tile) {
                return None;
            }
            let (x, y) = tile.center();
            aim = Aim::Fixed([x, y, 0.]);
        }
        if self.to_projectile {
            let shot = snapshot.projectile;
            aim = shot.map_or(Aim::None, |id| Aim::Shot(ObjectPtr::new(b, id)));
        }
        if let Some(root) = self.to_tile {
            if let Some(id) = target.filter(|_| root) {
                return Some(b.root_tile(id).map_or(Aim::None, Aim::Tile));
            }
            let Some((name, other)) = &self.tile_selector else {
                return Some(snapshot.tile.map_or(Aim::None, Aim::Tile));
            };
            if name.is_empty() {
                return None;
            }
            let owner = match other {
                Some(which) => b.action_target(snapshot, *which)?,
                None => source,
            };
            // 327CA78 keeps the previous aim if the ability or selector is absent.
            let Some(s) = b
                .named_ability(owner, name)
                .and_then(|a| b.ability_selector(&a))
            else {
                return Some(aim);
            };
            if !b.selector(&s).class.is_tile_selector() {
                return None;
            }
            let tiles = b.find_tiles(&s);
            let [tile] = tiles.as_slice() else {
                return None;
            };
            aim = Aim::Tile(*tile);
        }
        Some(aim)
    }
    /// _GetProjectileStart 327CC6C.
    fn start(
        &self,
        b: &BattleController,
        (source, target): (InstanceId, Option<InstanceId>),
        snapshot: &Snapshot,
    ) -> Aim {
        if self.from_tile {
            return b.root_tile(source).map_or(Aim::None, Aim::Tile);
        }
        if let Some(target) = target.filter(|_| self.from_target) {
            return b.aim_at(target, self.mount);
        }
        if let Some(shot) = snapshot.projectile.filter(|_| self.from_projectile) {
            return Aim::Shot(ObjectPtr::new(b, shot));
        }
        b.aim_at(source, self.mount)
    }
}
/// 327C47C, 3283778: resolve the ability of the object running the action.
pub(super) fn ability(
    b: &BattleController,
    by: SourceType,
    snapshot: &Snapshot,
    from_snapshot: bool,
) -> Option<AbilityRef> {
    let kept = match by {
        FROM_ABILITY => return snapshot.ability.clone(),
        BUFF => b.buff_ability(snapshot.buff?),
        FROM_PROJECTILE => b.shot(snapshot.projectile?).ability.clone(),
        _ => return None,
    };
    if by == BUFF && from_snapshot {
        return snapshot.ability.clone();
    }
    kept?.lock(b).cloned()
}
impl ActionNode for Emit {
    fn allowed_source(&self) -> SourceType {
        BUFF | FROM_ABILITY | FROM_PROJECTILE
    }
    /// 327C310.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(snapshot, self.source) else {
            return false;
        };
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let target = b.action_target(snapshot, self.target);
        let Some(aim) = self.aim(b, board, source, target, snapshot) else {
            return false;
        };
        let start = self.start(b, (source, target), snapshot);
        let Some(ability) = ability(b, by, snapshot, self.snapshot_ability) else {
            return false;
        };
        let Some(id) = b.launch(Launch {
            data: &data,
            from: match self.by_source {
                true => Origin::Unit(source, ability.clone()),
                false => Origin::Ability(ability.clone()),
            },
            start,
            target: aim,
        }) else {
            return false;
        };
        self.registration.apply(b, id, &ability, board, true);
        if let (Some(force), Some(target)) = (self.hits, target) {
            b.hit_with(id, target, force);
        }
        true
    }
}

#[derive(Debug)]
struct Managed {
    source: ActionTargetType,
    target: ActionTargetType,
    key: Option<String>,
    mount: MountKind,
    event: ProjectileEvent,
    actions: ActionList,
    additive: bool,
}

/// 316401C / 31640A4
pub(in crate::parts) fn managed(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    Ok(Box::new(Managed {
        source: target(node, "_sourceType")?,
        target: target(node, "_targetType")?,
        key: key(node, site, false)?,
        mount: mount(node.get("_mountPoint")?)?,
        event: one_of(
            node,
            "_ev",
            &events,
            Data("require an event of a projectile"),
        )?,
        actions: list(node.get("_actions")?, &mut site.nested(false))?,
        additive: !node.bool("_overwriteActions")?,
    }))
}

impl ActionNode for Managed {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 3163ADC / 3163FC8 calls 26DF2D4: character selects the skin, ability supplies the logic source.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b
            .action_target(s, self.source)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        if !b.has_rope_manager() {
            return false;
        }
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let target = b
            .action_target(s, self.target)
            .map_or(Aim::None, |id| b.aim_at(id, MountKind::HIT));
        let Some(ability) = ability(b, by, s, false) else {
            return false;
        };
        let launch = Launch {
            data: &data,
            from: Origin::Ability(ability),
            start: b.aim_at(source, self.mount),
            target,
        };
        let Some(shot) = b.launch_from(launch, Some(source), None) else {
            return false;
        };
        b.register_actions(shot, self.event, &self.actions, self.additive, false);
        b.manage_rope_shot(source, shot);
        true
    }
}

#[derive(Debug)]
struct SelectorEmit {
    key: Option<String>,
    source: ActionTargetType,
    target: ActionTargetType,
    name: String,
    owner: Option<ActionTargetType>,
    exclude: Option<ActionTargetType>,
    hook: Option<ActionTargetType>,
    mounts: Option<MountGroup>,
    count: i32,
    registration: Registration,
}

pub(in crate::parts) fn selector_emit(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mounts = if n.bool("_useProjectilePos")? {
        n.ignore(
            Unused::Native,
            &["_mountPoint", "_useMountPointGroup", "_mountPointGroup"],
        );
        None
    } else if n.bool("_useMountPointGroup")? {
        n.ignore(Unused::Native, &["_mountPoint"]);
        let mut group = n.get("_mountPointGroup")?.object()?;
        let random = one_of(
            &mut group,
            "loopType",
            &[("RANDOM", true), ("LOOP", false)],
            Data("require RANDOM or LOOP"),
        )?;
        let points = group.get("mountPoints")?;
        let points = if points.value.is_null() {
            Vec::new()
        } else {
            every(points.indexed()?.map(mount))?
        };
        group.close();
        Some(MountGroup { random, points })
    } else {
        n.ignore(Unused::Native, &["_mountPointGroup"]);
        Some(MountGroup {
            random: false,
            points: vec![mount(n.get("_mountPoint")?)?],
        })
    };
    let mut switched = |on, name| {
        if n.bool(on)? {
            target(n, name).map(Some)
        } else {
            n.ignore(Unused::Native, &[name]);
            Ok(None)
        }
    };
    Ok(Box::new(SelectorEmit {
        owner: switched("_useAbilityFromOther", "_abilityOwner")?,
        exclude: switched("_excludeTarget", "_excludeTargetType")?,
        hook: switched("_hookStartPoint", "_startPointTarget")?,
        mounts,
        key: key(n, site, false)?,
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        name: optional_key(n, "_abilityName")?.unwrap_or_default(),
        count: n.int("_emitCount")?,
        registration: registration(n, site)?,
    }))
}

impl ActionNode for SelectorEmit {
    fn allowed_source(&self) -> SourceType {
        BUFF | FROM_ABILITY | FROM_PROJECTILE
    }

    /// EmitProjectileUseAbilitySelector.Execute 327EFCC.
    fn execute(
        &self,
        b: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let get = |t| b.action_target(s, t);
        let (Some(source), Some(target)) = (get(self.source), get(self.target)) else {
            return false;
        };
        if self.mounts.is_none() && s.projectile.is_none() {
            return false;
        }
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let name = b.board(board).text(super::ABILITY).unwrap_or(&self.name);
        if name.is_empty() || ability(b, by, s, false).is_none() {
            return false;
        }
        let Some(owner) = get(self.owner.unwrap_or(self.source)) else {
            return false;
        };
        let Some(selector) = b
            .named_ability(owner, name)
            .and_then(|a| b.ability_selector(&a))
        else {
            return false;
        };
        if let Some(exclude) = self.exclude {
            if !b.selector(&selector).class.can_exclude() {
                return false;
            }
            if let Some(id) = get(exclude) {
                b.exclude_target(&selector, id);
            }
        }
        // 327F4B0: a missing hook exits before ClearExcludeTarget.
        let Some(hook) = b.action_target(s, self.hook.unwrap_or(self.source)) else {
            return false;
        };
        let count = b.board(board).int("emit_count").unwrap_or(self.count);
        let anchor = if self.owner.is_some() { owner } else { target };
        let projectile = s.projectile.filter(|_| self.mounts.is_none());
        let mut emitted = false;
        for _ in 0..count {
            let [x, y, _] =
                projectile.map_or_else(|| b.root_position(anchor), |id| b.shot(id).position);
            let input = b
                .selector(&selector)
                .ability
                .as_ref()
                .and_then(|a| b.input_target(a));
            let found = b
                .find_targets_at(&selector, (x, y), input)
                .unwrap_or_default();
            for id in found {
                // 327F978: the original ability, not the one lending its selector.
                let Some(a) = ability(b, by, s, false) else {
                    continue;
                };
                let start = if let Some(group) = &self.mounts {
                    // 327FE9C: one mount per target. Only LOOP reads its previous index.
                    let loops = !group.random && group.points.len() > 1;
                    let mut turn = if loops {
                        me.value(b, 0.into()).as_int() as usize
                    } else {
                        0
                    };
                    let point = group.next(b, &mut turn);
                    if loops {
                        *me.value(b, 0.into()) = (turn as i32).into();
                    }
                    b.aim_at(hook, point)
                } else {
                    Aim::Shot(ObjectPtr::new(b, projectile.unwrap()))
                };
                if let Some(shot) = b.launch(Launch {
                    data: &data,
                    from: Origin::Unit(source, a.clone()),
                    start,
                    target: b.hit_mount(id),
                }) {
                    self.registration.apply(b, shot, &a, board, false);
                    emitted = true;
                }
            }
        }
        if self.exclude.is_some() {
            b.clear_excluded(&selector);
        }
        emitted
    }
}

#[derive(Debug)]
struct Volley {
    key: Option<String>,
    owner: ActionTargetType,
    width: (i32, Option<String>),
    shift: bool,
    single: bool,
    extra: bool,
    height: f32,
    forward: (f32, Option<String>),
    back: (f32, Option<String>),
    shared: bool,
}
pub(in crate::parts) fn volley(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(node, "_ownerType")?;
    Ok(Box::new(Volley {
        owner,
        key: key(node, site, site.owns(owner))?,
        width: (
            node.int("_halfWidth")?,
            optional_key(node, "_halfWidthKey")?,
        ),
        shift: node.bool("_shiftLaneWindowAtMapEdge")?,
        single: node.bool("_emitSingleTileLane")?,
        extra: node.bool("_registerExtraBlackboard")?,
        height: node.float("_heightOverHighland")?,
        forward: (
            node.float("_forwardExtension")?,
            optional_key(node, "_forwardExtensionKey")?,
        ),
        back: (
            node.float("_maxBackDistance")?,
            optional_key(node, "_maxBackDistanceKey")?,
        ),
        shared: node.bool("_createSharedActionBlackboard")?,
    }))
}

/// MapTileScope.Contains 2973608 and CheckTileValid 2970120, not path passability.
pub(in crate::parts) fn valid(b: &BattleController, at: GridPosition) -> bool {
    b.on_map(at)
        && b.mode.is_grid_valid(b, at)
        && !matches!(&*b.tile(at).key, "tile_empty" | "tile_acempty")
}

/// Distance to the last contiguous tile, in steps along a cardinal axis (6832974, 6832B48).
fn steps(b: &BattleController, mut at: GridPosition, row: i32, col: i32) -> i32 {
    let mut count = 0;
    loop {
        at.row += row;
        at.col += col;
        if !valid(b, at) {
            return count;
        }
        count += 1;
    }
}

impl ActionNode for Volley {
    fn allowed_source(&self) -> SourceType {
        BUFF | FROM_ABILITY | FROM_PROJECTILE
    }
    /// EmitDirectionalMapEdgeProjectileVolley 3282E5C.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let Some(root) = b.root_tile(owner) else {
            return false;
        };
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let Some(ability) = ability(b, by, s, false) else {
            return false;
        };
        let Some(&(dy, dx)) = crate::stage::map::FOUR.get(usize::from(b.unit(owner).direction))
        else {
            return false;
        };
        let bb = b.board(board);
        let width = self
            .width
            .1
            .as_ref()
            .and_then(|k| bb.int(k))
            .unwrap_or(self.width.0);
        if !(0..=32).contains(&width) {
            return false;
        }
        let distance = |(default, key): &(f32, Option<String>)| {
            let value = key.as_ref().and_then(|k| bb.number(k)).unwrap_or(*default);
            (value.is_finite() && value >= 0.).then_some(value)
        };
        let forward = distance(&self.forward).unwrap_or(0.);
        let back = distance(&self.back);
        let z = -(b.game().unwrap().run.graphic_highland + self.height);
        // 6832584: fill any shortage on one side from the other, without jumping a gap.
        let (mut first, mut last) = (-width, width);
        if self.shift {
            if !valid(b, root) {
                return false;
            }
            let left = steps(b, root, -dx, dy);
            let right = steps(b, root, dx, -dy);
            first = (-left).max(-width - (width - right).max(0));
            last = right.min(width + (width - left).max(0));
        }
        let shared = self.shared.then(|| b.boards.insert(Default::default()));
        let face = (dx as f32, dy as f32);
        let mut launched = false;
        for offset in first..=last {
            let at = GridPosition {
                row: root.row + offset * dx,
                col: root.col - offset * dy,
            };
            if !valid(b, at) {
                continue;
            }
            let rear = steps(b, at, -dy, -dx);
            let front = steps(b, at, dy, dx);
            if !self.single && rear == 0 && front == 0 {
                continue;
            }
            let aim = |steps: i32, extension: f32| {
                let (x, y) = (at.col + steps * dx, at.row + steps * dy);
                Aim::Directed(
                    [
                        x as f32 + extension * face.0,
                        y as f32 + extension * face.1,
                        z,
                    ],
                    face,
                )
            };
            let advance = back.map_or(0., |limit| (rear as f32 - limit).max(0.));
            let shot = Launch {
                data: &data,
                from: Origin::Ability(ability.clone()),
                start: aim(-rear, advance),
                target: aim(front, forward),
            };
            let Some(id) = b.launch_from(shot, Some(owner), shared.clone()) else {
                return false;
            };
            if let Some(board) = board.filter(|_| self.extra) {
                b.register_board(id, board, true);
            }
            launched = true;
        }
        launched
    }
}

/// 327D644: the only projectile key is the board's, and both endpoints are the source's root.
#[derive(Debug)]
struct Root {
    source: ActionTargetType,
    event: ProjectileEvent,
    actions: ActionList,
    append: bool,
}
pub(in crate::parts) fn root(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    if let Some(key) = site.board.text(KEY).filter(|k| !k.is_empty()) {
        site.t.projectile(
            key,
            site.board,
            User {
                path: &node.path(KEY),
                ..site.user
            },
        )?;
    }
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event));
    Ok(Box::new(Root {
        source: target(node, "_sourceType")?,
        event: one_of(
            node,
            "_ev",
            &events,
            Data("require an event of a projectile"),
        )?,
        actions: list(node.get("_actions")?, &mut site.nested(false))?,
        append: !node.bool("_overwriteActions")?,
    }))
}
impl ActionNode for Root {
    fn allowed_source(&self) -> SourceType {
        BUFF | FROM_ABILITY
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        by: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let Some(data) = data(b, board, None) else {
            return false;
        };
        let ability = match by {
            FROM_ABILITY => s.ability.clone(),
            BUFF => s
                .buff
                .and_then(|id| b.buff_ability(id))
                .and_then(|a| a.lock(b).cloned()),
            _ => None,
        };
        let Some((a, at)) = ability.zip(b.root_tile(source)) else {
            return false;
        };
        let Some(id) = b.launch(Launch {
            data: &data,
            from: Origin::Unit(source, a),
            start: Aim::Tile(at),
            target: Aim::Tile(at),
        }) else {
            return false;
        };
        b.register_actions(id, self.event, &self.actions, self.append, false);
        true
    }
}

/// EmitProjectileFromProjectile 327E384.
#[derive(Debug)]
struct FromProjectile {
    key: Option<String>,
    offset: Option<String>,
}
pub(in crate::parts) fn from_projectile(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let offset = optional_key(node, "_emitOffsetBbKey");
    let key = key(node, site, false)?;
    Ok(Box::new(FromProjectile {
        key,
        offset: offset?,
    }))
}
impl ActionNode for FromProjectile {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(own) = snapshot.projectile else {
            return false;
        };
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let offset = self.offset.as_ref();
        let offset = offset.and_then(|key| b.board(board).number(key));
        let Some(id) = b.launch(Launch {
            data: &data,
            from: Origin::Projectile(own),
            start: Aim::None,
            target: Aim::None,
        }) else {
            return false;
        };
        if let Some(offset) = offset.filter(|offset| *offset > 0.) {
            // RandomDirectionV2 3B38D10: x and then y, of `randomImp` as anything that decides the battle.
            let mut draw = || 2. * b.random_imp().value() - 1.;
            let (x, y) = norm((draw(), draw()));
            let at = &mut b.shot_mut(id).position;
            (at[0], at[1]) = (round4(at[0] + offset * x), round4(at[1] + offset * y));
        }
        true
    }
}

/// EmitProjectileFromManagedProjectiles 327E8C0.
#[derive(Debug)]
struct FromManaged {
    key: Option<String>,
    target: ActionTargetType,
    from_projectile: bool,
    copies: bool,
    /// The entry that counts up from one projectile to the next, by how much and from where.
    counts: Option<(String, f32, f32)>,
}
pub(in crate::parts) fn from_managed(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let (from_projectile, copies) = (node.bool("_useProjectileAsSource"), node.bool("_copyBb"));
    let entry = optional_key(node, "_addBbKeyForEachProjectile");
    let (step, first) = (
        node.float("_addBbValue")?,
        node.float("_addBbDefaultValue")?,
    );
    let key = key(node, site, false)?;
    Ok(Box::new(FromManaged {
        key,
        target: target?,
        from_projectile: from_projectile?,
        copies: copies?,
        counts: entry?.map(|entry| (entry, step, first)),
    }))
}
impl ActionNode for FromManaged {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        // 327E9E4: only of a Character.
        let Some(unit) = b.operator(snapshot, self.target) else {
            return false;
        };
        let Some(data) = data(b, board, self.key.as_ref()) else {
            return false;
        };
        let given = board.map(|board| b.board(Some(board)).clone());
        let mut count = self.counts.as_ref().map(|&(_, _, first)| first);
        for ptr in b.managed_shots(unit).clone() {
            let Some(own) = ptr.lock(b) else {
                continue;
            };
            let kept = b.shot(own).payload.board.clone();
            if let Some(given) = given.as_ref().filter(|_| self.copies) {
                b.extend_board(&kept, given);
            }
            if let (Some((key, step, _)), Some(count)) = (&self.counts, &mut count) {
                b.write(Some(&kept), key, BlackboardValue::Number(*count));
                *count += step;
            }
            let (from, start, target) = if self.from_projectile {
                let trace = b.shot(own).trace.map_or(Aim::None, Aim::Unit);
                (Origin::Projectile(own), Aim::None, trace)
            } else {
                let ability = snapshot.buff.and_then(|buff| b.buff_ability(buff));
                let Some(ability) = ability.and_then(|own| own.lock(b).cloned()) else {
                    continue;
                };
                let target = Aim::Unit(ObjectPtr::new(b, unit));
                (Origin::Ability(ability), Aim::Shot(ptr), target)
            };
            if b.launch(Launch {
                data: &data,
                from,
                start,
                target,
            })
            .is_none()
            {
                return false;
            }
        }
        true
    }
}

/// FinishManagedProjectiles 327DEAC.
#[derive(Debug)]
struct FinishManaged(ActionTargetType);
pub(in crate::parts) fn finish_managed(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(FinishManaged(target(node, "_targetType")?)))
}
impl ActionNode for FinishManaged {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(unit) = b.action_target(snapshot, self.0) else {
            return false;
        };
        let shots = b.managed_shots(unit).clone();
        b.stop_shots(&shots);
        b.managed_shots(unit).clear();
        true
    }
}
