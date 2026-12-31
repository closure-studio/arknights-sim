//! Package b1 action nodes.
use super::{ABILITY, Preprocess, Site, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue, Fp, InstanceId, Modifier, ObjectPtr,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, AttackInfo, Snapshot},
};
use crate::entity::DamageType;
use crate::parts::ability::listener::{
    self,
    snow::{self, Command},
};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};
use crate::sort::list_sort;
use crate::stage::{
    GridPosition,
    route::{CheckpointData, RouteData},
};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Act {
    Uid { key: Option<String>, number: bool },
    Volume(Target),
    Interrupt,
    TriggerNear,
    RootOffset(RootOffset),
}
#[derive(Debug)]
struct RootOffset {
    col: Option<String>,
    row: Option<String>,
    compare: Comparison,
    value: i32,
    key: Option<String>,
}
#[derive(Debug)]
struct OnUnit(Target, Act);

pub(in crate::parts) fn uid(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.ignore(Unused::Native, &["_buffKey"]);
    let act = Act::Uid {
        key: optional_key(n, "_blackBoardKey")?,
        number: n.bool("_assignAsInt")?,
    };
    Ok(Box::new(OnUnit(target(n, "_targetType")?, act)))
}
pub(in crate::parts) fn volume(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let to = Act::Volume(target(n, "_targetType")?);
    Ok(Box::new(OnUnit(target(n, "_sourceType")?, to)))
}
pub(in crate::parts) fn interrupt_tokens(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_hostType")?, Act::Interrupt)))
}
pub(in crate::parts) fn trigger_near(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_hostType")?, Act::TriggerNear)))
}
pub(in crate::parts) fn root_offset(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::RootOffset(RootOffset {
        col: optional_key(n, "_colKey")?,
        row: optional_key(n, "_rowKey")?,
        compare: Comparison::read(n, "_condType")?,
        value: n.int("_valueToCompare")?,
        key: optional_key(n, "_anotherKeyToCompare")?,
    });
    Ok(Box::new(OnUnit(target(n, "_targetType")?, act)))
}

impl ActionNode for OnUnit {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        match &self.1 {
            // 319CE6C
            Act::Uid { key, number } => {
                let Some(key) = key else { return false };
                let uid = b.instance_uid(id);
                let value = if *number {
                    BlackboardValue::Number(uid as f32)
                } else {
                    BlackboardValue::String(uid.to_string())
                };
                b.write(board, key, value);
            }
            // 3216224: the players' occupied counts are not told.
            Act::Volume(to) => {
                if !b.is_character(id) {
                    return false;
                }
                let to = b.action_target(s, *to);
                let Some(to) = to.filter(|&to| b.is_character(to) && to != id) else {
                    return false;
                };
                let volume = std::mem::take(&mut b.character_mut(id).volume);
                let own = &mut b.character_mut(to).volume;
                *own = own.wrapping_add(volume);
            }
            // 32AB1BC
            Act::Interrupt => {
                if !b.is_character(id) {
                    return false;
                }
                for token in b.token_or_host(id).collect::<Vec<_>>() {
                    b.interrupt_skill(token);
                    // BasicSkill.InterruptIfNot 2A576E8
                    if b.has_skill(token) && b.skill(token).fields.stop_on_interrupt {
                        b.stop_affect(&b.main_skill(token));
                    }
                }
            }
            // 32AB634: the distance is that of the grid positions, each read as its token's turn comes.
            Act::TriggerNear => {
                if !b.is_character(id) {
                    return false;
                }
                let most = b.fp(board, "dist", 0.);
                for token in b.token_or_host(id).collect::<Vec<_>>() {
                    let (at, own) = (b.grid(token), b.grid(id));
                    let distance = (at.row - own.row).abs() + (at.col - own.col).abs();
                    if Fp::from(distance).at_most(most) {
                        b.op_trig_skill(token, true, false);
                    }
                }
            }
            // 33617C0
            Act::RootOffset(offset) => {
                let Some(root) = b.root_tile(id) else {
                    return false;
                };
                let entry = |key: &Option<String>| b.board(board).int(key.as_deref()?);
                let Some((col, row)) = entry(&offset.col).zip(entry(&offset.row)) else {
                    return false;
                };
                let distance = (col - root.col).abs() + (row - root.row).abs();
                let own = offset.key.as_ref().and_then(|k| b.board(board).number(k));
                let value = own.map_or(Fp::from(offset.value), Fp::from_float);
                return offset.compare.test(Fp::from(distance), value);
            }
        }
        true
    }
}

/// DamageSplit (Execute 322D0DC, allowedSource 322D00C, purposeMask 322D074).
#[derive(Debug)]
struct DamageSplit(Target, u8);

pub(in crate::parts) fn damage_split(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(DamageSplit(
        target(n, "_targetType")?,
        super::modifier::attack_type(n, "_attackType")?,
    )))
}
impl ActionNode for DamageSplit {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn purpose(&self) -> u8 {
        1
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        if s.modifier.is_cancelled() || !s.modifier.is_damage() {
            return false;
        }
        let share = b.fp(board, "damage_resistance", 1.).max(Fp::from(0));
        let info = AttackInfo::new(s.modifier.value() * share, DamageType::Pure, Fp::from(1));
        let mut hit = b.damage_by_atk(None, id, info, false);
        hit.attack_type = self.1;
        hit.flags |= Modifier::SKIP_MODIFIER_EVENT;
        b.apply_modifier(id, &mut hit, false)
    }
}

/// ApplyHeal of a list (Execute 325D910, allowedSource 325D75C, purposeMask 325D7C4). One made by an ability is
/// [`super::hit::Heal`]; the constructor of this one (325DC38) leaves the scale 1 and no cached attack.
#[derive(Debug)]
struct ApplyHeal {
    continuous: bool,
    hp_ratio: bool,
    scaled: bool,
}

pub(in crate::parts) fn heal(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    if site.preprocess != Preprocess::None {
        return Err(n.reject(
            "_isHpRatio",
            Data("require a heal without an attack cached for a projectile"),
        ));
    }
    Ok(Box::new(ApplyHeal {
        continuous: n.bool("_isCont")?,
        hp_ratio: n.bool("_isHpRatio")?,
        scaled: n.bool("_useBlackboardHealScale")?,
    }))
}
impl ActionNode for ApplyHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        2
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 325DA7C: without a source the cached attack counts, which is negative here.
        let Some((target, source)) = s.target.zip(s.source) else {
            return false;
        };
        let scale = if self.scaled {
            b.fp(board, "heal_scale", 1.)
        } else {
            Fp::from(1)
        };
        // 325DB14: a share of the HP does not go through the formula.
        let value = if self.hp_ratio {
            b.unit(target).max_hp() * scale
        } else {
            let info = AttackInfo::new(b.unit(source).atk(), DamageType::Heal, scale);
            b.unit(target).calculate(&info, None)
        };
        let (from, to) = (ObjectPtr::new(b, source), ObjectPtr::new(b, target));
        let mut hit = Modifier::heal(value, Some(from), to);
        if self.continuous {
            hit.flags |= Modifier::IS_CONTINUOUS;
        }
        b.apply_modifier(target, &mut hit, false)
    }
}

/// A unit that lives.
fn live(b: &BattleController, s: &Snapshot, who: Target) -> Option<InstanceId> {
    b.action_target(s, who).filter(|&id| b.alive(id))
}
/// GetStringOrDefault of `ability_name`.
fn ability_name<'b>(
    b: &'b BattleController,
    board: Option<&BoardRef>,
    own: &'b Option<String>,
) -> Option<&'b str> {
    let written = board.and_then(|board| b.board(Some(board)).text(ABILITY));
    written.or(own.as_deref()).filter(|name| !name.is_empty())
}

/// ManageAttachListenerAbility (Execute 325BD5C, allowedSource 325BCF4).
#[derive(Debug)]
struct Manage {
    owner: Target,
    source: Target,
    name: Option<String>,
    remove: bool,
    times: Option<String>,
}
pub(in crate::parts) fn manage(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let times = if n.bool("_assignCastedTimesToBb")? {
        optional_key(n, "_blackboardKey")?
    } else {
        n.ignore(Unused::Native, &["_blackboardKey"]);
        None
    };
    Ok(Box::new(Manage {
        owner: target(n, "_ownerType")?,
        source: target(n, "_sourceType")?,
        name: optional_key(n, "_abilityName")?,
        remove: n.bool("_removeTileListener")?,
        times,
    }))
}
impl ActionNode for Manage {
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
        // The tile is that of the owner, the ability that of the source.
        let Some((id, source)) = live(b, s, self.owner).zip(live(b, s, self.source)) else {
            return false;
        };
        let found = ability_name(b, board, &self.name).and_then(|n| listener::named(b, source, n));
        let Some(a) = found else { return false };
        if let Some(g) = b.root_tile(id).filter(|_| self.remove) {
            listener::leave(b, &a, g);
        }
        if let Some(key) = &self.times {
            let times = listener::times(b, &a, b.root_tile(id));
            b.write(board, key, BlackboardValue::Number(times as f32));
        }
        true
    }
}

/// ManageSbell2AttachListenerAbility (Execute 325C20C, allowedSource 325C1A4).
#[derive(Debug)]
struct ManageSnow(Target, Option<String>, Option<Command>);

pub(in crate::parts) fn manage_snow(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    use Command::*;
    // 325C420–325C4BC: the first of the three skills counts, and of its two commands the first one.
    let first: [(&str, &[(&str, Command)]); 3] = [
        (
            "_isS1RelatedOperate",
            &[
                ("_clearS1SnowTileList", ForgetFront),
                ("_triggerS1SnowForward", Forward),
            ],
        ),
        (
            "_isS2RelatedOperate",
            &[
                ("_triggerS2SnowOutward", Outward),
                ("_tryCreateTokenEndTile", EndTokens),
            ],
        ),
        (
            "_isS3RelatedOperate",
            &[("_resetTilesInRangeList", ForgetRange)],
        ),
    ];
    let (mut chosen, mut command) = (false, None);
    for (skill, commands) in first {
        let counts = n.bool(skill)? && !chosen;
        for &(field, own) in commands {
            if n.bool(field)? && counts && command.is_none() {
                command = Some(own);
            }
        }
        chosen |= counts;
    }
    Ok(Box::new(ManageSnow(
        target(n, "_ownerType")?,
        optional_key(n, "_abilityName")?,
        command,
    )))
}
impl ActionNode for ManageSnow {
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
        let Some(id) = live(b, s, self.0) else {
            return false;
        };
        let found = ability_name(b, board, &self.1).and_then(|name| snow::named(b, id, name));
        let Some(a) = found else { return false };
        if let Some(command) = self.2 {
            snow::command(b, &a, command);
        }
        true
    }
}

/// TriggerAttachListenerToTileAbility (Execute 3304AB8, allowedSource 3304A50).
#[derive(Debug)]
struct AttachTiles {
    owner: Target,
    target: Target,
    name: Option<String>,
    host: bool,
    tiles: Tiles,
    except_root: bool,
    only_new: bool,
}
#[derive(Debug)]
enum Tiles {
    Root,
    /// `_tileRowKey` and `_tileColKey`
    Board(Option<String>, Option<String>),
    /// `_rangeIdKey` and `_rangeId`
    Range(Option<String>, Option<String>),
}
pub(in crate::parts) fn attach_tiles(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (range, at) = (["_rangeIdKey", "_rangeId"], ["_tileRowKey", "_tileColKey"]);
    let tiles = if n.bool("_useTargetRootTile")? {
        n.ignore(Unused::Native, &["_useTileFromBb"]);
        n.ignore(Unused::Native, &range);
        n.ignore(Unused::Native, &at);
        Tiles::Root
    } else if n.bool("_useTileFromBb")? {
        n.ignore(Unused::Native, &range);
        Tiles::Board(optional_key(n, at[0])?, optional_key(n, at[1])?)
    } else {
        n.ignore(Unused::Native, &at);
        Tiles::Range(optional_key(n, range[0])?, optional_key(n, range[1])?)
    };
    Ok(Box::new(AttachTiles {
        owner: target(n, "_ownerType")?,
        target: target(n, "_targetType")?,
        name: optional_key(n, "_abilityName")?,
        host: n.bool("_useHostAsOwner")?,
        tiles,
        except_root: n.bool("_exceptTargetRootTile")?,
        only_new: n.bool("_returnWhetherCreateNewTileListener")?,
    }))
}
impl ActionNode for AttachTiles {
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
        let mut owner = b.action_target(s, self.owner);
        if self.host {
            owner = owner.and_then(|id| b.fetch_host(id));
        }
        let to = b.action_target(s, self.target);
        let Some((id, to)) = owner.filter(|&id| b.alive(id)).zip(to) else {
            return false;
        };
        let found =
            ability_name(b, board, &self.name).and_then(|name| listener::named(b, id, name));
        let Some(a) = found else { return false };
        let root = b.root_tile(to);
        let entry = |key: &Option<String>| b.board(board).int(key.as_deref()?);
        let tiles = match &self.tiles {
            Tiles::Root => root.into_iter().collect(),
            Tiles::Board(row, col) => {
                let at = entry(row).zip(entry(col));
                let at = at.map(|(row, col)| GridPosition { row, col });
                let Some(at) = at.filter(|&at| super::projectile::valid(b, at)) else {
                    return false;
                };
                vec![at]
            }
            Tiles::Range(key, own) => {
                let written = key.as_ref().and_then(|key| b.board(board).text(key));
                let range = written.or(own.as_deref()).filter(|id| !id.is_empty());
                let Some(range) = range else { return false };
                super::envs::box_of(b, (b.grid(to), b.unit(to).direction), range)
            }
        };
        let mut new = false;
        for g in tiles {
            // 33050F8: its tile is asked for again each time.
            if !(self.except_root && b.root_tile(to) == Some(g)) {
                new |= listener::attach_to(b, &a, g);
            }
        }
        new || !self.only_new
    }
}

/// RefreshAttachListenerToTileAbility (Execute 330133C, allowedSource 33012D4).
#[derive(Debug)]
struct Refresh {
    owner: Target,
    name: Option<String>,
    can_use: bool,
    sync: Option<String>,
}
pub(in crate::parts) fn refresh(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Refresh {
        owner: target(n, "_ownerType")?,
        name: optional_key(n, "_abilityName")?,
        can_use: n.bool("_checkCanUseAblityFlag")?,
        sync: optional_key(n, "_syncAbilityName")?,
    }))
}
impl ActionNode for Refresh {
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
        let Some(id) = live(b, s, self.owner) else {
            return false;
        };
        if self.can_use && !b.unit(id).can_attack() {
            return false;
        }
        let found =
            ability_name(b, board, &self.name).and_then(|name| listener::named(b, id, name));
        let Some(a) = found else { return false };
        let from = self.sync.as_ref();
        if let Some(from) = from.and_then(|name| listener::named(b, id, name)) {
            listener::sync(b, &a, &from);
        }
        listener::refresh(b, &a);
        true
    }
}

/// AddAttractToTargetNearestTileUseAbilitySelector (Execute 32FC080, allowedSource 32FC018).
#[derive(Debug)]
struct Attract {
    source: Target,
    target: Target,
    name: Option<String>,
}
pub(in crate::parts) fn attract(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Attract {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        name: optional_key(n, "_abilityName")?,
    }))
}
/// TryGetAttractRouteReachable 2BA10BC. Unlike UpdateAttractCursor it does not go back to the enemy's own tile.
fn attracts(b: &mut BattleController, id: InstanceId, to: GridPosition) -> bool {
    if !b.on_map(to) {
        return false;
    }
    let point = CheckpointData {
        kind: CheckpointData::MOVE,
        time: 0.,
        position: to,
        reach_offset: (0., 0.),
        random_offset: false,
        reach_distance: 0.,
    };
    let mode = b.cursor(b.main_cursor(id)).data.mode;
    let route = b.generate_route(RouteData {
        every_checkpoint: true,
        checkpoints: vec![point],
        ..RouteData::new(mode, b.grid(id), to)
    });
    let stage = b.stage();
    stage.routes.get(&route).reachable(&stage.map, true, true)
}
impl ActionNode for Attract {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let enemy = b.action_target(s, self.target).filter(|&id| b.is_enemy(id));
        let source = b.action_target(s, self.source);
        let (Some(id), Some(source), Some(buff), Some(name)) =
            (enemy, source, s.buff, self.name.as_ref())
        else {
            return false;
        };
        let a = b.named_ability(source, name);
        let Some(selector) = a.and_then(|a| b.ability_selector(&a)) else {
            return false;
        };
        let mut tiles = b.find_tiles(&selector);
        let (x, y) = b.enemy(id).map_position();
        // 32FC710
        let distance = |g: &GridPosition| {
            let (col, row) = g.center();
            (col - x) * (col - x) + (row - y) * (row - y)
        };
        list_sort(&mut tiles, |l, r| distance(l).total_cmp(&distance(r)));
        for g in tiles {
            if attracts(b, id, g) {
                b.attract(id, buff, g);
                return true;
            }
        }
        false
    }
}
