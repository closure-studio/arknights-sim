//! Package a5 action nodes: OneLine dynamic buff tile checks, mode switches, and option rewrites.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, By, InstanceId,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result, Rule::Data};
use crate::stage::GridPosition;

type Node = Result<Box<dyn ActionNode>>;

const DIRECTION_NAMES: [&str; 4] = ["UP", "RIGHT", "DOWN", "LEFT"];

fn direction(o: &mut Object<'_>, key: &str) -> Result<u8> {
    one_of(
        o,
        key,
        &[("UP", 0), ("RIGHT", 1), ("DOWN", 2), ("LEFT", 3)],
        Data("require Direction"),
    )
}

fn buff_board(b: &Battle, id: InstanceId, key: &str) -> Option<BoardRef> {
    let found = b.enabled_buffs(id, key, By::Anyone).next()?;
    b.unit(found.target).buffs.board(found.uid).cloned()
}

/// LitePhysicsUtil.FindTilesInLine_DISPOSE (2AADCE4).
fn find_tiles_in_line(b: &Battle, start: GridPosition, dir: u8) -> Vec<GridPosition> {
    let (drow, dcol) = match dir {
        0 => (1, 0),
        1 => (0, 1),
        2 => (-1, 0),
        3 => (0, -1),
        _ => return Vec::new(),
    };
    let mut tiles = Vec::new();
    let mut pos = start;
    while b.on_map(pos) {
        tiles.push(pos);
        pos = GridPosition {
            row: pos.row + drow,
            col: pos.col + dcol,
        };
    }
    tiles
}

/// Shared DirectionTile and optional buff-BB row/col resolution (32BAD9C, 32C0698–32C0864).
fn resolve_tile_and_dir(
    b: &Battle,
    source: InstanceId,
    default_dir: u8,
    use_current_tile_dir: bool,
    use_location_from_bb: bool,
    buff_key: Option<&str>,
) -> (GridPosition, u8) {
    let mut start = b.grid(source);
    let mut dir = default_dir;
    if !use_current_tile_dir {
        return (start, dir);
    }
    let mut tile_dir = b
        .root_tile(source)
        .and_then(|g| crate::parts::tile::live::tile_direction(b, g));
    if use_location_from_bb {
        if let Some(bb) = buff_key.and_then(|key| buff_board(b, source, key)) {
            let board = b.board(Some(&bb));
            let row = board.int("row").unwrap_or(-1);
            let col = board.int("col").unwrap_or(-1);
            if (row & col) != -1 {
                let at = GridPosition { row, col };
                if b.on_map(at) {
                    if let Some(d) = crate::parts::tile::live::tile_direction(b, at) {
                        start = at;
                        tile_dir = Some(d);
                    }
                }
            }
        }
    }
    if let Some(d) = tile_dir {
        dir = d;
    }
    (start, dir)
}

/// SwitchDynamicBuffTileModeOneLine._GetLineTileCnt (32BB040).
fn line_tile_cnt(b: &Battle, tiles: &[GridPosition], start_index: usize) -> usize {
    if tiles.len() <= start_index {
        return 0;
    }
    tiles[start_index..]
        .iter()
        .take_while(|&&g| b.tile_mode(g).is_some())
        .count()
}

/// CheckDynamicBuffTileModeOneLine (Execute 32B9308, allowedSource 32B92A0).
#[derive(Debug)]
struct CheckDynamicBuffTileModeOneLine {
    source: Target,
    direction: u8,
    use_current_tile_direction: bool,
    mode_index: i32,
    except_current_tile: bool,
    record_direction: bool,
    blackboard_key: Option<String>,
}

pub(in crate::parts) fn check_dynamic_buff_tile_mode_one_line(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(CheckDynamicBuffTileModeOneLine {
        source: target(o, "_sourceType")?,
        direction: direction(o, "_direction")?,
        use_current_tile_direction: o.bool("_useCurrentTileDirection")?,
        mode_index: o.int("_modeIndex")?,
        except_current_tile: o.bool("_exceptCurrentTile")?,
        record_direction: o.bool("_dontCheckButRecordDirectionToBb")?,
        blackboard_key: optional_key(o, "_blackBoardKey")?,
    }))
}

impl ActionNode for CheckDynamicBuffTileModeOneLine {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let mut dir = self.direction;
        if self.use_current_tile_direction {
            if let Some(d) = b
                .root_tile(source)
                .and_then(|g| crate::parts::tile::live::tile_direction(b, g))
            {
                dir = d;
            }
            if self.record_direction {
                let Some(key) = self.blackboard_key.as_deref() else {
                    return false;
                };
                b.write(
                    board,
                    key,
                    Value::String(DIRECTION_NAMES[dir as usize].to_owned()),
                );
                return true;
            }
        }
        let tiles = find_tiles_in_line(b, b.grid(source), dir);
        let idx = usize::from(self.except_current_tile);
        tiles
            .get(idx)
            .and_then(|&g| b.tile_mode(g))
            .is_some_and(|mode| mode as i32 == self.mode_index)
    }
}

/// SwitchDynamicBuffTileModeOneLine (Execute 32BA6A8, _GetTile 32BAD9C, _GetLineTileCnt 32BB040,
/// allowedSource 32BA640).
#[derive(Debug)]
struct SwitchDynamicBuffTileModeOneLine {
    source: Target,
    direction: u8,
    use_current_tile_direction: bool,
    use_location_from_bb: bool,
    update_direction_before_apply: bool,
    buff_key: Option<String>,
    mode_index: i32,
    except_current_tile: bool,
    switch_one_tile_each_time: bool,
    tile_index_key: Option<String>,
    mode_index_delta_when_final_tile: i32,
    only_assign_cnt: bool,
    ability_name: Option<String>,
    blackboard_key: Option<String>,
}

pub(in crate::parts) fn switch_dynamic_buff_tile_mode_one_line(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(SwitchDynamicBuffTileModeOneLine {
        source: target(o, "_sourceType")?,
        direction: direction(o, "_direction")?,
        use_current_tile_direction: o.bool("_useCurrentTileDirection")?,
        use_location_from_bb: o.bool("_useLocationFromBBAsCurrentTile")?,
        update_direction_before_apply: o.bool("_updateDirectionBeforeApply")?,
        buff_key: optional_key(o, "_buffKey")?,
        mode_index: o.int("_modeIndex")?,
        except_current_tile: o.bool("_exceptCurrentTile")?,
        switch_one_tile_each_time: o.bool("_switchOneTileEachTime")?,
        tile_index_key: optional_key(o, "_tileIndexKey")?,
        mode_index_delta_when_final_tile: o.int("_modeIndexDeltaWhenFinalTile")?,
        only_assign_cnt: o.bool("_dontSwitchModeOnlyAssignTileCntToAbilityBb")?,
        ability_name: optional_key(o, "_abilityName")?,
        blackboard_key: optional_key(o, "_blackboardKey")?,
    }))
}

impl ActionNode for SwitchDynamicBuffTileModeOneLine {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let (start, dir) = resolve_tile_and_dir(
            b,
            source,
            self.direction,
            self.use_current_tile_direction,
            self.use_location_from_bb,
            self.buff_key.as_deref(),
        );
        if self.update_direction_before_apply {
            let cur = b.unit(source).direction;
            if (dir == 1 && cur == 3) || (dir == 3 && cur == 1) {
                b.set_body_and_face_direction(source, crate::math::DIRECTIONS[dir as usize], false);
            }
        }
        let tiles = find_tiles_in_line(b, start, dir);
        let start_index = usize::from(self.except_current_tile);
        let line_cnt = line_tile_cnt(b, &tiles, start_index) as i32;
        let target_index = if self.switch_one_tile_each_time {
            let (Some(idx_key), Some(buff_key)) =
                (self.tile_index_key.as_deref(), self.buff_key.as_deref())
            else {
                return false;
            };
            let Some(bb) = buff_board(b, source, buff_key) else {
                return false;
            };
            let idx = b.board(Some(&bb)).int(idx_key).unwrap_or(0);
            if idx > line_cnt {
                return false;
            }
            idx
        } else {
            0
        };
        for (i, &g) in tiles.iter().enumerate().skip(start_index) {
            if b.tile_mode(g).is_none() {
                break;
            }
            if !self.only_assign_cnt
                && (!self.switch_one_tile_each_time || target_index == i as i32)
            {
                let mode = if line_cnt == i as i32 {
                    self.mode_index + self.mode_index_delta_when_final_tile
                } else {
                    self.mode_index
                };
                if let Ok(mode) = usize::try_from(mode) {
                    b.switch_tile(g, mode);
                }
            }
        }
        if !self.only_assign_cnt {
            return true;
        }
        let (Some(ability_name), Some(bb_key)) =
            (self.ability_name.as_deref(), self.blackboard_key.as_deref())
        else {
            return false;
        };
        let Some(ability) = b.named_ability(source, ability_name) else {
            return false;
        };
        let ability_board = b.ability(&ability).board.clone();
        b.write(Some(&ability_board), bb_key, Value::Number(line_cnt as f32));
        true
    }
}

/// RewriteDynamicBuffTileOptionsOneLine (Execute 32C04EC, allowedSource 32C0484).
#[derive(Debug)]
struct RewriteDynamicBuffTileOptionsOneLine {
    source: Target,
    direction: u8,
    use_current_tile_direction: bool,
    use_location_from_bb: bool,
    buff_key: Option<String>,
    keep_current_obstacle_like: bool,
    is_obstacle_like: bool,
    except_current_tile: bool,
}

pub(in crate::parts) fn rewrite_dynamic_buff_tile_options_one_line(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(RewriteDynamicBuffTileOptionsOneLine {
        source: target(o, "_sourceType")?,
        direction: direction(o, "_direction")?,
        use_current_tile_direction: o.bool("_useCurrentTileDirection")?,
        use_location_from_bb: o.bool("_useLocationFromBBAsCurrentTile")?,
        buff_key: optional_key(o, "_buffKey")?,
        keep_current_obstacle_like: o.bool("_keepCurrentObstacleLike")?,
        is_obstacle_like: o.bool("_isObstacleLike")?,
        except_current_tile: o.bool("_exceptCurrentTile")?,
    }))
}

impl ActionNode for RewriteDynamicBuffTileOptionsOneLine {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let (start, dir) = resolve_tile_and_dir(
            b,
            source,
            self.direction,
            self.use_current_tile_direction,
            self.use_location_from_bb,
            self.buff_key.as_deref(),
        );
        let tiles = find_tiles_in_line(b, start, dir);
        let start_index = usize::from(self.except_current_tile);
        for &g in tiles.iter().skip(start_index) {
            if b.tile_mode(g).is_none() {
                break;
            }
            let mut tile = b.tile(g).clone();
            let allow = if self.keep_current_obstacle_like {
                false
            } else {
                tile.cost = tile.class.move_cost(self.is_obstacle_like);
                self.is_obstacle_like
            };
            let _ = b.try_tile(g, tile, allow);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::engine::{
        BattleController as Battle, Blackboard, BlackboardValue as Value, Buff, action::BUFF,
    };
    use crate::parts::NODES;
    use crate::parts::buff::BuffTable;
    use crate::parts::node::{Templates, User};
    use crate::read::{Field, Log};
    use crate::stage::prefab::shipped;
    use crate::stage::{GameData, GridPosition, map::TileMap};
    use serde_json::{Value as Json, json};
    use std::collections::BTreeMap;
    use std::path::Path;

    fn load_node(raw: Json) -> crate::engine::action::ActionList {
        let root = Path::new("data/gamedata");
        let file = Path::new("data/gamedata/battle/buff_template_data.json");
        let buffs = BuffTable::new(root);
        let raw_map = BTreeMap::new();
        let breaks = BTreeMap::new();
        let mut t = Templates::new(
            NODES,
            &raw_map,
            (&buffs, &breaks),
            (root, &shipped::LEVEL_INPUTS),
        );
        Log::load(|log| {
            t.ability_actions(
                Field::root(log, file, &raw),
                &Blackboard::default(),
                User {
                    log,
                    file,
                    path: "actions",
                },
            )
        })
        .unwrap()
    }

    fn shipped_node(template: &str, class: &str) -> Json {
        let text = std::fs::read_to_string("data/gamedata/battle/buff_template_data.json").unwrap();
        let all: Json = serde_json::from_str(&text).unwrap();
        fn find<'a>(v: &'a Json, class: &str) -> Option<&'a Json> {
            match v {
                Json::Object(map) => {
                    if map
                        .get("$type")
                        .and_then(|t| t.as_str())
                        .is_some_and(|t| t.contains(&format!("+{class},")))
                    {
                        return Some(v);
                    }
                    map.values().find_map(|c| find(c, class))
                }
                Json::Array(arr) => arr.iter().find_map(|c| find(c, class)),
                _ => None,
            }
        }
        find(&all[template], class).unwrap().clone()
    }

    fn map_positions(map: &TileMap) -> impl Iterator<Item = GridPosition> {
        let (h, w) = (map.height as i32, map.width as i32);
        (0..h).flat_map(move |row| (0..w).map(move |col| GridPosition { row, col }))
    }

    fn spawn_any_enemy(b: &mut Battle) -> crate::engine::InstanceId {
        let route = b
            .stage()
            .routes
            .level
            .iter()
            .find_map(|r| r.clone())
            .unwrap();
        let key = b.stage().enemies.0[0].level_key.clone();
        b.spawn_with_route(
            crate::engine::scheduler::MAIN,
            &key,
            route,
            &Default::default(),
        )
        .unwrap()
    }

    #[test]
    fn sandrope_and_sandrope_2_load_through_tile_reader_and_cache_direction() {
        for key in ["tile_sandrope", "tile_sandrope_2"] {
            let def = shipped::LEVEL_INPUTS
                .tile(&Log::default(), key)
                .unwrap()
                .unwrap()
                .as_ref()
                .unwrap();
            assert_eq!(&*def.key, key);
            assert!(def.grants.is_none());
        }
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let mut run = crate::stage::Run::load(
            &data,
            "act22side_02",
            &shipped::LEVEL_INPUTS,
            &Default::default(),
        )
        .unwrap();
        let def_right = shipped::LEVEL_INPUTS
            .tile(&Log::default(), "tile_sandrope")
            .unwrap()
            .unwrap()
            .as_ref()
            .unwrap();
        let g_right = GridPosition { row: 1, col: 1 };
        let g_default = GridPosition { row: 1, col: 2 };
        let g_plain = GridPosition { row: 1, col: 3 };
        let map = &mut run.stage.map;
        map.tile_mut(g_right).class = def_right.class.clone();
        map.tile_mut(g_right)
            .board
            .put("direction", Value::String("right".into()));
        map.tile_mut(g_default).class = def_right.class.clone();
        map.tile_mut(g_default).board = Blackboard::default();
        let mut b = Battle::new(0);
        b.start_game(run.into());
        assert_eq!(
            crate::parts::tile::live::tile_direction(&b, g_right),
            Some(1)
        );
        assert_eq!(
            crate::parts::tile::live::tile_direction(&b, g_default),
            Some(3)
        );
        assert_eq!(crate::parts::tile::live::tile_direction(&b, g_plain), None);
    }

    #[test]
    fn check_dynamic_buff_tile_mode_one_line_checks_and_records_direction() {
        let check_list = load_node(json!([shipped_node(
            "prtrop_t[skill_trigger]",
            "CheckDynamicBuffTileModeOneLine"
        )]));
        let mut record_raw =
            shipped_node("prtrop_s[tile_storage]", "CheckDynamicBuffTileModeOneLine");
        let record_list = load_node(json!([record_raw.clone()]));
        record_raw["_blackBoardKey"] = json!("");
        let record_empty = load_node(json!([record_raw]));

        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let mut run = crate::stage::Run::load(
            &data,
            "act22side_02",
            &shipped::LEVEL_INPUTS,
            &Default::default(),
        )
        .unwrap();
        let sandrope = shipped::LEVEL_INPUTS
            .tile(&Log::default(), "tile_sandrope")
            .unwrap()
            .unwrap()
            .as_ref()
            .unwrap();
        let (dyn_tile, dir_tile) = {
            let map = &run.stage.map;
            let dyn_tile = map_positions(map)
                .find(|&g| {
                    &*map.tile(g).key == "tile_reedf"
                        && map.contains(GridPosition {
                            row: g.row,
                            col: g.col + 1,
                        })
                })
                .unwrap();
            (
                dyn_tile,
                GridPosition {
                    row: dyn_tile.row,
                    col: dyn_tile.col + 1,
                },
            )
        };
        let map = &mut run.stage.map;
        map.tile_mut(dir_tile).class = sandrope.class.clone();
        map.tile_mut(dir_tile)
            .board
            .put("direction", Value::String("left".into()));
        let mut b = Battle::new(0);
        b.start_game(run.into());
        let enemy = spawn_any_enemy(&mut b);
        b.set_position(enemy, dir_tile.center());
        let buff = b
            .add_buff(
                enemy,
                Some(enemy),
                Buff {
                    key: "test".into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap();
        let mut s = b.snapshot();
        s.buff = buff;
        assert!(b.run_actions(&check_list, None, BUFF, &mut s));
        assert!(b.switch_tile(dyn_tile, 1));
        assert!(!b.run_actions(&check_list, None, BUFF, &mut s));

        let bb = b.boards.insert(Blackboard::default());
        assert!(b.run_actions(&record_list, Some(&bb), BUFF, &mut s));
        assert_eq!(b.board(Some(&bb)).text("direction"), Some("LEFT"));
        assert!(!b.run_actions(&record_empty, Some(&bb), BUFF, &mut s));
    }

    #[test]
    fn switch_and_rewrite_dynamic_buff_tile_one_line_follow_contiguous_tiles() {
        let mut switch_one_raw = shipped_node(
            "prtrop_s[destroy_bridge_interrupt]",
            "SwitchDynamicBuffTileModeOneLine",
        );
        let switch_all = load_node(json!([switch_one_raw.clone()]));
        switch_one_raw["_modeIndex"] = json!(1);
        switch_one_raw["_switchOneTileEachTime"] = json!(true);
        switch_one_raw["_tileIndexKey"] = json!("switch_tile_index");
        switch_one_raw["_modeIndexDeltaWhenFinalTile"] = json!(1);
        let switch_one = load_node(json!([switch_one_raw]));

        let mut count_raw =
            shipped_node("prtrop_m0_s1[cooldown]", "SwitchDynamicBuffTileModeOneLine");

        let mut rewrite_raw = shipped_node(
            "prtrop_s[destroy_bridge_interrupt]",
            "RewriteDynamicBuffTileOptionsOneLine",
        );
        let rewrite_block = load_node(json!([rewrite_raw.clone()]));
        rewrite_raw["_keepCurrentObstacleLike"] = json!(true);
        let rewrite_keep = load_node(json!([rewrite_raw]));

        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let mut run = crate::stage::Run::load(
            &data,
            "act22side_02",
            &shipped::LEVEL_INPUTS,
            &Default::default(),
        )
        .unwrap();
        let sandrope = shipped::LEVEL_INPUTS
            .tile(&Log::default(), "tile_sandrope")
            .unwrap()
            .unwrap()
            .as_ref()
            .unwrap();
        let (t2, t1, dir_tile) = {
            let map = &run.stage.map;
            let t1 = map_positions(map)
                .find(|&g| {
                    let left = GridPosition {
                        row: g.row,
                        col: g.col - 1,
                    };
                    let right = GridPosition {
                        row: g.row,
                        col: g.col + 1,
                    };
                    &*map.tile(g).key == "tile_reedf"
                        && map.contains(left)
                        && &*map.tile(left).key == "tile_reedf"
                        && map.contains(right)
                        && &*map.tile(right).key != "tile_reedf"
                })
                .unwrap();
            (
                GridPosition {
                    row: t1.row,
                    col: t1.col - 1,
                },
                t1,
                GridPosition {
                    row: t1.row,
                    col: t1.col + 1,
                },
            )
        };
        let stop_tile = GridPosition {
            row: t2.row,
            col: t2.col - 1,
        };
        let map = &mut run.stage.map;
        map.tile_mut(dir_tile).class = sandrope.class.clone();
        map.tile_mut(dir_tile)
            .board
            .put("direction", Value::String("left".into()));
        if map.contains(stop_tile) {
            map.tile_mut(stop_tile).terrain = None;
        }
        let mut b = Battle::new(0);
        b.start_game(run.into());
        let enemy = spawn_any_enemy(&mut b);
        let ability_name = b
            .unit(enemy)
            .attached
            .iter()
            .map(|a| b.ability(a).meta.name.to_string())
            .find(|n| !n.is_empty())
            .unwrap();
        count_raw["_abilityName"] = json!(ability_name);
        let count_ok = load_node(json!([count_raw.clone()]));
        count_raw["_abilityName"] = json!("NoSuchAbility");
        let count_missing = load_node(json!([count_raw]));

        b.set_position(enemy, dir_tile.center());
        b.set_direction(enemy, 1);
        let storage = b
            .add_buff(
                enemy,
                Some(enemy),
                Buff {
                    key: "prtrop_s[tile_storage]".into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap()
            .unwrap();
        let storage_bb = b
            .unit(storage.target)
            .buffs
            .board(storage.uid)
            .cloned()
            .unwrap();
        b.write(Some(&storage_bb), "row", Value::Number(dir_tile.row as f32));
        b.write(Some(&storage_bb), "col", Value::Number(dir_tile.col as f32));
        b.write(Some(&storage_bb), "switch_tile_index", Value::Number(1.0));
        let mut s = b.snapshot();
        s.buff = Some(storage);

        assert!(b.run_actions(&count_ok, None, BUFF, &mut s));
        assert_eq!(b.unit(enemy).direction, 3);
        let ability = b.named_ability(enemy, &ability_name).unwrap();
        assert_eq!(
            b.board(Some(&b.ability(&ability).board))
                .int("quicksand_tile_cnt"),
            Some(2)
        );
        assert!(!b.run_actions(&count_missing, None, BUFF, &mut s));

        assert!(b.run_actions(&switch_one, None, BUFF, &mut s));
        assert_eq!((b.tile_mode(t1), b.tile_mode(t2)), (Some(1), Some(0)));
        b.write(Some(&storage_bb), "switch_tile_index", Value::Number(2.0));
        assert!(b.run_actions(&switch_one, None, BUFF, &mut s));
        assert_eq!((b.tile_mode(t1), b.tile_mode(t2)), (Some(1), Some(2)));
        b.write(Some(&storage_bb), "switch_tile_index", Value::Number(3.0));
        assert!(!b.run_actions(&switch_one, None, BUFF, &mut s));

        assert!(b.run_actions(&switch_all, None, BUFF, &mut s));
        assert_eq!((b.tile_mode(t1), b.tile_mode(t2)), (Some(0), Some(0)));

        let before = (b.tile(t1).cost, b.tile(t2).cost);
        assert!(b.run_actions(&rewrite_keep, None, BUFF, &mut s));
        assert_eq!((b.tile(t1).cost, b.tile(t2).cost), before);
        assert!(b.run_actions(&rewrite_block, None, BUFF, &mut s));
        assert_eq!(
            (b.tile(t1).cost, b.tile(t2).cost),
            (TileMap::OBSTACLE, TileMap::OBSTACLE)
        );
        if b.on_map(stop_tile) {
            assert_ne!(b.tile(stop_tile).cost, TileMap::OBSTACLE);
        }
        s.buff = None;
        assert!(!b.run_actions(&rewrite_block, None, BUFF, &mut s));
    }
}
