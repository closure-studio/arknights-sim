use super::*;
use crate::engine::{
    BuffId, OptionsData, TargetOptions,
    action::{ActionList, FROM_ENVIRONMENT},
};
use crate::entity::{BuffData, Dictionary};
use crate::parts::{
    buff,
    node::User,
    target::options::target_options,
    tile::{Handler, TileHandler},
};

struct Actions {
    names: Vec<String>,
    list: ActionList,
    options: Option<Arc<OptionsData>>,
    tile: bool,
    pairs: Blackboard,
}
fn options(o: &mut Object<'_>, k: &str) -> Result<Arc<OptionsData>> {
    let mut opts = o.get(k)?.object()?;
    opts.serialized();
    let result = target_options(&mut opts)?;
    opts.close();
    Ok(Arc::new(result))
}
fn actions(
    o: &mut Object<'_>,
    load: &mut Load<'_>,
    unit: bool,
    tile: bool,
) -> Result<Arc<dyn Executor>> {
    let options = unit.then(|| options(o, "_options")).transpose()?;
    let pairs = if tile {
        board(o.get("_blackboardPairs")?)?
    } else {
        Blackboard::default()
    };
    let mut bb = load.bb.clone();
    bb.assign(&pairs);
    let names = o.words("_envStatus")?;
    let mut a = o.get("_actions")?.object()?;
    let text = a.get("SerializedState")?;
    let refs = a.get("SerializedObjectReferences")?;
    refs.require(
        refs.items()?.len() == 0,
        Data("require no external action references"),
    )?;
    let json = text.log.parse(text.file, text.string()?.as_bytes())?;
    let list = load.effects.actions(
        load.data,
        load.p,
        Field::root(text.log, text.file, &json),
        &bb,
    )?;
    a.close();
    Ok(Arc::new(Actions {
        names,
        list,
        options,
        tile,
        pairs,
    }))
}
pub(crate) fn global_actions(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    actions(o, l, false, false)
}
pub(crate) fn unit_actions(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    actions(o, l, true, false)
}
pub(crate) fn tile_actions(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    actions(o, l, false, true)
}
pub(crate) fn on_tile(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    actions(o, l, true, true)
}
impl Component for Actions {}
impl Executor for Actions {
    fn changed(&self, b: &mut B, me: Part, e: Change<'_>) {
        if e.dummy
            || e.value.is_some()
            || self.tile != e.tile.is_some()
            || (!self.tile && self.options.is_some() != e.target.is_some())
            || ((self.tile || !self.names.is_empty()) && !self.names.iter().any(|k| k == e.name))
        {
            return;
        }
        let system = b.environment(me.uid).unwrap();
        let board = system.board.clone();
        let filter = self
            .options
            .as_ref()
            .map(|o| TargetOptions::bind_from(o.clone(), b, system.def.side, ObjectPtr::NULL));
        let run = |b: &mut B, target: Option<Id>| {
            if let Some(id) = target {
                if !filter.as_ref().is_some_and(|f| f.verify(b, id)) {
                    return;
                }
            }
            b.boards.get_mut(&board).assign(&self.pairs);
            let target = target.map(|id| ObjectPtr::new(b, id));
            let source = e.source.map(|id| ObjectPtr::new(b, id));
            b.within(
                |layer| {
                    layer.tile = e.tile;
                    layer.target = target;
                    layer.source = source;
                },
                |b| {
                    let mut snap = b.snapshot();
                    b.run_actions(&self.list, Some(&board), FROM_ENVIRONMENT, &mut snap);
                },
            );
        };
        if let (Some(g), Some(_)) = (e.tile, &filter) {
            for id in b.units_on(g) {
                run(b, Some(id));
            }
        } else {
            run(b, e.target);
        }
    }
}
struct BuffTiles {
    options: Arc<OptionsData>,
    buffs: Arc<[Arc<BuffData>]>,
    attach: String,
    detach: String,
    interval: i32,
}
pub(crate) fn buff_tiles(o: &mut Object<'_>, l: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    let options = options(o, "_targetOptions")?;
    let mut requests = vec![];
    o.each("_buffs", &mut |f| {
        requests.push(buff::component_request(f)?);
        Ok(())
    })?;
    let user = User {
        log: o.field.log,
        file: o.field.file,
        path: &o.field.path,
    };
    let buffs = l
        .effects
        .compile(l.data, l.p, user, l.bb, &requests, o)?
        .into();
    o.ignore(Unused::Battle, &["_effectOnTile"]);
    Ok(Arc::new(BuffTiles {
        options,
        buffs,
        attach: o.string("_attachStatus")?.into(),
        detach: o.string("_detachStatus")?.into(),
        interval: o.int("_tickInterval")?,
    }))
}
#[derive(Clone)]
struct TileTargets {
    tile: Grid,
    listener: Arc<Attach>,
    // 28023C8 walks even rejected targets; 28036F8 frees a slot only on exit.
    given: Dictionary<ObjectPtr, Option<Vec<BuffId>>>,
}
#[derive(Clone, Default)]
struct Tiles {
    rows: Vec<TileTargets>,
    interval: i32,
    left: i32,
}
struct Attach {
    me: Part,
    options: TargetOptions,
    buffs: Arc<[Arc<BuffData>]>,
}
impl TileHandler for Attach {
    fn changed(&self, b: &mut B, g: Grid, id: Id, entered: bool) {
        if entered {
            self.crossing(b, g, id, true);
        }
    }
    fn crossing(&self, b: &mut B, _: Grid, id: Id, entered: bool) {
        let ptr = ObjectPtr::new(b, id);
        let Some(row) = self.row(b) else { return };
        if entered {
            row.given.ensure(ptr);
        }
        // Both OnEntityEnter and OnLocatedCharacterUpdate revoke before verifying (28035AC, 2802D14).
        self.remove(b, ptr);
        if entered {
            if self.row(b).is_some() && self.options.verify(b, id) {
                self.add(b, id);
            }
        } else if let Some(row) = self.row(b) {
            row.given.remove(&ptr);
        }
    }
}
impl Attach {
    fn row<'a>(&self, b: &'a mut B) -> Option<&'a mut TileTargets> {
        b.environment(self.me.uid)?;
        b.env_state(self.me)
            .get_mut::<Tiles>()
            .rows
            .iter_mut()
            .find(|r| std::ptr::eq(self, r.listener.as_ref()))
    }
    fn remove(&self, b: &mut B, ptr: ObjectPtr) {
        let old = self
            .row(b)
            .and_then(|r| r.given.get_mut(&ptr))
            .and_then(Option::take);
        for own in old.into_iter().flatten() {
            b.remove_buff(own);
        }
    }
    fn add(&self, b: &mut B, id: Id) {
        let ptr = ObjectPtr::new(b, id);
        let board = b.environment(self.me.uid).unwrap().board.clone();
        let mut ids = vec![];
        for buff in self.buffs.iter() {
            let bb = b.boards.insert(b.board(Some(&board)).clone());
            if let Some(own) = b.new_buff_from_boards(id, None, buff, &bb, None, None) {
                ids.push(own);
            }
        }
        if let Some(value) = self.row(b).and_then(|r| r.given.get_mut(&ptr)) {
            *value = Some(ids);
        }
    }
}
impl BuffTiles {
    fn detach(b: &mut B, me: Part, g: Grid) {
        let rows = &mut b.env_state(me).get_mut::<Tiles>().rows;
        if let Some(i) = rows.iter().position(|r| r.tile == g) {
            let mut row = rows.remove(i);
            let listener: Handler = row.listener;
            b.tile_handler(g, &listener, false);
            // SetEnabled(false) walks GetEntities_DISPOSE, not the tick dictionary (2803818).
            for id in b.units_on(g) {
                if let Some(Some(ids)) = row.given.remove(&ObjectPtr::new(b, id)) {
                    for own in ids {
                        b.remove_buff(own);
                    }
                }
            }
        }
    }
}
impl Component for BuffTiles {
    fn init(&self, b: &mut B, me: Part) {
        let interval = b
            .board(Some(&b.environment(me.uid).unwrap().board))
            .int("interval")
            .unwrap_or(self.interval);
        b.env_state(me).add(Tiles {
            interval,
            ..Default::default()
        });
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        let t = b.env_state(me).get_mut::<Tiles>();
        if t.interval < 1 || t.rows.is_empty() {
            return;
        }
        t.left += 1;
        if t.left < t.interval {
            return;
        }
        t.left = 0;
        // m_tileWithListeners is a ListDict; each listener has its own live Dictionary.
        let changed = |b: &mut B| b.refuse_enumeration("TargetOnTileListener.OnTick", me.uid);
        for i in 0..t.rows.len() {
            let Some(mut row) = b.env_state(me).get::<Tiles>().rows.get(i) else {
                return changed(b);
            };
            let h = row.listener.clone();
            let mut next = row.given.enumerator();
            while let Some(entry) = next(&row.given) {
                let Ok((p, old)) = entry else {
                    return changed(b);
                };
                if let Some(id) = p.lock(b) {
                    // OnTick (2802428–24BC) acts only on a change of eligibility.
                    match (h.options.verify(b, id), old.is_some()) {
                        (true, false) => h.add(b, id),
                        (false, true) => h.remove(b, p),
                        _ => {}
                    }
                }
                // Disabling or recycling the listener clears its map (28039DC).
                if b.environment(me.uid).is_none() {
                    return changed(b);
                }
                let rows = &b.env_state(me).get::<Tiles>().rows;
                let Some(same) = rows.get(i).filter(|r| Arc::ptr_eq(&r.listener, &h)) else {
                    return changed(b);
                };
                row = same;
            }
        }
    }
    fn destroy(&self, b: &mut B, me: Part) {
        for row in b.env_state(me).get::<Tiles>().rows.clone() {
            Self::detach(b, me, row.tile);
        }
    }
}
impl Executor for BuffTiles {
    fn changed(&self, b: &mut B, me: Part, e: Change<'_>) {
        let Some(g) = e.tile else { return };
        if e.name == self.detach {
            Self::detach(b, me, g);
            return;
        }
        if e.name != self.attach
            || b.env_state(me)
                .get::<Tiles>()
                .rows
                .iter()
                .any(|r| r.tile == g)
        {
            return;
        }
        let options = TargetOptions::bind_from(
            self.options.clone(),
            b,
            b.environment(me.uid).unwrap().def.side,
            ObjectPtr::NULL,
        );
        let h = Arc::new(Attach {
            me,
            options,
            buffs: self.buffs.clone(),
        });
        b.env_state(me).get_mut::<Tiles>().rows.push(TileTargets {
            tile: g,
            listener: h.clone(),
            given: Dictionary::default(),
        });
        let h: Handler = h;
        b.tile_handler(g, &h, true);
        for id in b.units_on(g) {
            h.crossing(b, g, id, true);
        }
    }
}
