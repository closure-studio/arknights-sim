use super::{ActionRef, B, EnemyItem, I, Sid, Snapshot};
use crate::engine::{Blackboard, Enemy, ObjectPtr, RangeOptions, heap::Handle};
use crate::entity::{BlockManager, TalentInstance};
use crate::stage::route::RouteRef;
use crate::trace::Event;
use std::sync::Arc;

/// The fields written before Init. Membership in either list is deliberately not one of them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Options {
    pub always_killed: bool,
    pub dont_count: bool,
    pub disable_born_tween_color: bool,
    pub serial: u32,
    pub summon: bool,
    pub hidden_group: Option<Arc<str>>,
    pub extra_meta: Option<Handle<Blackboard>>,
    pub action: Option<ActionRef>,
    pub source_scheduler: Option<Sid>,
    pub valid_count: Option<i32>,
}

impl B {
    /// _CreateEnemyItem 2A2DCA0. A factory allocation without Enemy.Init, so no route, foot or random draws.
    pub(super) fn build_enemy_table(&mut self, s: Sid) {
        let mut items = Vec::new();
        for template in 0..self.stage().enemies.0.len() {
            let entry = self.stage().enemies.0[template].clone();
            let spec = self.game().unwrap().run.enemies[template].clone();
            items.push(self.enemy_item(template, entry, spec));
        }
        self.scheduler_mut(s).enemies = items;
    }
    pub(super) fn enemy_item(
        &mut self,
        template: usize,
        mut entry: crate::stage::enemy::EnemyEntry,
        spec: crate::stage::squad::EnemySpec,
    ) -> EnemyItem {
        let mode = self.mode.clone();
        let key = entry.prefab_key.clone();
        let mut delay = 0.;
        let mut valid_count = Some(1);
        if let Some(id) = mode.allocate_enemy(self, &key) {
            let kept = self
                .running_game()
                .pooled
                .entry(key.clone())
                .or_default()
                .pop()
                .unwrap_or_default();
            entry.data = Arc::new((*entry.data).clone());
            mode.rune_enemy(self, id, &mut entry);
            mode.preprocess_enemy(self, id, &mut entry);
            let tile = mode.temporary_tile(
                self,
                id,
                kept.last
                    .map(|(_, p)| crate::stage::GridPosition::from_vector_position(p.0, p.1)),
            );
            let starts = tile.is_some_and(|p| self.on_map(p) && self.tile(p).starts);
            delay = entry.prefab.birth_delay(starts);
            self.recycle(id);
            self.running_game().pooled.get_mut(&key).unwrap().push(kept);
            let stage = self.stage();
            if let Some(book) = stage.handbooks.get(&entry.data.parameters.prefab_key) {
                valid_count = book.valid_count(stage.stage_id());
            }
        } else {
            eprintln!("Cannot allocate temporary enemy {key}");
        }
        EnemyItem {
            template,
            spec: Arc::new(spec),
            entry,
            delay,
            valid_count,
        }
    }
    pub(crate) fn next_serial(&mut self, s: Sid) -> u32 {
        let n = &mut self.scheduler_mut(s).serial;
        *n = n.wrapping_add(1);
        *n
    }
    pub(crate) fn action_route(&self, a: &ActionRef) -> Option<RouteRef> {
        let a = self.action_data(a);
        let routes = &self.stage().routes;
        let table = if a.use_extra_route {
            &routes.extra
        } else {
            &routes.level
        };
        table.get(a.route_index as usize)?.clone()
    }
    /// _DoSpawn 2A3C8AC: cache the wave decision, but NOT managed, exclusion or virtual alive.
    pub(crate) fn spawn_action(&mut self, s: Sid, a: &ActionRef) -> Option<I> {
        let serial = self.next_serial(s);
        let row = self.action_data(a);
        let key = row.key.clone()?;
        let extra = row.use_extra_route;
        let wave = !row.dont_block_wave && (!extra || row.force_block_wave_in_branch);
        let summon = extra && row.extra_meta.is_none();
        let harmless = row.unharmful_and_killed;
        let options = Options {
            serial,
            always_killed: harmless && !extra,
            summon,
            dont_count: summon || self.scheduler(s).excluded(row),
            action: Some(a.clone()),
            extra_meta: row.extra_meta.clone(),
            hidden_group: row.hidden_group.clone(),
            ..Options::default()
        };
        let index = row.route_index as usize;
        let route = self.action_route(a);
        let id = self.spawn_enemy(s, &key, route, harmless, options)?;
        let row = self.action_data(a);
        if row.managed_by_scheduler && !self.scheduler(s).excluded(row) && self.alive(id) {
            self.list_enemy(s, id, wave);
        }
        if self.trace().is_some() {
            let e = self.enemy(id);
            let (x, y) = e.map_position();
            self.record(Event::Spawn {
                uid: self.instance_uid(id),
                prefab_key: e.prefab_key().into(),
                route_index: index,
                position: (x.to_bits(), y.to_bits()),
                counts: self.game().unwrap().counts(),
            });
        }
        Some(id)
    }
    pub(crate) fn list_enemy(&mut self, s: Sid, id: I, wave: bool) {
        let sc = self.scheduler_mut(s);
        if wave {
            sc.wave_enemies.push(id);
        }
        sc.final_enemies.push(id);
    }

    /// SpawnEnemy 2A34A18. Only the internal summon gate is a quiet failure.
    pub(crate) fn spawn_enemy(
        &mut self,
        s: Sid,
        key: &str,
        route: Option<RouteRef>,
        harmless: bool,
        mut options: Options,
    ) -> Option<I> {
        if options.summon && !self.scheduler(s).allow_summon {
            return None;
        }
        let mode = self.mode.clone();
        let Some((item, route)) = self.scheduler(s).enemy(key).cloned().zip(route) else {
            self.spawn_error(key);
            return None;
        };
        let snapshot = self.scheduler(s).snapshot;
        let prefab_key = item.entry.prefab_key.clone();
        let Some(id) = mode.allocate_enemy(self, &prefab_key) else {
            self.spawn_error(key);
            return None;
        };
        let spec = &item.spec;
        let (class, combat) = (spec.class.clone(), spec.combat.clone());
        let (panel, side, sp) = (spec.panel, spec.side, spec.sp);
        let talents = spec
            .talents
            .iter()
            .cloned()
            .map(TalentInstance::new)
            .collect();
        // SB11: the scheduler runs before the pool in a frame.
        let pooled = self
            .running_game()
            .pooled
            .entry(prefab_key)
            .or_default()
            .pop();
        let reused = pooled.is_some();
        let mut unit = self.new_unit(id, class, panel, side, combat, pooled.unwrap_or_default());
        unit.talents = talents;
        if let Some(sp) = &sp {
            unit.start_sp(sp);
        }
        let game = self.running_game();
        let (mut enemy, offset) = Enemy::spawn(
            &game.stage,
            &item.spec,
            &item.entry,
            &route,
            &mut game.map_random,
            reused,
            unit,
        );
        options.valid_count = item.valid_count;
        enemy.snapshot = Snapshot {
            action_start: 0.,
            ..snapshot
        };
        enemy.options = options;
        enemy.unharmful = harmless;
        if harmless {
            Arc::make_mut(&mut enemy.data).life_reduction = 0;
        }
        enemy.unit.block = BlockManager::new(enemy.prefab.blocks, enemy.motion(), false);
        let foot = enemy.foot_offset();
        let locate = enemy.prefab.locate.clone();
        self.place_enemy(id, enemy);
        if let Some(locate) = locate {
            let range = self.make_range(locate, ObjectPtr::new(self, id));
            self.reset_range(
                &range,
                &RangeOptions {
                    id: None,
                    radius: -1.,
                },
                &Default::default(),
            );
            self.enemy_mut(id).locate = Some(range);
        }
        self.init(id, false, None);
        self.record(Event::Foot {
            uid: self.instance_uid(id),
            offset: (foot.0.to_bits(), foot.1.to_bits()),
        });
        self.start_route(id, route, offset);
        self.init_current_tile(id);
        let motion = item.entry.data.motion;
        if self.enemy(id).path != motion {
            self.change_path(id, motion);
        }
        self.born(id, B::bear_unit);
        Some(id)
    }
    pub(crate) fn spawn_error(&mut self, key: &str) {
        // 26D8940: the alert requests an exit, not a synchronous loss.
        self.running_game().driver.critical = Some(key.into());
        self.mode.clone().critical_alert(self, key);
    }
}
