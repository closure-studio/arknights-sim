use super::{Part, Site, one_of, target};
use crate::engine::{
    BattleController, Blackboard, Direct, ObjectPtr, PlayerSide,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::{AbilityPtr, BattleSide, BuffData};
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
            module: None,
        })
    }
}

#[derive(Debug)]
struct Spawn {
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
    Ok(Box::new(Spawn {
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
        let Some(tile) = tile else { return false };
        let (player, side) = match self.side {
            Some(side) => (PlayerSide::Default, side),
            None => {
                let Some(sides) = source.and_then(|id| b.sides(ObjectPtr::new(b, id))) else {
                    return false;
                };
                sides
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
