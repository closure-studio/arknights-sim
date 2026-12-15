/// A scheduled spawn. Equal frames keep the source action order.
pub(crate) struct Spawn {
    pub frame: usize,
    pub group: usize,
}
