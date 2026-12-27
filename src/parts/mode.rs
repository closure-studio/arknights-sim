use crate::engine::{BattleController as B, Blackboard, InstanceId, PlayerSide};
use crate::read::{Field, Log, Result};
use crate::stage::GridPosition;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

// activity_table.zoneToActivity -> basicInfo.type; stageType alone never selects a mode.
pub(crate) fn activity_mode(zone: Option<&str>) -> u8 {
    match zone {
        Some("act1vhalfidle_zone1") => 19,
        _ => 0,
    }
}

#[derive(Clone, Default)]
pub(crate) struct Cooperation {
    pub sub: u8,
    pub resting: bool,
}
pub(crate) fn life_zero(b: &mut B, side: PlayerSide) -> bool {
    if b.mode_state.find::<Cooperation>().is_none() {
        return false;
    }
    b.emit(
        crate::engine::BattleEvent::LifeZero,
        None,
        crate::engine::Arg::Side(side),
    );
    b.active_sides()
        .any(|p| b.game().unwrap().player(p).life_point > 0)
}
#[derive(Clone, Default)]
pub(crate) struct Inputs {
    pub camera_layer: PlayerSide,
    pub runes: Vec<Value>,
    pub rogue: Option<Rogue>,
    pub firework: Option<Firework>,
    pub sandbox: Option<Sandbox>,
}
#[derive(Clone, Copy)]
pub(crate) struct Rogue {
    pub hp: i32,
    pub max_hp: i32,
}
#[derive(Clone, Default)]
pub(crate) struct Sandbox {
    pub season: i32,
    pub packed: BTreeMap<u32, Vec<i32>>,
    pub gathered: BTreeMap<u32, (i32, i32)>,
    pub original: Vec<(String, GridPosition)>,
}
#[derive(Clone, Default)]
pub(crate) struct Firework {
    pub board: Blackboard,
    pub defaults: [i32; 3],
    pub animal_id: String,
    pub slots: Vec<(String, usize)>,
    pub side: i32,
    pub level: i32,
    pub range: i32,
    pub grids: Vec<GridPosition>,
}
impl Inputs {
    pub fn bind(mut self, log: &Log, root: &Path, mode: u8, runes: &[Value]) -> Result<Self> {
        self.runes = runes.to_vec();
        if matches!(mode, 1 | 14) && self.rogue.is_none() {
            return Err(log.shape(Path::new("input"), "roguelikeInput".into(), "hp and maxHp"));
        }
        if let Some(f) = &mut self.firework {
            if f.animal_id.is_empty() || f.board.truth("enemy_level_type").unwrap_or(false) {
                f.side = f.board.int("side").unwrap_or(f.defaults[0]);
                f.level = f.board.int("rarity").unwrap_or(f.defaults[1]);
                f.range = f.board.int("override_key").unwrap_or(f.defaults[2]);
                f.grids.clear();
                return Ok(self);
            }
            let file = root.join("excel/activity_table.json");
            let value = log.json(&file)?;
            let mut table = Field::root(log, &file, &value)
                .object()?
                .get("fireworkData")?
                .object()?;
            f.side = table
                .get("animalData")?
                .object()?
                .optional(&f.animal_id)
                .map(|v| v.object()?.int("type"))
                .transpose()?
                .unwrap_or(0);
            let plates = table.get("plateData")?;
            f.grids.clear();
            f.level = 0;
            for (id, index) in &f.slots {
                let Some(plate) = plates.clone().object()?.optional(id) else {
                    continue;
                };
                let Some(content) = plate.object()?.get("plateContents")?.items()?.nth(*index)
                else {
                    continue;
                };
                for g in content.object()?.get("plateContent")?.items()? {
                    let g = crate::stage::level::grid(g)?;
                    // 40B0540/283A934: highest plate rank minus one, not the number of slots.
                    f.level = f.level.max(g.row.abs() + g.col.abs() - 1);
                    f.grids.push(g);
                }
            }
        }
        Ok(self)
    }
}
impl Sandbox {
    pub fn has_resource(b: &mut B, id: InstanceId, full: bool) -> bool {
        let Some(s) = &b.game().unwrap().inputs.sandbox else {
            return false;
        };
        if b.mode.kind() == 26 {
            return s
                .gathered
                .get(&b.instance_uid(id))
                .is_some_and(|&(n, cap)| n > 0 && (!full || n >= cap));
        }
        // 2FF89BC: characters keep their pack across deployments, enemies do not.
        let key = if b.is_character(id) {
            b.character_data(id).member.card
        } else {
            b.instance_uid(id)
        };
        let Some(items) = s.packed.get(&key) else {
            return false;
        };
        let n = items.iter().copied().fold(0_i32, i32::wrapping_add);
        if n <= 0 || !full {
            return n > 0;
        }
        let level = b.global_board(2);
        n >= b
            .block_cnt(id)
            .wrapping_mul(b.board(Some(&level)).int("multiplier").unwrap_or(1))
    }
    pub fn placed(b: &B, id: InstanceId) -> bool {
        let Some(s) = &b.game().unwrap().inputs.sandbox else {
            return false;
        };
        if !b.is_character(id) || b.mode.kind() == 26 {
            return false;
        }
        let origin = b.shared(id).origin;
        !s.original
            .iter()
            .any(|(key, g)| key == b.unit_key(id) && Some(*g) == origin)
    }
}
