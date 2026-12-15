mod map;
pub use map::Gate;
mod route;
mod wave;
use crate::data::schema::{Board, Options};
pub(crate) use wave::WaveDef;
pub(crate) struct Group {
    pub key: String,
    pub route: usize,
    pub hp: i32,
    pub defense: i32,
    pub blocks_wave: bool,
    pub blocks_finish: bool,
    pub exit_damage: Option<i32>,
    pub track: Vec<[f64; 2]>,
}
pub struct Scenario {
    pub(crate) options: Options,
    board: Board,
    pub(crate) wave: WaveDef,
    pub(crate) groups: Vec<Group>,
}
