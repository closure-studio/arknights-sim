use super::{Part, Site, one_of, target};
use crate::engine::{
    BattleController, Blackboard, Direct, Fp, InstanceId, ObjectPtr, PlayerSide, Spawn as Placed,
    SpawnResult,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::{AbilityPtr, BattleSide, BuffData};
use crate::parts::target::tile::Options;
use crate::read::{Fields, Object, Rule::Scope, Unused};
use crate::stage::{GridPosition, Member};
use std::sync::Arc;

#[derive(Debug)]
enum Instance {
    Board,
    Serialized(Option<Member>),
}

impl Instance {
    // CreateAdvCharInstFromBlackboard 2BFA5C0: a missing board never selects the serialized instance.
    fn member(&self, board: &Blackboard) -> Option<Member> {
        if let Self::Serialized(member) = self {
            return member.clone();
        }
        Some(Member {
            card: 0,
            character: board.text("token_key")?.to_owned(),
            level: board.int("level").unwrap_or(1),
            phase: board.int("phase").unwrap_or(0).try_into().ok()?,
            skill: board.int("skill_index").unwrap_or(-1),
            skill_level: board.int("skill_level").unwrap_or(0),
            potential: 0,
            favor: 0,
            skin: None,
            module: None,
        })
    }
}

#[derive(Debug)]
struct Condition {
    options: Options,
    offset: bool,
    blacklist: String,
    key: String,
}

/// `_spawnTokenFromCards`: the token card of the source, SpawnTokenFreely 2787E88.
#[derive(Debug)]
struct FromCard {
    ignore_advanced: bool,
    force: bool,
    refresh: bool,
    fails: bool,
}

#[derive(Debug)]
struct Spawn {
    condition: Option<Condition>,
    card: Option<FromCard>,
    /// The keys of the row and the column with `_loadTileFromCharacterSharedData`.
    shared: Option<[String; 2]>,
    source: ActionTargetType,
    target: ActionTargetType,
    ignore_source: bool,
    ignore_target: bool,
    snapshot: bool,
    /// `_tileFromBlackboardFixed`: the tile of the board, whatever the others say.
    fixed: bool,
    /// `_useDirectionFromSharedData`
    turned: bool,
    instance: Instance,
    side: Option<BattleSide>,
    check: bool,
    preprocess: bool,
    buffs: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    use super::super::{require, wants};
    require(
        o,
        Scope,
        wants!(
            "_tileFromBlackboard": "false"
        ),
    );
    o.ignore(Unused::Native, &["_specifierPlayerSideType"]);
    let shared = if o.bool("_loadTileFromCharacterSharedData")? {
        let [row, col] = ["_locatedRowBBKey", "_locatedColBBKey"].map(|key| o.word(key));
        Some([row?.unwrap_or_default(), col?.unwrap_or_default()])
    } else {
        o.ignore(Unused::Native, &["_locatedColBBKey", "_locatedRowBBKey"]);
        None
    };
    if o.bool("_spawnTokenFromCards")? {
        return from_card(o, site, shared);
    }
    o.ignore(
        Unused::Native,
        &[
            "_refreshTokenCardCooldown",
            "_useTokenKeyDirectly",
            "_forceSpawn",
            "_spawnTokenKey",
            "_respawnSameToken",
            "_returnIfSpawnFailed",
            "_ignoreAdvancedBuildableMask",
        ],
    );
    if o.word("_tileEffect")?.is_some() {
        return Err(o.reject("_tileEffect", Scope("require no spawn effect")));
    }
    o.ignore(Unused::Native, &["_createEffectOnTokenTile"]);
    let side = if o.bool("_specifierSideType")? {
        require(
            o,
            Scope,
            wants!("_specifierRelativeSideType": "false", "_playerSide": "\"DEFAULT\""),
        );
        Some(one_of(
            o,
            "_spawnedTokenSideType",
            &super::super::unit::SIDES,
            Scope("require one side"),
        )?)
    } else {
        o.ignore(
            Unused::Native,
            &[
                "_specifierRelativeSideType",
                "_spawnedTokenSideType",
                "_playerSide",
            ],
        );
        None
    };
    let instance = if o.bool("_readDataFromBlackboard")? {
        o.ignore(Unused::Native, &["_tokenToSpawn"]);
        Instance::Board
    } else {
        Instance::Serialized(crate::parts::unit::token(o, super::favor(o))?)
    };
    let buffs = register(o, site, &instance)?;
    Ok(Box::new(Spawn {
        condition: None,
        card: None,
        shared,
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ignore_source: o.bool("_ignoreSourceType")?,
        ignore_target: o.bool("_ignoreTargetType")?,
        snapshot: o.bool("_tileFromSnapshot")?,
        fixed: o.bool("_tileFromBlackboardFixed")?,
        turned: o.bool("_useDirectionFromSharedData")?,
        instance,
        side,
        check: o.bool("_checkBuildableType")?,
        preprocess: o.bool("_doRuneProcess")?,
        buffs,
    }))
}

// 3371828–3371C54
fn from_card(o: &mut Object<'_>, site: &mut Site<'_, '_>, shared: Option<[String; 2]>) -> Part {
    use super::super::{require, wants};
    require(
        o,
        Scope,
        wants!("_useTokenKeyDirectly": "false", "_respawnSameToken": "false"),
    );
    o.ignore(
        Unused::Native,
        &[
            "_spawnTokenKey",
            "_tokenToSpawn",
            "_readDataFromBlackboard",
            "_specifierSideType",
            "_specifierRelativeSideType",
            "_spawnedTokenSideType",
            "_playerSide",
            "_checkBuildableType",
            "_doRuneProcess",
            "_createEffectOnTokenTile",
        ],
    );
    if o.word("_tileEffect")?.is_some() {
        return Err(o.reject("_tileEffect", Scope("require no spawn effect")));
    }
    let instance = Instance::Serialized(None);
    let buffs = register(o, site, &instance)?;
    Ok(Box::new(Spawn {
        condition: None,
        card: Some(FromCard {
            ignore_advanced: o.bool("_ignoreAdvancedBuildableMask")?,
            force: o.bool("_forceSpawn")?,
            refresh: o.bool("_refreshTokenCardCooldown")?,
            fails: o.bool("_returnIfSpawnFailed")?,
        }),
        shared,
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ignore_source: o.bool("_ignoreSourceType")?,
        ignore_target: o.bool("_ignoreTargetType")?,
        snapshot: o.bool("_tileFromSnapshot")?,
        fixed: o.bool("_tileFromBlackboardFixed")?,
        turned: o.bool("_useDirectionFromSharedData")?,
        instance,
        side: None,
        check: false,
        preprocess: false,
        buffs,
    }))
}

impl FromCard {
    /// None: the node stops there with false.
    fn spawn(
        &self,
        b: &mut BattleController,
        source: Option<InstanceId>,
        at: GridPosition,
        direction: Option<u8>,
    ) -> Option<Option<InstanceId>> {
        let host = source.filter(|&id| b.is_character(id))?;
        let options = Placed {
            free: true,
            force: self.force,
            ignore_advanced: self.ignore_advanced,
            ..Placed::default()
        };
        let direction = direction.unwrap_or(b.unit(host).direction); // 3371BF0
        // 2787FE4: a token has no card to give.
        let card = Some(host).filter(|&id| !b.character_data(id).is_token());
        let card = card.and_then(|id| b.token_card(id));
        let done = card.map(|card| (card, b.spawn_card(card, at, direction, options)));
        let Some((card, SpawnResult::Succeeded(id))) = done else {
            return (!self.fails).then_some(None);
        };
        if self.refresh && id.is_some() {
            b.card_mut(card).remaining = Some(Fp::default());
        }
        Some(id)
    }
}

fn register(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    instance: &Instance,
) -> crate::read::Result<Vec<Arc<BuffData>>> {
    if let Some(member) = instance.member(site.board) {
        site.t.instances.push((member, site.user.file.into()));
    }
    let mut buffs = Vec::new();
    let rows = o.get("_buffs")?;
    if !rows.value.is_null() {
        for row in rows.items()? {
            buffs.push(super::super::buff::new_buff(o, row.object()?, None, site)?);
        }
    }
    Ok(buffs)
}

/// SpawnTokenOnTargetTileWithCondition 3372214, GatherBuffs 33727F8.
pub(in crate::parts) fn conditional(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    if o.word("_tileEffect")?.is_some() {
        return Err(o.reject("_tileEffect", Scope("require no spawn effect")));
    }
    let side = if o.bool("_specifierSideType")? {
        Some(one_of(
            o,
            "_spawnedTokenSideType",
            &super::super::unit::SIDES,
            Scope("require one side"),
        )?)
    } else {
        o.ignore(Unused::Native, &["_spawnedTokenSideType"]);
        None
    };
    let instance = Instance::Serialized(crate::parts::unit::token(o, "favorPoint")?);
    let buffs = register(o, site, &instance)?;
    let mut fields = o.get("_options")?.object()?;
    let options = Options::read(&mut fields)?;
    fields.close();
    Ok(Box::new(Spawn {
        condition: Some(Condition {
            options,
            offset: o.bool("_tileFromBlackboard")?,
            blacklist: o.word("_tileBlackList")?.unwrap_or_default(),
            key: o.word("_tileBlackListKey")?.unwrap_or_default(),
        }),
        card: None,
        shared: None,
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ignore_source: false,
        ignore_target: false,
        snapshot: false,
        fixed: false,
        turned: false,
        instance,
        side,
        check: o.bool("_checkBuildableType")?,
        preprocess: false,
        buffs,
    }))
}

impl Spawn {
    // 3371A08
    fn grant(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        source: Option<InstanceId>,
        board: Option<&BoardRef>,
        s: &Snapshot,
    ) {
        let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
        for data in &self.buffs {
            b.new_buff_from_boards(id, source, data, board.unwrap(), None, ability.as_ref());
        }
    }
}

impl ActionNode for Spawn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // SpawnTokenOnTargetTile.Execute 3371144, non-card path 33717C8.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let target = b.action_target(s, self.target);
        if (!self.ignore_source && source.is_none()) || (!self.ignore_target && target.is_none()) {
            return false;
        }
        let tile = if let Some([row, col]) = &self.shared {
            // 3371354–3371454
            let target = target.filter(|&id| b.is_character(id));
            let shared = target.map(|id| &b.shared(id).board);
            let shared = shared.filter(|_| !row.is_empty() && !col.is_empty());
            let int = |bb: &Blackboard, key| bb.int(key).unwrap_or_default();
            let at = shared.map(|bb| GridPosition {
                row: int(bb, row),
                col: int(bb, col),
            });
            at.filter(|&at| b.map().contains(at))
        } else if self.snapshot {
            s.tile
        } else {
            target.and_then(|id| b.root_tile(id))
        };
        let tile = if self.fixed && (self.shared.is_none() || tile.is_some()) {
            // 337146C–3371504
            let own = b.board(board);
            let at = own.int("row").zip(own.int("col"));
            let at = at.map(|(row, col)| GridPosition { row, col });
            at.filter(|&at| b.on_map(at))
        } else {
            tile
        };
        let Some(mut tile) = tile else { return false };
        let direction = if self.turned {
            // 33715F8–3371AD8
            let Some(id) = source.filter(|&id| b.is_character(id)) else {
                return false;
            };
            Some(b.shared(id).board.int("direction").unwrap_or(3) as u8)
        } else {
            None
        };
        if let Some(c) = &self.condition {
            let bb = b.board(board);
            if c.offset {
                tile.col += bb.int("col").unwrap_or_default();
                tile.row += bb.int("row").unwrap_or_default();
            }
            // 33724AC–3372534: Verify precedes the exact tile key test.
            if !b.map().contains(tile) || !c.options.accepts(b, tile) {
                return false;
            }
            let excluded = bb.text(&c.key).unwrap_or(&c.blacklist);
            if !excluded.is_empty() && excluded.split('|').any(|k| k == b.tile(tile).key.as_ref()) {
                return false;
            }
        }
        if let Some(card) = &self.card {
            let Some(id) = card.spawn(b, source, tile, direction) else {
                return false;
            };
            if let Some(id) = id {
                self.grant(b, id, source, board, s);
            }
            return true;
        }
        let (player, side) = match self.side {
            Some(side) if self.condition.is_none() => (PlayerSide::Default, side),
            side => {
                let Some((player, original)) = source.and_then(|id| b.sides(ObjectPtr::new(b, id)))
                else {
                    return false;
                };
                (player, side.unwrap_or(original))
            }
        };
        let Some(member) = self.instance.member(b.board(board)) else {
            return matches!(self.instance, Instance::Board);
        };
        let Some(index) = b
            .running_game()
            .run
            .squad
            .iter()
            .rposition(|d| d.member == member)
        else {
            return true;
        };
        let options = Direct {
            check_build: self.check,
            skip_preprocess: !self.preprocess,
            allegiance: Some(side),
            ..Default::default()
        };
        // 3371938/1A08: a failed runtime placement skips the grants but still succeeds.
        if let Some(id) =
            b.create_runtime_instance(index, tile, direction.unwrap_or(3), player, options)
        {
            self.grant(b, id, source, board, s);
        }
        true
    }
}
