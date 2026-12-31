use super::{Part, Site, optional_key};
use crate::engine::{
    BattleController, Direct, PlayerSide,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::Snapshot,
};
use crate::entity::BattleSide;
use crate::read::Object;
use crate::stage::{GridPosition, Member};

/// SpawnTokenOnTileByBlackboard: on the tiles of a range around the `row` and `col` of the board.
#[derive(Debug)]
struct Spawn {
    member: Option<Member>,
    range: Option<String>,
    valid: Option<String>,
    direction: Option<String>,
    others: bool,
    vacant: bool,
    check: bool,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    let member = crate::parts::unit::token(o, super::favor(o))?;
    if let Some(m) = &member {
        site.t.instances.push((m.clone(), site.user.file.into()));
    }
    Ok(Box::new(Spawn {
        member,
        range: optional_key(o, "_rangeId")?,
        valid: optional_key(o, "_validTileBlackboard")?,
        direction: optional_key(o, "_dirBlackboard")?,
        others: o.bool("_excludeTileInBlackboard")?,
        vacant: o.bool("_onlySpawnOnNoCharacterTile")?,
        check: o.bool("_checkBuildableType")?,
    }))
}

impl ActionNode for Spawn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 3373410.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let board = b.board(board);
        let int = |key: &str| board.int(key).unwrap_or(0);
        let range = board.text("range_id").or(self.range.as_deref());
        let Some(range) = range.filter(|id| !id.is_empty()).map(str::to_owned) else {
            return false;
        };
        let (row, col) = (int("row"), int("col"));
        let from = GridPosition { row, col };
        let direction = self.direction.as_deref().map_or(0, int);
        if !b.on_map(from) {
            return false;
        }
        let Some(member) = &self.member else {
            return true;
        };
        let squad = &b.running_game().run.squad;
        let index = squad.iter().rposition(|d| d.member == *member);
        let index = index.expect("a run loads the token of the spawn node");
        let direction = u8::try_from(direction).unwrap_or(4);
        for at in super::super::envs::box_of(b, (from, direction), &range) {
            // _ValidateTile 3373974, after those before it have spawned.
            let marked = |key: &String| b.tile_board(at).is_some_and(|own| own.has(key));
            if !self.valid.as_ref().is_none_or(marked)
                || self.vacant && b.bottom(at).is_some()
                || self.others && at == from
            {
                continue;
            }
            // 337374C: LEFT, ENEMY, DEFAULT, not by force.
            let options = Direct {
                check_build: self.check,
                skip_preprocess: true,
                allegiance: Some(BattleSide::Enemy),
                ..Default::default()
            };
            b.create_runtime_instance(index, at, 3, PlayerSide::Default, options);
        }
        true
    }
}
