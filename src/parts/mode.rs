use crate::engine::{BattleController as B, InstanceId, PlayerSide};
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
    pub items: [Option<String>; 4],
    pub gathered: BTreeMap<u32, (i32, i32)>,
    pub original: Vec<(String, GridPosition)>,
}
#[derive(Clone, Default)]
pub(crate) struct Firework {
    pub animal_id: String,
    pub slots: Vec<(String, usize)>,
    pub side: i32,
    pub level: i32,
    pub grids: Vec<GridPosition>,
}
impl Inputs {
    pub fn bind(mut self, log: &Log, root: &Path, mode: u8, runes: &[Value]) -> Result<Self> {
        self.runes = runes.to_vec();
        if matches!(mode, 1 | 14) && self.rogue.is_none() {
            return Err(log.shape(Path::new("input"), "roguelikeInput".into(), "hp and maxHp"));
        }
        if let Some(s) = self.sandbox.as_mut().filter(|_| mode != 22) {
            // 2DBDE1C/2FF9950: the shipped Sandbox V2 config maps item IDs to pack names.
            let file = root.join("excel/sandbox_perm_table.json");
            let value = log.json(&file)?;
            let topics = Field::root(log, &file, &value)
                .object()?
                .get("detail")?
                .object()?
                .get("SANDBOX_V2")?;
            let mut rows = topics.members()?;
            let (_, row) = rows
                .next()
                .ok_or_else(|| topics.shape("one Sandbox V2 topic"))?;
            if rows.next().is_some() {
                return Err(topics.shape("one Sandbox V2 topic"));
            }
            let keys = row.object()?.get("materialKeywordData")?;
            s.items = Default::default();
            for (item, kind) in keys.members()? {
                let name = kind.string()?;
                let packs = ["WOOD", "STONE", "IRON", "DIAMOND"]; // ResPackType, cs 857955
                if let Some(i) = packs.iter().position(|&k| k == name) {
                    s.items[i].get_or_insert_with(|| item.to_owned());
                }
            }
        }
        if let Some(f) = &mut self.firework {
            f.grids.clear();
            f.level = 0;
            if f.animal_id.is_empty() {
                f.side = 0;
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
                    if !f.grids.contains(&g) {
                        f.grids.push(g);
                    }
                }
            }
        }
        Ok(self)
    }
}
#[derive(Clone, Default)]
struct Collected {
    packed: BTreeMap<u32, Vec<i32>>,
    total: BTreeMap<String, i32>,
    level: BTreeMap<String, i32>,
}
impl Sandbox {
    /// 2FF89BC: characters keep their pack across deployments, enemies do not.
    fn pack_key(b: &B, id: InstanceId) -> u32 {
        if b.is_character(id) {
            b.character_data(id).member.card
        } else {
            b.instance_uid(id)
        }
    }
    /// 26CA8A8, 2FF9744: not the V3 manager. Notify after each debit, before reading the next.
    pub fn collect(b: &mut B, id: InstanceId) -> bool {
        let Some(input) = b.game().and_then(|g| g.inputs.sandbox.as_ref()) else {
            return false;
        };
        let key = Self::pack_key(b, id);
        if b.mode.kind() == 22 || !input.packed.contains_key(&key) {
            return false;
        }
        let items = input.items.clone();
        if b.mode_state.find::<Collected>().is_none() {
            b.mode_state.add(Collected {
                packed: input.packed.clone(),
                ..Default::default()
            });
        }
        let mut any = false;
        for (i, item) in items.into_iter().enumerate() {
            let Some(item) = item.filter(|k| !k.is_empty()) else {
                continue;
            };
            let state = b.mode_state.get_mut::<Collected>();
            let Some(n) = state.packed.get_mut(&key).and_then(|p| p.get_mut(i)) else {
                continue;
            };
            if *n <= 0 {
                continue;
            }
            // 2FF8E28, 2FF8B24, 277089C
            for counts in [&mut state.total, &mut state.level] {
                let sum = counts.entry(item.clone()).or_default();
                *sum = sum.wrapping_add(*n);
            }
            *n = 0;
            b.raise(
                crate::engine::BuffEvent::SandboxOwnerResChanged,
                id,
                Default::default(),
            );
            any = true;
        }
        any
    }
    pub fn has_resource(b: &mut B, id: InstanceId, full: bool) -> bool {
        let Some(s) = &b.game().unwrap().inputs.sandbox else {
            return false;
        };
        if b.mode.kind() == 22 {
            return s
                .gathered
                .get(&b.instance_uid(id))
                .is_some_and(|&(n, cap)| n > 0 && (!full || n >= cap));
        }
        let n = s.packed_count(b, id);
        n > 0 && (!full || n >= Self::capacity(b, id))
    }
    fn packed_count(&self, b: &B, id: InstanceId) -> i32 {
        let packed = b
            .mode_state
            .find::<Collected>()
            .map_or(&self.packed, |c| &c.packed);
        packed
            .get(&Self::pack_key(b, id))
            .into_iter()
            .flatten()
            .copied()
            .fold(0_i32, i32::wrapping_add)
    }
    fn capacity(b: &mut B, id: InstanceId) -> i32 {
        let level = b.global_board(2);
        b.block_cnt(id)
            .wrapping_mul(b.board(Some(&level)).int("multiplier").unwrap_or(1))
    }
    // 3001E30 / 2FF9A40: even an empty pack can have no room.
    pub(in crate::parts) fn pack_full(b: &mut B, id: InstanceId) -> bool {
        let Some(s) = b
            .game()
            .and_then(|game| game.inputs.sandbox.as_ref())
            .filter(|_| b.mode.kind() != 22)
        else {
            return false;
        };
        let n = s.packed_count(b, id);
        Self::capacity(b, id).wrapping_sub(n) < 1
    }
    pub fn placed(b: &B, id: InstanceId) -> bool {
        let Some(s) = &b.game().unwrap().inputs.sandbox else {
            return false;
        };
        if !b.is_character(id) || b.mode.kind() == 22 {
            return false;
        }
        let origin = b.shared(id).origin;
        !s.original
            .iter()
            .any(|(key, g)| key == b.unit_key(id) && Some(*g) == origin)
    }
}
