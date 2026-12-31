//! WangTileSelector 2B40180–2B412E0: where 望 can put another stone.
use super::*;
use crate::engine::By;
use crate::math::Vec2;

#[derive(Debug)]
pub(super) struct Config {
    /// `_subFilterType` SKILL_3_INSTANT, around the place it is asked for.
    instant: bool,
    /// `_builtStoneCntBuffKey` and `_maxBuiltCntBBKey`.
    count: String,
    most: String,
}
pub(in crate::parts) fn read(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let kinds = [("NONE", 0), ("SKILL_3", 1), ("SKILL_3_INSTANT", 2)];
    let own = Config {
        instant: f.member("_subFilterType", &kinds, Scope("require a sub filter"))? == 2,
        count: f.word("_builtStoneCntBuffKey")?.unwrap_or_default(),
        most: f.word("_maxBuiltCntBBKey")?.unwrap_or_default(),
    };
    let base = read_tiles(f, None, None)?;
    Ok(Arc::new(Tiles {
        stones: Some(own),
        ..base
    }))
}
/// m_maxStoneBuiltCnt and m_targetPos.
#[derive(Clone, Default)]
struct Places {
    most: i32,
    around: Option<GridPosition>,
}
impl Config {
    /// 2B40180
    pub(super) fn set_data(&self, state: &mut crate::entity::States, board: &Blackboard) {
        let most = board.int(&self.most).unwrap_or(0);
        match state.find_mut::<Places>() {
            Some(own) => own.most = most,
            None => state.add(Places { most, around: None }),
        }
    }
    /// FindTiles 2B40228: the cell around which it looks, and the center of the search.
    pub(super) fn center(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        at: Vec2,
    ) -> Option<Vec2> {
        let selector = b.selector(s);
        let owner = selector.owner.lock(b)?;
        let left =
            selector.own.get::<Places>().most - b.stack_of(owner, &self.count, By::Anyone, false);
        if selector.given.most as i64 > i64::from(left) {
            return None;
        }
        let (around, center) = if self.instant {
            (GridPosition::from_vector_position(at.0, at.1), at)
        } else {
            let board = b.board(Some(&b.ability(selector.ability.as_ref()?).board));
            let (row, col) = board.int("row").zip(board.int("col"))?;
            let around = GridPosition { row, col };
            if !b.on_map(around) {
                return None;
            }
            // 2B4049C: mapPosition of that cell.
            (around, around.center())
        };
        b.selector_mut(s).own.get_mut::<Places>().around = Some(around);
        Some(center)
    }
    /// _DoFilter 2B40528, after that of its base.
    pub(super) fn filter(
        &self,
        b: &mut BattleController,
        s: &SelectorRef,
        tiles: &mut Vec<GridPosition>,
    ) {
        // _FilterWangNormal 2B405F8
        tiles.retain(|&at| {
            let tile = b.tile(at);
            let place = !tile.highland || tile.buildable & 2 != 0 && tile.conditions & 1 != 0;
            b.bottom(at).is_none() && b.mode.is_grid_valid(b, at) && place && b.stone_markable(at)
        });
        // _SortCandidates 2B407E0
        let count = tiles.len();
        b.random_imp().shuffle(tiles, count);
        let selector = b.selector(s);
        let most = selector.given.most;
        if count > most {
            let around = selector.own.get::<Places>().around;
            // 2B41168
            let rank = |at: GridPosition| {
                let tile = b.tile(at);
                let turn = around.filter(|_| !self.instant).map(|own| turn(at, own));
                let empty = b.enemies_on(at).is_empty();
                (tile.highland, empty, tile.buildable != 0, turn)
            };
            crate::sort::list_sort(tiles, |&a, &c| rank(a).cmp(&rank(c)));
        }
        tiles.truncate(most);
    }
}
/// _GetDirectionPriority 2B40C60: above, to the right, below, to the left.
fn turn(at: GridPosition, own: GridPosition) -> u8 {
    match (at.col.cmp(&own.col), at.row > own.row) {
        (std::cmp::Ordering::Equal, true) => 0,
        (std::cmp::Ordering::Greater, _) => 1,
        (std::cmp::Ordering::Equal, false) => 2,
        (std::cmp::Ordering::Less, _) => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::BlackboardValue;
    use crate::parts::node::event_tests::token_projectile::deploy;

    const fn at(row: i32, col: i32) -> GridPosition {
        GridPosition { row, col }
    }
    /// 2B407E0 on main_01-01. Beside (3, 3) are a road to the right, one to the left, a wall above and one below.
    #[test]
    fn a_stone_comes_to_the_ground_first_and_to_an_enemy_before() {
        let (mut b, id, _) = deploy("char_2027_wang", 1);
        for _ in 0..45 {
            b.on_tick(|_, _| {});
        }
        let ctrl = b.named_ability(id, "SpawnToken").unwrap();
        let mark = b.ability(&ctrl).children[0].0.clone();
        let s = b.ability(&mark).selector.clone().unwrap();
        let board = b.ability(&mark).board.clone();
        let around = |b: &mut BattleController, at: GridPosition| {
            for (key, value) in [("row", at.row), ("col", at.col)] {
                b.write(Some(&board), key, BlackboardValue::Number(value as f32));
            }
        };
        around(&mut b, at(3, 3));
        let mut visited = b.clone();
        for cell in [at(3, 4), at(3, 2), at(4, 3), at(2, 3)] {
            assert_eq!(b.find_tiles(&s), [cell]);
            assert!(b.mark_stone(1, cell, &mark));
        }
        assert!(b.find_tiles(&s).is_empty());
        // 望 stands above (3, 5).
        around(&mut b, at(3, 5));
        assert_eq!(b.find_tiles(&s), [at(3, 6)]);

        let b = &mut visited;
        while b.enemies().next().is_none() {
            assert!(b.fixed_frame_cnt() < 1500);
            b.on_tick(|_, _| {});
        }
        let enemy = b.enemies().next().unwrap().0;
        b.force_position(enemy, (2., 3.));
        b.on_tick(|_, _| {});
        assert_eq!(b.find_tiles(&s), [at(3, 2)]);
        // 2B40228: as many stones as she may have stand already.
        b.selector_mut(&s).own.get_mut::<Places>().most = 0;
        assert!(b.find_tiles(&s).is_empty());
        b.selector_mut(&s).own.get_mut::<Places>().most = 1;
        assert_eq!(b.find_tiles(&s), [at(3, 2)]);
        around(b, at(9, 3));
        assert!(b.find_tiles(&s).is_empty());
    }
}
