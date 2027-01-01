use super::*;
use crate::engine::{
    CardRef, CoroutineId, FIXED_DELTA_TIME_FP, Modifier, Reason, Routine, Spawn, SpawnResult, Step,
};
use crate::engine::{
    action::{ALL, ActionNode, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::card::{CardBuff, Lifetime};
use crate::parts::node::{Site, target};
use crate::parts::target::sort;
use crate::stage::map::{FOUR, TileMap};

#[derive(Debug)]
struct Force {
    target: ActionTargetType,
    row: String,
    col: String,
    key: String,
    value: i32,
    minus: bool,
    up: bool,
    old: bool,
}
pub(in crate::parts) fn force(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Force {
        target: target(o, "_targetType")?,
        row: o.string("_tileKeyRow")?.into(),
        col: o.string("_tileKeyCol")?.into(),
        key: o.string("_forceKey")?.into(),
        value: o.int("_force")?,
        minus: o.bool("_isMinus")?,
        up: o.bool("_isUpForce")?,
        old: o.bool("_updateOldTileVal")?,
    }))
}
impl ActionNode for Force {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        let bb = b.board(board);
        let from_board = || {
            if self.col.is_empty() || self.row.is_empty() {
                return None;
            }
            let (col, row) = (bb.int(&self.col)?, bb.int(&self.row)?);
            (col >= 0 && row >= 0).then_some(Grid { row, col })
        };
        let Some(at) = from_board().or_else(|| b.root_tile(id)) else {
            return false;
        };
        if !b.map().contains(at) {
            return false;
        }
        let n = bb.int(&self.key).unwrap_or(self.value);
        let n = if self.minus { n.wrapping_neg() } else { n };
        let old = (self.old && b.is_enemy(id))
            .then(|| b.enemy(id).old_tile)
            .flatten();
        let card = b.card_of(id);
        let Some(areas) = b.find_manager_mut::<Areas>() else {
            return false;
        };
        areas.add(at, self.up, n, card);
        if let Some(old) = old {
            areas.add(old, self.up, n.wrapping_neg(), None);
        }
        true
    }
}

#[derive(Clone, Default)]
struct Areas(Vec<Area>);
#[derive(Clone, Default)]
struct Area {
    tiles: Vec<Grid>,
    height: f32,
    up: i32,
    down: i32,
    floating: bool,
    routine: Option<CoroutineId>,
    cached: Vec<Build>,
}
#[derive(Clone, Copy)]
struct Build {
    card: CardRef,
    at: Grid,
    dir: u8,
    hp: Fp,
    sp: Fp,
}
// _PrepareBuild 289F290.
const HIDE: &str = "act47side_hide_hand_rebuild";
impl Build {
    fn capture(b: &B, at: Grid) -> Option<(Id, Self)> {
        let id = b.bottom(at)?;
        if !b.alive(id) || b.profession(id) & !0x27f != 0 {
            return None;
        }
        Some((
            id,
            Self {
                card: b.card_of(id)?,
                at: b.grid(id),
                dir: b.unit(id).direction,
                hp: sort::hp_ratio(b, id),
                sp: b.sp_ratio(id),
            },
        ))
    }
    fn withdraw(self, b: &mut B, id: Id, me: Part) {
        let key = b.environment(me.uid).unwrap().def.key.clone();
        let mut board = Blackboard::default();
        // 27990BC: ratio 1, do not advance the redeploy cost counter.
        board.put("not_add_respawn_cost_cnt", BlackboardValue::Number(1.));
        b.add_card_buff(
            self.card,
            CardBuff {
                checker: None,
                stack_key: key.clone(),
                key,
                life: Lifetime::Next,
                board,
                owner: ObjectPtr::NULL,
                uid: None,
                advance: 0,
                source: None,
                ratio: true,
            },
        );
        b.finish_me(id, Reason::MoveLikeRespawnExternal);
        b.card_mut(self.card).reasons.insert(HIDE.into());
        b.notify_deck(self.card.side);
    }
    fn rebuild(self, b: &mut B) {
        b.card_mut(self.card).reasons.remove(HIDE);
        if let SpawnResult::Succeeded(Some(id)) = b.spawn_card(
            self.card,
            self.at,
            self.dir,
            Spawn {
                free: true,
                ..Default::default()
            },
        ) {
            let ptr = ObjectPtr::new(b, id);
            let unit = b.unit(id);
            let hp = self.hp * unit.max_hp() - unit.hp;
            let sp = self.sp * Fp::from(unit.sp.max) - unit.sp.value();
            // _UpdateBuildModifier 289FC64 computes both differences before applying either.
            for mut change in [Modifier::hp(hp, ptr), Modifier::sp(sp, None, ptr)] {
                change.source = None;
                change.flags |= Modifier::SKIP_MODIFIER_EVENT;
                b.apply_modifier(id, &mut change, false);
            }
        }
        b.notify_deck(self.card.side);
    }
}
impl Areas {
    fn add(&mut self, at: Grid, up: bool, n: i32, card: Option<CardRef>) {
        if let Some(a) = self.0.iter_mut().find(|a| a.tiles.contains(&at)) {
            if card.is_some_and(|c| a.cached.iter().any(|build| build.card == c)) {
                return;
            }
            let sum = if up { &mut a.up } else { &mut a.down };
            *sum = sum.wrapping_add(n);
        }
    }
    // 2C00EE8 / 2C011C0: column-major seeds, depth first in GRID_FOUR_WAYS order.
    fn regions(map: &TileMap, keys: &[String]) -> Self {
        let mut areas = Self::default();
        let mut seen = vec![false; map.width * map.height];
        let mut stack = Vec::new();
        for col in 0..map.width as i32 {
            for row in 0..map.height as i32 {
                let mut tiles = Vec::new();
                stack.push(Grid { row, col });
                while let Some(at) = stack.pop() {
                    if !map.contains(at)
                        || std::mem::replace(
                            &mut seen[at.row as usize * map.width + at.col as usize],
                            true,
                        )
                        || !keys.iter().any(|key| key == map.tile(at).key.as_ref())
                    {
                        continue;
                    }
                    tiles.push(at);
                    stack.extend(FOUR.iter().rev().map(|(r, c)| Grid {
                        row: at.row + r,
                        col: at.col + c,
                    }));
                }
                if !tiles.is_empty() {
                    areas.0.push(Area {
                        tiles,
                        ..Default::default()
                    });
                }
            }
        }
        areas
    }
}
struct Balloons {
    keys: Vec<String>,
    height: f32,
    twist: f32,
    time: f32,
    protect: f32,
    key: String,
    append: String,
    remove: String,
}
pub(in crate::parts) fn manager(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    o.ignore(
        Unused::Battle,
        &[
            "_markAsInBalloonAreaStatus",
            "_tileCenterFloatStatus",
            "_tileCenterDropStatus",
            "_logFormat",
            "_dropOutStatus",
            "_dropOutAllStatus",
        ],
    );
    o.ignore(Unused::Native, &["_floatEase"]);
    Ok(Arc::new(Balloons {
        keys: o.words("_balloonTileKeys")?,
        height: o.float("_floatingHeight")?,
        twist: o.float("_floatTwest")?,
        time: o.float("_floatTime")?,
        protect: o.float("_floatAllowDropProtectionTime")?,
        key: o.string("_tileFloatHeightKey")?.into(),
        append: o.string("_appendStatus")?.into(),
        remove: o.string("_removeStatus")?.into(),
    }))
}
impl Manager for Balloons {}
impl Component for Balloons {
    fn init(&self, b: &mut B, me: Part) {
        let keys = self.keys.clone();
        let (height, twist) = (self.height, self.twist);
        b.env_state(me).add(Areas::default());
        b.env_listen(
            me.uid,
            BattleEvent::Playing, // 289CA70 / 26F0924: ON_GAME_START, after the first wave.
            Arc::new(move |b: &mut B, _| {
                let mut areas = Areas::regions(b.map(), &keys);
                for a in &mut areas.0 {
                    a.height = height + b.random_imp().range_float(-twist, twist);
                }
                *b.env_state(me).get_mut::<Areas>() = areas;
            }),
        );
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        let count = b.env_state(me).get::<Areas>().0.len();
        for i in 0..count {
            let a = &mut b.env_state(me).get_mut::<Areas>().0[i];
            let float = a.up > 0 && a.up >= a.down;
            if float == a.floating || !float && a.routine.is_some() {
                continue;
            }
            a.floating = float;
            let tiles = a.tiles.clone();
            let height = if float { a.height } else { 0. };
            if let Some(old) = a.routine.take() {
                b.stop_battle_coroutine(old);
            }
            let name = if float { &self.append } else { &self.remove };
            let mut builds = Vec::new();
            for &at in &tiles {
                b.tile_mut(at)
                    .board
                    .put(&self.key, BlackboardValue::Number(height));
                b.change_env(
                    me.uid,
                    Change {
                        name,
                        tile: Some(at),
                        ..Default::default()
                    },
                );
                if let Some(build) = Build::capture(b, at) {
                    builds.push(build);
                }
                b.advanced_mask(at, 512, true, true);
            }
            // 289E320: keep the original weight through both finish and birth notifications.
            b.env_state(me).get_mut::<Areas>().0[i]
                .cached
                .extend(builds.iter().map(|(_, build)| *build));
            for (id, build) in builds {
                build.withdraw(b, id, me);
            }
            let (time, protect) = (self.time, self.protect);
            let mut elapsed = 0.;
            let mut rebuilt = false;
            let routine = Routine::new(move |b| {
                if !rebuilt {
                    if elapsed < time {
                        elapsed += FIXED_DELTA_TIME_FP.as_float();
                        return Step::Yield;
                    }
                    for &at in &tiles {
                        b.advanced_mask(at, 512, false, true);
                    }
                    for build in b.env_state(me).get::<Areas>().0[i].cached.clone() {
                        build.rebuild(b);
                    }
                    b.env_state(me).get_mut::<Areas>().0[i].cached.clear();
                    rebuilt = true;
                    elapsed = 0.;
                }
                if float && elapsed < protect {
                    elapsed += FIXED_DELTA_TIME_FP.as_float();
                    return Step::Yield;
                }
                b.env_state(me).get_mut::<Areas>().0[i].routine = None;
                Step::Done
            });
            let handle = b.start_battle_coroutine(None, routine);
            b.env_state(me).get_mut::<Areas>().0[i].routine = Some(handle);
        }
    }
    fn destroy(&self, b: &mut B, me: Part) {
        let areas = std::mem::take(b.env_state(me).get_mut::<Areas>());
        for a in areas.0 {
            if let Some(handle) = a.routine {
                b.stop_battle_coroutine(handle);
            }
            for build in a.cached {
                b.card_mut(build.card).reasons.remove(HIDE);
            }
            for at in a.tiles {
                b.advanced_mask(at, 512, false, true);
                b.tile_mut(at).rise = 0.;
            }
        }
    }
}

struct Position {
    key: String,
    append: String,
    remove: String,
}
pub(in crate::parts) fn position(
    o: &mut Object<'_>,
    _: &mut Load<'_>,
) -> Result<Arc<dyn Executor>> {
    o.ignore(Unused::Native, &["_floatingHeightLiteTweet"]);
    Ok(Arc::new(Position {
        key: o.string("_tileFloatHeightKey")?.into(),
        append: o.string("_appendStatus")?.into(),
        remove: o.string("_removeStatus")?.into(),
    }))
}
#[derive(Clone)]
struct Slide {
    at: Grid,
    from: f32,
    to: f32,
    start: Option<Fp>,
}
impl Component for Position {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(Vec::<Slide>::new());
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        // Map.ctor 2972828: .4 seconds, OutQuad. Controller 29C7F68.
        let duration = Fp::from_float(0.4);
        let now = b.user_fixed_play_time().0;
        let mut slides = std::mem::take(b.env_state(me).get_mut::<Vec<Slide>>());
        slides.retain_mut(|s| {
            let t = ((now - *s.start.get_or_insert(now)) / duration)
                .as_float()
                .min(1.);
            b.tile_mut(s.at).rise = s.from + (s.to - s.from) * (-t * (t - 2.));
            t < 1.
        });
        *b.env_state(me).get_mut::<Vec<Slide>>() = slides;
    }
}
impl Executor for Position {
    fn changed(&self, b: &mut B, me: Part, e: Change<'_>) {
        let Some(at) = e.tile else { return };
        if e.name != self.append && e.name != self.remove {
            return;
        }
        let tile = b.map().tile(at);
        let slide = Slide {
            at,
            from: tile.rise,
            to: tile.board.number(&self.key).unwrap_or_default(),
            start: None,
        };
        let slides = b.env_state(me).get_mut::<Vec<Slide>>();
        slides.retain(|s| s.at != at);
        slides.push(slide);
    }
}

#[test]
fn diagonals_are_separate_and_force_follows_the_old_tile() {
    let mut map = TileMap::open(2, 2);
    let a = Grid { row: 1, col: 0 };
    let b = Grid { row: 0, col: 1 };
    for at in [a, b] {
        map.tile_mut(at).key = "lift".into();
    }
    let mut areas = Areas::regions(&map, &["lift".into()]);
    assert_eq!(areas.0.len(), 2);
    areas.add(a, true, 2, None);
    areas.add(b, true, 2, None);
    areas.add(a, true, -2, None);
    areas.add(b, false, 1, None);
    assert_eq!((areas.0[0].up, areas.0[1].up, areas.0[1].down), (0, 2, 1));
}
