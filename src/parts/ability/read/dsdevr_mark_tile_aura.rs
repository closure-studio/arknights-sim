//! DsdevrMarkTileAuraAbility keeps its selected tiles across births, not just the latest search.
use super::{Class, Data, Row, passive::Passive};
use crate::engine::ability::AbilityClass;
use crate::engine::scheduler::summon::{RouteSpawn, RuntimeSpawn};
use crate::engine::{
    BattleController as B, BattleEvent, CoroutineId, Fp, InstanceId, Listener, Routine, Step,
    wait_for_fixed_seconds_fp,
};
use crate::entity::{AbilityRef, Assignment, States};
use crate::parts::effect::{Effect, Index};
use crate::read::Result;
use crate::sort::legacy_sort;
use crate::stage::{GridPosition as Grid, map::MotionMode};
use std::sync::Arc;

#[derive(Clone, Debug)]
struct Mark {
    max: i32,
    effect: Option<(Arc<Index>, String)>,
    enemy: Option<Arc<str>>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    let max = r.whole("_maxTarget")?;
    r.check(
        max >= 0,
        "_maxTarget",
        Data("require a nonnegative tile limit"),
    );
    let effect = match r.word("_tileEffect")? {
        Some(key) => Some((r.unit_effect("_tileEffect", &key)?, key)),
        None => None,
    };
    Ok(Arc::new(Mark {
        max,
        effect,
        enemy: r.word("_markEnemyKey")?.map(Into::into),
    }))
}

#[derive(Clone)]
struct Tile {
    at: Grid,
    enemies: Vec<InstanceId>,
    created: Fp,
    effect: Option<Effect>,
}
#[derive(Clone)]
struct Marks {
    max: usize,
    listener: Option<Listener>,
    refresh: CoroutineId,
    tiles: Vec<Tile>,
}
fn marks<'a>(b: &'a mut B, a: &AbilityRef) -> &'a mut Marks {
    b.ability_mut(a).own.get_mut()
}

impl AbilityClass for Mark {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Marks {
            max: 0,
            listener: None,
            refresh: CoroutineId::NULL,
            tiles: Vec::new(),
        });
    }
    // 3084748 reads the projected board once, not again on each birth.
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        Passive.set_data(b, a, id, data);
        let max = b.board(Some(&b.ability(a).board)).int("max_target");
        marks(b, a).max = max.unwrap_or(self.max).max(0) as usize;
    }
    // 3084854 / 3085178: a new birth replaces the pending fixed-step refresh.
    fn attach(&self, b: &mut B, a: &AbilityRef, id: InstanceId, dummy: bool) {
        Passive.attach(b, a, id, dummy);
        let (me, mark) = (a.clone(), self.clone());
        let cb: Listener = Arc::new(move |b, _| {
            let old = marks(b, &me).refresh;
            b.stop_battle_coroutine(old);
            let (a, mark) = (me.clone(), mark.clone());
            let host = b.ability(&a).host;
            let run = b.invoke_next_fixed_frame(Some(host), move |b| mark.refresh(b, &a));
            marks(b, &me).refresh = run;
        });
        b.events.listen(BattleEvent::UnitBorn, false, &cb);
        marks(b, a).listener = Some(cb);
    }
    // 3084990 / 3084AC4 / 3084D5C: schedule in ranked order, then release private effects.
    fn detach(&self, b: &mut B, a: &AbilityRef) {
        Passive.detach(b, a);
        let tiles = std::mem::take(&mut marks(b, a).tiles);
        if let Some(key) = &self.enemy {
            let mut delay = Fp::default();
            for tile in &tiles {
                let routine = spawn(a.clone(), key.clone(), tile.at, delay);
                b.start_battle_coroutine(Some(b.ability(a).host), routine);
                delay = delay + Fp::from_float(0.1); // 30859BC
            }
        }
        drop(tiles);
        if let Some(cb) = marks(b, a).listener.take() {
            b.events.forget(BattleEvent::UnitBorn, &cb);
        }
    }
}

impl Mark {
    /// 3085CAC / 3085C00: same root tile, distinct enemy objects, first observation time.
    fn refresh(&self, b: &mut B, a: &AbilityRef) {
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        let owner = b.ability_owner(a);
        let center = b.grid(owner);
        let created = b.fixed_play_time();
        let mut tiles = std::mem::take(&mut marks(b, a).tiles);
        for id in b.find_targets(&selector).unwrap_or_default() {
            if !b.is_enemy(id) {
                continue;
            }
            let Some(at) = b.root_tile(id) else { continue };
            if let Some(tile) = tiles.iter_mut().find(|t| t.at == at) {
                if !tile.enemies.contains(&id) {
                    tile.enemies.push(id);
                }
            } else {
                tiles.push(Tile {
                    at,
                    enemies: vec![id],
                    created,
                    effect: None,
                });
            }
        }
        // 3085394 / 3085620: equal keys must have the legacy sort's tie order.
        let order = |t: &Tile| {
            let distance = t.at.row.abs_diff(center.row) + t.at.col.abs_diff(center.col);
            (std::cmp::Reverse(t.enemies.len()), distance, t.created)
        };
        legacy_sort(&mut tiles, |l, r| order(l).cmp(&order(r)));
        tiles.truncate(marks(b, a).max);
        // 3084F94 / 3084F20: the effect belongs to this bundle, not the shared tile table.
        if let Some((index, key)) = &self.effect {
            for tile in &mut tiles {
                if tile.effect.is_none() {
                    tile.effect = index.create(b, key, Some(owner), None, true);
                }
            }
        }
        marks(b, a).tiles = tiles;
    }
}

/// 3086624 / 26F9488: even the first tile yields the FP wait before resolving the host.
fn spawn(a: AbilityRef, key: Arc<str>, at: Grid, delay: Fp) -> Routine {
    let mut first = true;
    Routine::new(move |b| {
        if std::mem::take(&mut first) {
            return Step::Child(wait_for_fixed_seconds_fp(delay));
        }
        let request = RuntimeSpawn {
            host: b.ability(&a).owner.lock(b).filter(|&id| b.is_enemy(id)),
            start: at,
            end: at,
            mode: MotionMode::Walk,
            wait: 9999., // 30859C8
            offset: 0.,
            avoid_highland: false,
            custom: None,
            grant: None,
            spawn: RouteSpawn {
                harmless: true,
                summon: true,
                ..Default::default()
            },
        };
        b.spawn_runtime(b.current_sid(), &key, request);
        Step::Done
    })
}
