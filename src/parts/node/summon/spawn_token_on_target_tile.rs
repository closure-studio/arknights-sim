use super::{Part, Site, one_of, target};
use crate::engine::{
    BattleController, Blackboard, Direct, ObjectPtr, PlayerSide,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::{AbilityPtr, BattleSide, BuffData};
use crate::parts::target::tile::Options;
use crate::read::{Fields, Object, Rule::Scope, Unused};
use crate::stage::Member;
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

#[derive(Debug)]
struct Spawn {
    condition: Option<Condition>,
    source: ActionTargetType,
    target: ActionTargetType,
    ignore_source: bool,
    ignore_target: bool,
    snapshot: bool,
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
            "_spawnTokenFromCards": "false",
            "_tileFromBlackboard": "false",
            "_tileFromBlackboardFixed": "false",
            "_loadTileFromCharacterSharedData": "false",
            "_useDirectionFromSharedData": "false"
        ),
    );
    o.ignore(
        Unused::Native,
        &[
            "_locatedColBBKey",
            "_locatedRowBBKey",
            "_refreshTokenCardCooldown",
            "_useTokenKeyDirectly",
            "_forceSpawn",
            "_spawnTokenKey",
            "_respawnSameToken",
            "_returnIfSpawnFailed",
            "_ignoreAdvancedBuildableMask",
            "_specifierPlayerSideType",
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
        let favor = if o.field.value["_tokenToSpawn"]["inst"]
            .get("favorPoint")
            .is_some()
        {
            "favorPoint"
        } else {
            "favorBattlePhase"
        };
        Instance::Serialized(crate::parts::unit::token(o, favor)?)
    };
    let buffs = register(o, site, &instance)?;
    Ok(Box::new(Spawn {
        condition: None,
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ignore_source: o.bool("_ignoreSourceType")?,
        ignore_target: o.bool("_ignoreTargetType")?,
        snapshot: o.bool("_tileFromSnapshot")?,
        instance,
        side,
        check: o.bool("_checkBuildableType")?,
        preprocess: o.bool("_doRuneProcess")?,
        buffs,
    }))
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
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        ignore_source: false,
        ignore_target: false,
        snapshot: false,
        instance,
        side,
        check: o.bool("_checkBuildableType")?,
        preprocess: false,
        buffs,
    }))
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
        let tile = if self.snapshot {
            s.tile
        } else {
            target.and_then(|id| b.root_tile(id))
        };
        let Some(mut tile) = tile else { return false };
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
        if let Some(id) = b.create_runtime_instance(index, tile, 3, player, options) {
            let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
            for data in &self.buffs {
                b.new_buff_from_boards(id, source, data, board.unwrap(), None, ability.as_ref());
            }
        }
        true
    }
}
