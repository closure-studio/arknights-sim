mod map;
pub use map::Gate;
mod route;
mod wave;
use crate::data::schema::{Board, Options};
pub(crate) use wave::WaveDef;
pub(crate) enum Admission {
    WaveAndFinal,
    FinalOnly,
    Unmanaged,
}

pub(crate) struct Group {
    pub key: String,
    pub route: usize,
    pub hp: i32,
    pub defense: i32,
    pub admission: Admission,
    pub exit_damage: Option<i32>,
    pub track: Vec<[f64; 2]>,
}
pub struct Scenario {
    pub(crate) is_campaign: bool,
    pub(crate) options: Options,
    board: Board,
    pub(crate) waves: Vec<WaveDef>,
    pub(crate) groups: Vec<Group>,
}
