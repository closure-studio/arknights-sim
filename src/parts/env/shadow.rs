//! Mainline16Manager. Count, temporary escape, occupation and last notification are independent.
use super::*;

// 2937324
pub(crate) const KEY: &str = "env_v066_mainline16_ctrl";

struct Shadow([Arc<str>; 2]);
impl Manager for Shadow {}
pub(crate) fn read(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    o.ignore(Unused::Battle, &["_mapEffectKey", "_tileBorderEffects"]);
    Ok(Arc::new(Shadow([
        o.string("_tileOutside")?.into(),
        o.string("_tileInside")?.into(),
    ])))
}

#[derive(Clone, Copy, Default)]
struct Cell {
    count: i32,
    remaining: f32,
    deployed: bool,
    reported: bool,
}
impl Cell {
    // 29360EC, 293620C
    fn inside(self) -> bool {
        self.count > 0 && self.remaining < 0.001 && !self.deployed
    }
}
#[derive(Clone)]
struct State {
    me: Part,
    names: [Arc<str>; 2],
    tiles: Vec<Vec<Cell>>,
    record: bool,
}
impl State {
    fn cell(&mut self, g: Grid) -> &mut Cell {
        &mut self.tiles[g.row as usize][g.col as usize]
    }
}

impl Component for Shadow {
    // 29346C4, 29349A8–4B3C. remove_env releases the listeners and matrices together.
    fn init(&self, b: &mut B, me: Part) {
        let board = &b.environment(me.uid).unwrap().board;
        let record = b.board(Some(board)).int("is_record_time").unwrap_or(0) != 0;
        let tiles = vec![vec![Cell::default(); b.map().width]; b.map().height];
        b.env_state(me).add(State {
            me,
            names: self.0.clone(),
            tiles,
            record,
        });
        for event in [BattleEvent::UnitBorn, BattleEvent::UnitFinish] {
            b.env_listen(
                me.uid,
                event,
                Arc::new(move |b, (target, _)| {
                    // 29363BC, 293656C, 29366A4: profession, not the Trap subclass.
                    let Some(id) =
                        target.filter(|&id| b.is_character(id) && b.profession(id) != 256)
                    else {
                        return;
                    };
                    if let Some(at) = b.root_tile(id) {
                        b.env_state(me).get_mut::<State>().cell(at).deployed =
                            event == BattleEvent::UnitBorn;
                        update(b, me, at);
                    }
                }),
            );
        }
    }
    // 2934D24–4E98: tick the positive counts even under an operator.
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        for at in b.all_tiles() {
            let cell = b.env_state(me).get_mut::<State>().cell(at);
            if cell.count > 0 {
                cell.remaining = (cell.remaining - dt.as_float()).max(0.);
                update(b, me, at);
            }
        }
        // 293537C, 2935438: float LE first, then FP LE on the difference.
        if b.env_state(me).get::<State>().record {
            let limit = b.stage().rules.max_play_time;
            if limit > crate::math::EPS
                && (Fp::from_float(limit) - b.user_fixed_play_time().0).at_most(Fp::from(0))
            {
                b.finish_game(crate::engine::GameResult::Win, false, None);
            }
        }
    }
}

// 293508C–5280, 2936878–6900: publish the edge before reapplying a bottom trap.
fn update(b: &mut B, me: Part, at: Grid) {
    let state = b.env_state(me).get_mut::<State>();
    let cell = state.cell(at);
    let inside = cell.inside();
    if inside == cell.reported {
        return;
    }
    cell.reported = inside;
    let name = state.names[usize::from(inside)].clone();
    let trap = b
        .bottom(at)
        .filter(|&id| b.character_data(id).token.as_ref().is_some_and(|t| t.trap));
    b.refresh_options_only(at, if inside { 256 } else { 1 }, trap);
    b.change_env(
        me.uid,
        Change {
            name: &name,
            tile: Some(at),
            ..Default::default()
        },
    );
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Edit {
    Count(bool),
    Escape(f32),
}
impl B {
    pub(crate) fn shadow_manager(&self) -> Option<Part> {
        Some(self.env(KEY)?.find::<State>()?.me)
    }
    pub(crate) fn in_shadow(&mut self, me: Part, at: Grid) -> bool {
        self.env_state(me).get_mut::<State>().cell(at).inside()
    }
    pub(crate) fn change_shadow(&mut self, me: Part, at: Grid, edit: Edit) {
        let state = self.env_state(me).get_mut::<State>();
        let cell = state.cell(at);
        match edit {
            Edit::Count(true) => {
                cell.count += 1;
                // 2935954/5974 really index the timer by [row][row].
                state.tiles[at.row as usize][at.row as usize].remaining = 0.;
            }
            Edit::Count(false) => cell.count -= 1,
            // 2935C9C, 2936018
            Edit::Escape(time) if cell.count > 0 => cell.remaining = cell.remaining.max(time),
            Edit::Escape(_) => return,
        }
        update(self, me, at);
    }
}
