//! Act43SideBattleManager (cs 79866): the cells that cameras film, blockers and who stands there.
use super::*;
use crate::parts::node::projectile::valid;
use crate::stage::map::FOUR;

#[cfg(test)]
mod tests;

pub(crate) const FILM: &str = "env_031_act43side"; // ENV_SYSTEM_KEY
const MARGIN: i32 = 5; // 288CD74, half of BOUNDARY_EXTENSION_LENGTH
const DARK: i32 = -1;
const BLOCKER: i32 = -2;
const FILMED: i32 = 0x2ff; // 288AA38 / 288AC6C: every profession but TRAP

struct Film {
    characters: [String; 2],
    enemies: [String; 2],
    born: String,
    tiles: [String; 2],
    width: i32,
    speed: f32,
}
#[derive(Clone)]
struct Shooting(Arc<Film>);

pub(crate) fn read(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Shooting(Arc::new(Film {
        characters: [
            o.string("_characterLeaveShootingAreaStatus")?.into(),
            o.string("_characterEnterShootingAreaStatus")?.into(),
        ],
        enemies: [
            o.string("_enemyLeaveShootingAreaStatus")?.into(),
            o.string("_enemyEnterShootingAreaStatus")?.into(),
        ],
        born: o.string("_enemyBornStatus")?.into(),
        tiles: [
            o.string("_tileOffStatus")?.into(),
            o.string("_tileOnStatus")?.into(),
        ],
        width: o.int("_extraShootingWidth")?,
        speed: o.float("_shootingAreaSpeedScale")?,
    }))))
}

/// m_shootingArea and m_cameraList. A cell is a direction, dark or a blocker.
#[derive(Clone)]
pub(crate) struct Area {
    uid: u32,
    film: Arc<Film>,
    rows: i32,
    cols: i32,
    cells: Vec<i32>,
    cameras: Vec<ObjectPtr>,
    width: i32,
    pub speed: Fp,
}
impl Area {
    // 288B774 / 288BABC
    fn index(&self, at: Grid) -> Option<usize> {
        let (row, col) = (at.row + MARGIN, at.col + MARGIN);
        ((0..self.rows).contains(&row) && (0..self.cols).contains(&col))
            .then(|| (row * self.cols + col) as usize)
    }
    /// 288B8E4, which has no check of its own; 288ACF4 with it.
    pub fn direction(&self, at: Grid) -> Option<u8> {
        self.index(at)
            .and_then(|i| u8::try_from(self.cells[i]).ok())
    }
    /// 288BCF0: from the cell after `at` to the first blocker.
    fn line(&mut self, mut at: Grid, direction: u8) {
        let (row, col) = FOUR[usize::from(direction)];
        if self.index(at).is_none() {
            return;
        }
        loop {
            at = Grid {
                row: at.row + row,
                col: at.col + col,
            };
            match self.index(at) {
                Some(i) if self.cells[i] != BLOCKER => self.cells[i] = direction.into(),
                _ => return,
            }
        }
    }
}

impl Manager for Shooting {}
impl Component for Shooting {
    fn init(&self, b: &mut B, me: Part) {
        let board = b.environment(me.uid).unwrap().board.clone();
        let delta = b.board(Some(&board)).int("extra_shooting_width_delta");
        let map = b.map();
        let rows = map.height as i32 + 2 * MARGIN;
        let cols = map.width as i32 + 2 * MARGIN;
        let area = Area {
            uid: me.uid,
            film: self.0.clone(),
            rows,
            cols,
            cells: vec![DARK; (rows * cols) as usize],
            cameras: vec![],
            width: self.0.width + delta.unwrap_or(0),
            speed: b.fp(Some(&board), "speed_scale", self.0.speed),
        };
        b.env_state(me).add(area);
        // 288A768
        let film = self.0.clone();
        let born = move |b: &mut B, (id, _): (Option<Id>, crate::engine::Arg)| {
            let Some(id) = id.filter(|&id| b.alive(id)) else {
                return;
            };
            if b.is_enemy(id) {
                send(b, me.uid, &film.born, id);
            } else if b.profession(id) & !FILMED == 0 && lit(b, b.grid(id)) {
                send(b, me.uid, &film.characters[1], id);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
        // 288AB48
        for event in [
            BattleEvent::RallypointReborn,
            BattleEvent::RallypointDead,
            BattleEvent::RallypointlikeSwitch,
        ] {
            let film = self.0.clone();
            let changed = move |b: &mut B, (id, _): (Option<Id>, crate::engine::Arg)| {
                let Some(id) = id.filter(|&id| b.is_character(id)) else {
                    return;
                };
                if b.profession(id) & !FILMED == 0 {
                    let on = lit(b, b.grid(id));
                    send(b, me.uid, &film.characters[usize::from(on)], id);
                }
            };
            b.env_listen(me.uid, event, Arc::new(changed));
        }
        // 288AE08
        let over = move |b: &mut B, _: (Option<Id>, crate::engine::Arg)| {
            b.env_state(me).get_mut::<Area>().cameras.clear();
        };
        b.env_listen(me.uid, BattleEvent::GameOver, Arc::new(over));
    }
}

fn send(b: &mut B, uid: u32, name: &str, id: Id) {
    let target = Some(id);
    b.change_env(
        uid,
        Change {
            name,
            target,
            ..Default::default()
        },
    );
}
pub(crate) fn area(b: &B) -> Option<&Area> {
    b.env(FILM)?.find()
}
pub(crate) fn lit(b: &B, at: Grid) -> bool {
    area(b).is_some_and(|area| area.direction(at).is_some())
}

/// UpdateShootingArea 288B120. False without the manager, as the others.
pub(crate) fn film(b: &mut B, camera: Id, on: bool) -> bool {
    let ptr = ObjectPtr::new(b, camera);
    let Some(area) = b.manager_state::<Area>(FILM) else {
        return false;
    };
    area.cameras.retain(|own| *own != ptr);
    if on {
        area.cameras.push(ptr);
    }
    refresh(b);
    true
}
/// OnBlockChanged 288B668.
pub(crate) fn block(b: &mut B, at: Grid, on: bool) -> bool {
    let Some(area) = b.manager_state::<Area>(FILM) else {
        return false;
    };
    if let Some(i) = area.index(at) {
        area.cells[i] = if on { BLOCKER } else { DARK };
    }
    refresh(b);
    true
}
/// OnEnemyInteractWithShootingArea 288B830.
pub(crate) fn interact(b: &mut B, id: Id, enter: bool) -> bool {
    let Some(area) = area(b) else { return false };
    let (uid, film) = (area.uid, area.film.clone());
    send(b, uid, &film.enemies[usize::from(enter)], id);
    true
}

/// _DoUpdate 288B230.
fn refresh(b: &mut B) {
    let mut area = area(b).expect("its caller has asked").clone();
    for cell in area.cells.iter_mut().filter(|cell| **cell != BLOCKER) {
        *cell = DARK;
    }
    for camera in area.cameras.clone() {
        let Some(id) = camera.lock(b) else { continue };
        let (at, direction) = (b.grid(id), b.unit(id).direction);
        // 288BB60: the way with row and column exchanged leads to the side lines.
        let (col, row) = FOUR[usize::from(direction)];
        area.line(at, direction);
        for k in 1..=area.width {
            for k in [k, -k] {
                let from = Grid {
                    row: at.row + row * k,
                    col: at.col + col * k,
                };
                area.line(from, direction);
            }
        }
    }
    let (uid, film) = (area.uid, area.film.clone());
    b.manager_state::<Area>(FILM).unwrap().cells = area.cells;
    // 288BE60 also tells each cell of the extended map, which only EnvEffectToGridPosition shows.
    for at in b.all_tiles() {
        if valid(b, at) {
            let name = &film.tiles[usize::from(lit(b, at))];
            b.change_env(
                uid,
                Change {
                    name,
                    tile: Some(at),
                    ..Default::default()
                },
            );
        }
    }
    // 288C0B0: both lists of a kind are complete before the first status. UnitManager.enemies / characters are
    // the tables of a side, and their enumerator counts down (8DB7CC4).
    for (side, names) in [
        (BattleSide::Enemy, &film.enemies),
        (BattleSide::Ally, &film.characters),
    ] {
        let units = b.tables().of_side(side).to_vec();
        let (on, off): (Vec<_>, Vec<_>) = units
            .into_iter()
            .rev()
            .filter(|&id| b.alive(id))
            .map(|id| (ObjectPtr::new(b, id), lit(b, b.grid(id))))
            .partition(|&(_, on)| on);
        for (list, name) in [(on, &names[1]), (off, &names[0])] {
            for (ptr, _) in list {
                if let Some(id) = ptr.lock(b) {
                    send(b, uid, name, id);
                }
            }
        }
    }
}
