//! Act41SideManager (283EF08) and EnvRegisterViewHitRange (280699C).
use super::*;
use crate::engine::{By, HitRangeProvider, Listener, OptionsData, TargetOptions};
use crate::parts::target::selector::has_tag;
use std::sync::OnceLock;

#[cfg(test)]
mod tests;

struct Sight {
    enter: String,
    leave: String,
    interval: i32,
    targets: Arc<OptionsData>,
    exclude: Vec<String>,
}
#[derive(Clone, Default)]
struct Seen {
    units: Vec<ObjectPtr>,
    tiles: Vec<Grid>,
    interval: u32,
    last: u32,
}

pub(crate) fn sight(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Sight {
        enter: o.string("_inSight")?.into(),
        leave: o.string("_outOfSight")?.into(),
        interval: o.int("_tickFrameCnt")?,
        targets: actions::options(o, "_targetOptions")?,
        exclude: o.words("_specialAllowedTag")?,
    }))
}
impl Manager for Sight {}
impl Component for Sight {
    fn init(&self, b: &mut B, me: Part) {
        let system = b.environment(me.uid).unwrap();
        let options =
            TargetOptions::bind_from(self.targets.clone(), b, system.def.side, ObjectPtr::NULL);
        let interval = b
            .board(Some(&system.board))
            .int("times")
            .unwrap_or(self.interval);
        b.env_state(me).add(Seen {
            interval: interval as u32,
            ..Seen::default()
        });
        let exclude = self.exclude.clone();
        let born: Listener = Arc::new(move |b, (target, _)| {
            let Some(id) = target.filter(|&id| b.is_character(id)) else {
                return;
            };
            if exclude.iter().any(|tag| has_tag(b, id, tag)) || !options.verify(b, id) {
                return;
            }
            let ptr = ObjectPtr::new(b, id);
            let units = &mut b.env_state(me).get_mut::<Seen>().units;
            if !units.contains(&ptr) {
                units.push(ptr);
            }
        });
        let gone: Listener = Arc::new(move |b, (target, _)| {
            if let Some(id) = target {
                let ptr = ObjectPtr::new(b, id);
                b.env_state(me)
                    .get_mut::<Seen>()
                    .units
                    .retain(|p| *p != ptr);
            }
        });
        b.env_listen(me.uid, BattleEvent::UnitBorn, born.clone());
        b.env_listen(me.uid, BattleEvent::RallypointReborn, born);
        b.env_listen(me.uid, BattleEvent::RallypointDead, gone.clone());
        b.env_listen(me.uid, BattleEvent::UnitFinish, gone);
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        let frame = b.fixed_frame_cnt();
        let state = b.env_state(me).get_mut::<Seen>();
        if state.last.wrapping_add(state.interval) > frame {
            return;
        }
        state.last = frame;
        // 283EBA4 / 283F7B4: dirty from birth until finish; range and mode changes only re-add it.
        let mut next = Vec::new();
        for ptr in state.units.clone() {
            let Some(id) = ptr.lock(b) else { continue };
            let u = b.unit(id);
            if u.combat.modes.get(u.mode).and_then(|m| m.display).is_none()
                && b.mode_selector(id).is_none()
            {
                continue;
            }
            for &at in b.attack_range_tiles(id, false).iter() {
                if !next.contains(&at) && b.chooses_tile(id, at) {
                    next.push(at);
                }
            }
        }
        let old = &mut b.env_state(me).get_mut::<Seen>().tiles;
        if old.len() == next.len() && old.iter().all(|at| next.contains(at)) {
            return;
        }
        // 283F0D8 before 283F160, each in first-insertion order.
        let old = std::mem::take(old);
        for (from, to, name) in [(&old, &next, &self.leave), (&next, &old, &self.enter)] {
            for &at in from.iter().filter(|at| !to.contains(at)) {
                b.change_env(
                    me.uid,
                    Change {
                        name,
                        tile: Some(at),
                        ..Default::default()
                    },
                );
            }
        }
        if b.environment(me.uid).is_some() {
            b.env_state(me).get_mut::<Seen>().tiles = next;
        }
    }
}

const PROVIDER: &str = "VIEW_HIT_RANGE_PROVIDER"; // 2806BA8
struct Register {
    enter: String,
    leave: String,
    sources: Arc<OptionsData>,
    radius: Fp,
    tags: Vec<String>,
    buffs: Vec<String>,
}
#[derive(Debug)]
struct View {
    sources: TargetOptions,
    radius: Fp,
    tags: Vec<String>,
    buffs: Vec<String>,
}

pub(crate) fn register(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    Ok(Arc::new(Register {
        enter: o.string("_statusView")?.into(),
        leave: o.string("_statusNotView")?.into(),
        sources: actions::options(o, "_selectedSourceOptions")?,
        radius: Fp::from_float(o.float("_tileViewRadius")?),
        tags: o.words("_specialAllowedTag")?,
        buffs: o.words("_specialUnviewedBuffKey")?,
    }))
}
impl Component for Register {
    // 2806DB4: predefines register before PostInit fills the same provider (280670C).
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(Arc::new(OnceLock::<View>::new()));
    }
    fn post_init(&self, b: &mut B, me: Part) {
        let side = b.environment(me.uid).unwrap().def.side;
        let provider = b.env_state(me).get::<Arc<OnceLock<View>>>().clone();
        provider.get_or_init(|| View {
            sources: TargetOptions::bind_from(self.sources.clone(), b, side, ObjectPtr::NULL),
            radius: self.radius,
            tags: self.tags.clone(),
            buffs: self.buffs.clone(),
        });
    }
}
impl Executor for Register {
    fn changed(&self, b: &mut B, me: Part, event: Change<'_>) {
        let Some(id) = event.target else { return };
        if event.name == self.enter {
            let view = b.env_state(me).get::<Arc<OnceLock<View>>>().clone();
            b.limit_hits(id, PROVIDER.into(), view);
        } else if event.name == self.leave {
            b.unit_mut(id)
                .hit_ranges
                .retain(|(key, _)| key.as_ref() != PROVIDER);
        }
    }
}
impl HitRangeProvider for OnceLock<View> {
    fn reaches(&self, b: &B, id: Id, source: Option<Id>, _: Grid) -> bool {
        self.get()
            .zip(source)
            .is_none_or(|(view, from)| view.visible(b, from, b.root_tile(id)))
    }
    fn chooses(&self, b: &B, source: Id, at: Grid) -> bool {
        self.get()
            .is_none_or(|view| view.visible(b, source, Some(at)))
    }
}
impl View {
    // 2806F58: test the source, not the unit holding the provider.
    fn visible(&self, b: &B, source: Id, at: Option<Grid>) -> bool {
        if !self.sources.verify(b, source) {
            return true;
        }
        if self.tags.iter().any(|tag| has_tag(b, source, tag))
            || self
                .buffs
                .iter()
                .any(|key| b.enabled_buffs(source, key, By::Anyone).next().is_some())
        {
            return false;
        }
        let Some(at) = at else { return true };
        let [x, y, _] = b.root_position(source);
        let end = (Fp::from_float(x), Fp::from_float(y));
        if grid(end) == at {
            return true;
        }
        let blocked = |g| {
            g != at
                && b.on_map(g)
                && b.units_on(g).into_iter().any(|id| {
                    has_tag(b, id, "HIT_RANGE_BLOCK_CHARACTER_VIEW") // 2807A60
                })
        };
        clear(
            (Fp::from(at.col), Fp::from(at.row)),
            self.radius,
            end,
            blocked,
        )
    }
}

type Point = (Fp, Fp);
fn grid(p: Point) -> Grid {
    Grid::from_vector_position(p.0.as_float(), p.1.as_float())
}
// FP.Sqrt 99EECB8 rounds the Q32.32 root to nearest.
fn sqrt(x: Fp) -> Fp {
    let n = (x.raw_value() as u128) << 32;
    let root = n.isqrt();
    Fp::from_raw((root + u128::from(n - root * root > root)) as i64)
}
fn length((x, y): Point) -> Fp {
    sqrt(x * x + y * y)
}
// 28073C4: two offset starts and the tile centre, all towards the source.
fn clear(center: Point, radius: Fp, end: Point, blocked: impl Fn(Grid) -> bool) -> bool {
    let delta = (end.0 - center.0, end.1 - center.1);
    let distance = length(delta);
    let square = radius * radius;
    let projection = square / distance;
    let remaining = square - projection * projection;
    if remaining.at_most(Fp::default()) {
        return false;
    }
    let mid = (
        center.0 + delta.0 * projection,
        center.1 + delta.1 * projection,
    );
    let inv = Fp::from(1) / distance;
    let height = sqrt(remaining);
    let offset = (-delta.1 * inv * height, delta.0 * inv * height);
    let mut visited = Vec::new();
    for start in [
        (mid.0 + offset.0, mid.1 + offset.1),
        (mid.0 - offset.0, mid.1 - offset.1),
        center,
    ] {
        let delta = (end.0 - start.0, end.1 - start.1);
        let distance = length(delta);
        let inv = Fp::from(1) / distance;
        let step = (delta.0 * inv, delta.1 * inv);
        // 2807F7C / 2808038 / 28080C0: inclusive half steps, first visit only.
        let mut t = Fp::default();
        while t <= distance {
            let at = grid((start.0 + step.0 * t, start.1 + step.1 * t));
            if !visited.contains(&at) {
                if blocked(at) {
                    return false;
                }
                visited.push(at);
            }
            t = t + Fp::from_float(0.5);
        }
    }
    true
}
