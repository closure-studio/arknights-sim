use serde::Serialize;
use std::collections::BTreeMap;
#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct Enemy<'a> {
    #[serde(skip)]
    pub(crate) group: usize,
    pub key: &'a str,
    pub route: usize,
    pub hp: i32,
    pub born: usize,
    pub pos: [f64; 2],
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Running,
    Win,
    Loss,
}
#[derive(Clone, Serialize, Debug, PartialEq)]
pub struct State<'a> {
    pub frame: usize,
    pub life: i32,
    pub cost: usize,
    pub spawned: usize,
    pub killed: usize,
    pub leaked: usize,
    pub result: Outcome,
    pub towers: Vec<[usize; 3]>,
    pub enemies: BTreeMap<usize, Enemy<'a>>,
    #[serde(skip)]
    pub(crate) slots: Vec<usize>,
}
impl State<'_> {
    pub fn deployed_slots(&self) -> &[usize] {
        &self.slots
    }
}
