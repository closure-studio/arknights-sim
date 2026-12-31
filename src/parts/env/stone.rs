//! WangStoneTriggerManager (cs 10746): the black stones of 望. Stones of one skill that stand in a line set each
//! other off after a while, and a marked cell belongs to one stone only.
use super::*;
use crate::engine::Arg;
use crate::entity::{AbilityPtr, Dictionary};
use crate::parts::ability::stone::{Build, build, remove_request, remove_stone};
use crate::parts::projectile::selector::stone::StoneHit;

pub(crate) const STONES: &str = "env_043_stone_trigger";
/// Of the maps in the list of the manager (28F8C90): skill 3, 2, 1.
const KINDS: [usize; 3] = [2, 1, 0];
const EVENTS: [&str; 3] = ["skill_1_explode", "skill_2_explode", "skill_3_explode"];

#[derive(Debug)]
struct Rules {
    triggered: String,
    shows: String,
    build_delay: u32,
    token_delay: u32,
    shot_delay: u32,
    /// `_validStoneId`.
    token: String,
}
/// StoneInfo with the cells of stoneStackCntMap and stoneTriggerDirectionMap, which are cleared together with it.
#[derive(Clone, Default)]
struct Stone {
    triggered: bool,
    /// None is a mark of projectiles.
    token: Option<ObjectPtr>,
    holder: Option<AbilityPtr>,
    shots: Vec<ObjectPtr>,
    stack: i32,
    row: i32,
    col: i32,
}
/// BuildStoneRequest.
#[derive(Clone)]
pub(crate) struct Request {
    pub center: Grid,
    due: u32,
    pub ability: AbilityPtr,
    pub extra: i32,
    pub free: bool,
}
#[derive(Clone, Default)]
struct Kind {
    stones: Dictionary<Grid, Stone>,
    /// ExplodedStoneInfo: the frame and the cell, the last one first.
    bursts: Vec<(u32, Grid)>,
    requests: Vec<Request>,
}
impl Kind {
    /// ClearExplodedStones 28FABD8.
    fn clear(&mut self, at: Grid) {
        self.stones.remove(&at);
        self.bursts.retain(|&(_, own)| own != at);
    }
}
#[derive(Clone)]
struct Stones {
    rules: Arc<Rules>,
    kinds: [Kind; 3],
}

pub(crate) fn stones(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    // 28FCAF0 only draws a line between them.
    o.ignore(Unused::Battle, &["_triggeredLineEffectKey"]);
    let delay = |o: &mut Object<'_>, name| {
        u32::try_from(o.whole(name)?).map_err(|_| o.reject(name, Data("require frames")))
    };
    Ok(Arc::new(Keeper(Arc::new(Rules {
        triggered: o.string("_triggeredStatus")?.to_owned(),
        shows: o.string("_triggeredEffectShowStatus")?.to_owned(),
        build_delay: delay(o, "_stoneBuildDelay")?,
        token_delay: delay(o, "_tokenStoneExplodeDelay")?,
        shot_delay: delay(o, "_projectileStoneExplodeDelay")?,
        token: o.string("_validStoneId")?.to_owned(),
    }))))
}
struct Keeper(Arc<Rules>);
impl Component for Keeper {
    /// 28F8C90
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(Stones {
            rules: self.0.clone(),
            kinds: Default::default(),
        });
        let born = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            if let Some(id) = id.filter(|&id| b.is_character(id)) {
                b.stone_born(id);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
        // 28FD8BC
        let gone = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            if let Some(id) = id.filter(|&id| b.is_character(id) && b.is_stone(id)) {
                if let Some(kind) = main_skill(b, id) {
                    b.clear_stone(kind, b.grid(id));
                }
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitFinish, Arc::new(gone));
    }
    /// 28FA134. Both lists hold what is due first at the end.
    fn tick(&self, b: &mut B, _: Part, _: Fp) {
        let now = b.fixed_frame_cnt();
        for kind in KINDS {
            b.build_stones(kind, now);
        }
        for kind in KINDS {
            b.burst_stones(kind, now);
        }
    }
}
impl Manager for Keeper {
    /// OnTrigger 28F9AB4: a stone that goes off asks how many stand in its line.
    fn trigger(
        &self,
        b: &mut B,
        _: Part,
        name: Option<&str>,
        target: Option<Id>,
        board: Option<&BoardRef>,
    ) {
        let kind = EVENTS.iter().position(|&own| Some(own) == name);
        let (Some(kind), Some(_), Some(board)) = (kind, target, board) else {
            return;
        };
        let values = b.board(Some(board));
        let Some((row, col)) = values.int("row").zip(values.int("col")) else {
            return;
        };
        let at = Grid { row, col };
        if !b.on_map(at) {
            return;
        }
        let stone = b.stones().and_then(|own| own.kinds[kind].stones.get(&at));
        let (stack, row, col) = stone.map_or((-1, 0, 0), |own| (own.stack, own.row, own.col));
        let mut put = |key: &str, count: i32| {
            b.write(Some(board), key, BlackboardValue::Number(count as f32));
        };
        if kind == 1 {
            put("is_row", row);
            put("is_col", col);
        }
        put("cnt", stack);
    }
}

/// CharacterData.mainSkillIndex, as far as there are stones of it.
pub(crate) fn main_skill(b: &B, id: Id) -> Option<usize> {
    let skill = usize::try_from(b.character_data(id).member.skill).ok()?;
    (skill < KINDS.len()).then_some(skill)
}
/// Of the projectiles of a mark, those that hit (Projectile.type is not ONLY_GRAPHIC).
fn hitting(b: &B, stone: &Stone) -> Vec<Id> {
    let shots = stone.shots.iter().filter_map(|shot| shot.lock(b));
    shots
        .filter(|&id| !b.shot(id).only_graphic && StoneHit::has(b, id))
        .collect()
}
/// _CollectTmpTiles 28FBB40 and _FilterContinuousCharacters 28FD140: the cells next to each other around `at`.
fn line(kind: &Kind, at: Grid, row: bool) -> Vec<Grid> {
    let key = |own: &Grid| if row { own.col } else { own.row };
    let along = |own: &Grid| match row {
        true => own.row == at.row,
        false => own.col == at.col,
    };
    let mut cells: Vec<_> = kind.stones.iter().map(|(own, _)| *own).collect();
    cells.retain(|own| along(own));
    cells.sort_by_key(key);
    let own = cells.iter().position(|&own| own == at);
    let own = own.expect("the new stone is in its map");
    let joined = |i: &usize| key(&cells[*i]) - key(&cells[*i - 1]) == 1;
    let start = own - (1..=own).rev().take_while(joined).count();
    let end = own + (own + 1..cells.len()).take_while(joined).count();
    cells[start..=end].to_vec()
}

impl B {
    fn stones(&self) -> Option<&Stones> {
        self.env(STONES)?.find()
    }
    fn stone_kind(&mut self, kind: usize) -> Option<&mut Kind> {
        Some(&mut self.manager_state::<Stones>(STONES)?.kinds[kind])
    }
    /// _CheckIsValidStone.
    fn is_stone(&self, id: Id) -> bool {
        self.stones()
            .is_some_and(|own| self.unit_key(id) == own.rules.token)
    }
    fn announce_stone(&mut self, token: ObjectPtr, status: fn(&Rules) -> &str) {
        let Some(own) = self.env(STONES) else { return };
        let (uid, rules) = (own.uid, self.stones().expect("its state").rules.clone());
        let change = Change {
            name: status(&rules),
            target: token.lock(self),
            ..Default::default()
        };
        self.change_env(uid, change);
    }
    /// 28FAEB4 and UpdateStoneMap 28FB2A8: whoever comes to a cell ends the stone that was there.
    fn stone_born(&mut self, id: Id) {
        let (at, is_stone, skill) = (self.grid(id), self.is_stone(id), main_skill(self, id));
        for kind in KINDS {
            let Some(own) = self.stone_kind(kind) else {
                return;
            };
            if let Some(old) = own.stones.get(&at).cloned() {
                // 28FEC58
                own.clear(at);
                let stands = old.token.and_then(|token| token.lock(self));
                if !stands.is_some_and(|token| self.alive(token)) {
                    let holder = old.holder.as_ref().and_then(|a| a.lock(self)).cloned();
                    if let Some(a) = holder {
                        remove_stone(self, &a, at, true);
                    }
                }
            }
            if is_stone && skill == Some(kind) {
                let stone = Stone {
                    token: Some(ObjectPtr::new(self, id)),
                    ..Default::default()
                };
                let own = self.stone_kind(kind).expect("it has been there");
                own.stones.set(at, stone);
            }
        }
        if let Some(kind) = skill.filter(|_| is_stone) {
            self.set_off_stones(kind, at);
        }
    }
    /// ClearMark 28FE7DC.
    pub(crate) fn clear_stone(&mut self, kind: usize, at: Grid) {
        if let Some(own) = self.stone_kind(kind) {
            own.clear(at);
        }
    }
    /// CheckStoneMarkable 28FDA44.
    pub(crate) fn stone_markable(&self, at: Grid) -> bool {
        let taken = |own: &Stones| own.kinds.iter().any(|kind| kind.stones.get(&at).is_some());
        !self.stones().is_some_and(taken)
    }
    /// TryMarkVisualStone 28FE100.
    pub(crate) fn mark_stone(&mut self, kind: usize, at: Grid, holder: &AbilityRef) -> bool {
        if !self.stone_markable(at) || !self.on_map(at) || self.bottom(at).is_some() {
            return false;
        }
        let stone = Stone {
            holder: Some(AbilityPtr::new(self, holder)),
            ..Default::default()
        };
        let own = self.stone_kind(kind);
        own.is_some_and(|own| {
            own.stones.set(at, stone);
            true
        })
    }
    /// AddMarkProjectile 28FE4D8.
    pub(crate) fn show_stone(&mut self, kind: usize, at: Grid, shots: Vec<ObjectPtr>) {
        let own = self
            .stone_kind(kind)
            .and_then(|own| own.stones.get_mut(&at));
        let Some(stone) = own.filter(|stone| stone.token.is_none()) else {
            return;
        };
        stone.shots.extend(shots);
        self.set_off_stones(kind, at);
    }
    /// AddBuildStoneSequence 28FDC1C.
    pub(crate) fn queue_stone(&mut self, kind: usize, center: Grid, a: &AbilityRef, extra: i32) {
        let Some(own) = self.stones() else { return };
        let request = Request {
            center,
            due: self.fixed_frame_cnt() + own.rules.build_delay,
            ability: AbilityPtr::new(self, a),
            extra,
            free: true,
        };
        let own = self.stone_kind(kind).expect("its state");
        own.requests.push(request);
        own.requests.sort_by(|a, b| b.due.cmp(&a.due));
    }
    /// RemoveBuildStoneSequence 28FDF64.
    pub(crate) fn forget_stones(&mut self, kind: usize, a: &AbilityRef) {
        if let Some(own) = self.stone_kind(kind) {
            own.requests.retain(|own| own.ability.ability != *a);
        }
    }
    /// _TryTriggerStones 28FB53C, whose line effects (28FCAF0) only show.
    fn set_off_stones(&mut self, kind: usize, at: Grid) {
        let Some(own) = self.stones() else { return };
        let rules = own.rules.clone();
        if own.kinds[kind].stones.get(&at).is_none() {
            return;
        }
        let lines = [true, false].map(|row| (line(&own.kinds[kind], at, row), row));
        let [row, col] = [0, 1].map(|i| match lines[i].0.len() {
            0 | 1 => 0,
            count => count as i32,
        });
        if row.max(col) == 0 {
            return;
        }
        self.count_stones(kind, at, (row.max(col), row, col));
        self.burst_later(kind, at, &rules);
        for (cells, is_row) in lines {
            let count = if is_row { row } else { col };
            for cell in cells.into_iter().filter(|&cell| cell != at) {
                // _UpdateStoneTriggeredData 28FC2FC
                let (row, col) = if is_row { (count, 0) } else { (0, count) };
                self.count_stones(kind, cell, (count, row, col));
                let own = self.stones().map(|own| &own.kinds[kind].stones);
                let Some(stone) = own.and_then(|own| own.get(&cell)) else {
                    continue;
                };
                let ready = match stone.token {
                    Some(token) => token.lock(self).is_some_and(|id| self.alive(id)),
                    None => !hitting(self, stone).is_empty(),
                };
                if ready && !stone.triggered {
                    self.burst_later(kind, cell, &rules);
                }
            }
        }
        if let Some(own) = self.stone_kind(kind) {
            own.bursts.sort_by(|a, b| b.0.cmp(&a.0));
        }
    }
    /// UpdateStoneTriggerCnt 28FC010. Only the map of the second skill has directions (28F8C90).
    fn count_stones(&mut self, kind: usize, at: Grid, (stack, row, col): (i32, i32, i32)) {
        let own = self
            .stone_kind(kind)
            .and_then(|own| own.stones.get_mut(&at));
        if let Some(stone) = own {
            stone.stack = stone.stack.max(stack);
            if kind == 1 {
                (stone.row, stone.col) = (stone.row.max(row), stone.col.max(col));
            }
        }
    }
    fn burst_later(&mut self, kind: usize, at: Grid, rules: &Rules) {
        let now = self.fixed_frame_cnt();
        let Some(own) = self.stone_kind(kind) else {
            return;
        };
        let stone = own.stones.get_mut(&at).expect("the caller has found it");
        stone.triggered = true;
        let token = stone.token;
        let delay = match token {
            Some(_) => rules.token_delay,
            None => rules.shot_delay,
        };
        own.bursts.push((now + delay, at));
        // For a projectile PlayStoneTriggeredEffect 2ECD478 only shows.
        if let Some(token) = token {
            self.announce_stone(token, |rules| &rules.shows);
        }
    }
    fn build_stones(&mut self, kind: usize, now: u32) {
        let own = self.stone_kind(kind);
        let mut left = own.map_or(0, |own| own.requests.len());
        while left > 0 {
            left -= 1;
            let own = self.stones().map(|own| &own.kinds[kind].requests);
            let Some(request) = own.and_then(|own| own.get(left)).cloned() else {
                break;
            };
            if request.due > now {
                break;
            }
            let ability = request.ability.lock(self).cloned();
            let built = ability.as_ref().map(|a| build(self, a, &request));
            let mut next = None;
            match (built, &ability) {
                (Some(Build::Busy), _) => continue,
                (Some(Build::Done), _) => {
                    let extra = request.extra - i32::from(!request.free);
                    let due = request.due + self.stones().expect("its state").rules.build_delay;
                    next = (extra >= 1).then_some(Request {
                        due,
                        extra,
                        free: false,
                        ..request
                    });
                }
                (Some(Build::Refused), Some(a)) => remove_request(self, a, &request),
                _ => {}
            }
            let own = &mut self.stone_kind(kind).expect("its state").requests;
            match next {
                Some(next) => own[left] = next,
                None => drop(own.remove(left)),
            }
        }
        if let Some(own) = self.stone_kind(kind) {
            own.requests.sort_by(|a, b| b.due.cmp(&a.due));
        }
    }
    fn burst_stones(&mut self, kind: usize, now: u32) {
        let own = self.stone_kind(kind);
        let mut left = own.map_or(0, |own| own.bursts.len());
        while left > 0 {
            left -= 1;
            let own = self.stones().map(|own| &own.kinds[kind]);
            let next = own.and_then(|own| own.bursts.get(left).map(|&due| (own, due)));
            let Some((own, (due, at))) = next else { break };
            if due > now {
                break;
            }
            // _DoStoneExplode 28FA8D8
            let stone = own.stones.get(&at).cloned().expect("cleared together");
            let gone_off = if let Some(token) = stone.token {
                if token.lock(self).is_some_and(|id| self.alive(id)) {
                    self.announce_stone(token, |rules| &rules.triggered);
                }
                true
            } else {
                let shots = hitting(self, &stone);
                shots.iter().for_each(|&id| StoneHit::set_off(self, id));
                !shots.is_empty()
            };
            let own = self.stone_kind(kind).expect("its state");
            if !gone_off {
                own.clear(at);
            } else if left < own.bursts.len() {
                own.bursts.remove(left);
            }
        }
    }
}
#[cfg(test)]
pub(in crate::parts) mod tests;
