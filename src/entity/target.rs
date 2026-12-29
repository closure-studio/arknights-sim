use crate::engine::{Blackboard, RangeData, RangeOptions, SelectorData, TriggerData};
use std::sync::Arc;

/// A path ID is local to one instantiated prefab, including each copy of a module talent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PartPath {
    pub id: i64,
    pub module: Option<usize>,
}
impl From<i64> for PartPath {
    fn from(id: i64) -> Self {
        Self { id, module: None }
    }
}

/// Index into [`super::Unit::ranges`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RangeId(pub usize);
/// Index into [`super::Unit::selectors`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SelectorId(pub usize);
/// Index into [`super::Unit::triggers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TriggerId(pub usize);

/// What an ability gives its selector, and that its range, as they are reset for it.
#[derive(Clone, Debug)]
pub(crate) struct Targeting {
    pub ability: Option<super::AbilityRef>,
    pub board: Arc<Blackboard>,
    /// An ActionPurposeMask.
    pub purpose: u8,
    pub range: RangeOptions,
}

/// What a unit finds its targets with: each component of its prefabs once, as more than one ability can have
/// it. Loading builds it and nothing changes it.
#[derive(Clone, Default)]
pub(crate) struct Searches {
    pub ranges: Vec<RangeData>,
    pub selectors: Vec<SelectorData>,
    pub triggers: Vec<TriggerData>,
    /// The triggers in the order in which UnitMode.OnInit resets them (2BCA558). The last one decides.
    pub resets: Vec<(TriggerId, Arc<Targeting>)>,
    /// Those that a new forward extension reaches while their mode is off too (2BD6140).
    pub follows: Vec<TriggerId>,
    /// The module object being assembled, if any.
    pub module: Option<usize>,
    pub paths: (Vec<PartPath>, Vec<PartPath>, Vec<PartPath>),
}

/// The index of the component `path`, whose data are made if it is a new one.
fn known<T>(paths: &mut Vec<PartPath>, values: &mut Vec<T>, path: PartPath, value: T) -> usize {
    let known = paths.iter().position(|&known| known == path);
    known.unwrap_or_else(|| {
        paths.push(path);
        values.push(value);
        values.len() - 1
    })
}

impl Searches {
    pub fn path(&self, id: i64) -> PartPath {
        PartPath {
            id,
            module: self.module,
        }
    }
    pub fn range(&mut self, (path, mut data): (i64, RangeData)) -> RangeId {
        let path = self.path(path);
        data.path.module = self.module;
        RangeId(known(&mut self.paths.0, &mut self.ranges, path, data))
    }
    pub fn selector(&mut self, path: i64, data: SelectorData) -> SelectorId {
        let path = self.path(path);
        SelectorId(known(&mut self.paths.1, &mut self.selectors, path, data))
    }
    pub fn trigger(&mut self, path: i64, data: TriggerData) -> TriggerId {
        let path = self.path(path);
        TriggerId(known(&mut self.paths.2, &mut self.triggers, path, data))
    }
}
