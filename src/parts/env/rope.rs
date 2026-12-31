//! Act33SideManager: one directed line per new operator, capacity counted at both ends.
use super::*;
use crate::engine::{
    Arg, OptionsData, PeriodicTimer, PlayerSide, RangeOptions, Sort, TargetOptions,
    projectile::{Launch, Origin},
};
use crate::entity::{AbilityPtr, AbilitySpec, Aim, Assignment, Dictionary, Family};
use crate::parts::tile::{Handler, TileHandler};

// 2832C8C, 2832214 and 282DD88. Dummy preview and GameCity do not run in stage battles.
const KEY: &str = "env_012_act33side";
const LINE: &str = "projectile_act33side_rope_line";
const HIT: &str = "projectile_act33side_rope_hit_line";

#[derive(Clone)]
struct Rule {
    range: String,
    limit: i32,
    options: Arc<OptionsData>,
    sort: &'static Sort,
    broken: Arc<BuffData>,
    ability: AbilitySpec,
}
struct Keeper(Rule);
impl Manager for Keeper {}

pub(in crate::parts) fn ropes(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let user = User {
        log: o.field.log,
        file: o.field.file,
        path: load.key,
    };
    let (index, ability) =
        load.p
            .environment_ability(load.key, user, load.bb, o, "_projectileAbility")?;
    load.ability = Some(index);
    let range = o.string("_rangeId")?.to_owned();
    let limit = o.int("_ropeMaxCnt")?;
    let sort = crate::parts::sorts(o.wide("_postFilter")?)
        .ok_or_else(|| o.reject("_postFilter", Data("require a registered sort")))?;
    let rule = Rule {
        range,
        limit,
        options: actions::options(o, "_targetOptions")?,
        sort,
        broken: load.buff(o, "_breakRopebuff")?,
        ability,
    };
    load.effects
        .projectiles(load.data, load.p, user, load.bb, &[LINE, HIT])?;
    Ok(Arc::new(Keeper(rule)))
}

#[derive(Clone, Copy, Default)]
struct Relation {
    to: Option<Id>,
    count: i32,
}
#[derive(Clone)]
struct Ropes {
    rule: Arc<Rule>,
    options: TargetOptions,
    available: Dictionary<Grid, i32>,
    links: Dictionary<Id, Relation>,
    managed: Dictionary<Id, Vec<ObjectPtr>>,
    burn: Vec<Id>,
    timer: PeriodicTimer,
    ability: Option<AbilityRef>,
    checker: Handler,
}
fn rope_tile(b: &B, at: Grid) -> bool {
    matches!(&*b.tile(at).key, "tile_rarope" | "tile_merope")
}
struct Placement;
impl TileHandler for Placement {
    /// 2832D28, 2832EEC
    fn allows(&self, b: &B, at: Grid, card: Option<(PlayerSide, usize)>) -> bool {
        let Some((_, index)) = card else { return true };
        let data = &b.game().unwrap().run.squad[index];
        if data.profession & 639 == 0
            || b.env(KEY)
                .and_then(|s| s.find::<Ropes>())
                .and_then(|r| r.available.get(&at))
                .is_some_and(|&n| n > 0)
        {
            return true;
        }
        let Some(id) = b.bottom(at) else { return false };
        let bottom = b.character_data(id);
        let linked = bottom.linked == data.member.card || data.linked == b.character(id).card_uid;
        b.character(id).build_condition.overlap.accepts(
            &data.member.character,
            data.member.card,
            data.profession,
            linked,
        ) && b.tile(at).overlap
            && bottom.member.character == "token_10030_mlyss_wtrman"
    }
}
impl Component for Keeper {
    /// 282CFC4, 2830654
    fn init(&self, b: &mut B, me: Part) {
        let checker: Handler = Arc::new(Placement);
        let mut available = Dictionary::default();
        for at in b
            .all_tiles()
            .filter(|&g| rope_tile(b, g))
            .collect::<Vec<_>>()
        {
            b.build_checker(at, &checker, true);
            available.set(at, 0);
        }
        let system = b.environment(me.uid).unwrap();
        let board = b.board(Some(&system.board));
        let mut rule = self.0.clone();
        if let Some(range) = board.text("range_id") {
            rule.range = range.to_owned();
        }
        rule.limit = board.int("max_cnt").unwrap_or(rule.limit);
        let options =
            TargetOptions::bind_from(rule.options.clone(), b, system.def.side, ObjectPtr::NULL);
        // 2832A10 loads the normal period from 9ED1A18.
        let mut timer = PeriodicTimer::new(Fp::from_float(0.2));
        timer.restart();
        b.env_state(me).add(Ropes {
            rule: Arc::new(rule),
            options,
            available,
            checker,
            timer,
            ability: None,
            links: Dictionary::default(),
            managed: Dictionary::default(),
            burn: Vec::new(),
        });
        let born = move |b: &mut B, (id, _): (Option<Id>, Arg)| {
            if let Some(id) = id.filter(|&id| b.is_character(id)) {
                if b.profession(id) & 639 != 0 {
                    b.connect_rope(id);
                }
            } else {
                b.change_env(
                    me.uid,
                    Change {
                        target: id,
                        ..Default::default()
                    },
                );
            }
        };
        let finish = |b: &mut B, (id, _): (Option<Id>, Arg)| {
            if let Some(id) = id.filter(|&id| b.is_character(id) && b.profession(id) & 639 != 0) {
                b.disconnect_rope(id);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
        b.env_listen(me.uid, BattleEvent::UnitFinish, Arc::new(finish));
    }
    fn destroy(&self, b: &mut B, me: Part) {
        let own = b.env_state(me).get::<Ropes>();
        let checker = own.checker.clone();
        let tiles: Vec<_> = own.available.iter().map(|&(at, _)| at).collect();
        for at in tiles {
            b.build_checker(at, &checker, false);
        }
    }
    /// 282D9C4: an idle timer remains ready until a line fires.
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let own = b.env_state(me).get_mut::<Ropes>();
        own.timer.update(dt);
        if !own.timer.ready() {
            return;
        }
        let lines: Vec<_> = own
            .links
            .iter()
            .filter_map(|&(id, link)| Some((id, link.to?)))
            .collect();
        let mut fired = false;
        for (id, to) in lines {
            if b.alive(to) {
                b.launch_rope(id, to, HIT);
                fired = true;
            }
        }
        if fired {
            b.ropes().timer.restart();
        }
    }
}

impl B {
    fn ropes(&mut self) -> &mut Ropes {
        self.manager_state(KEY).expect("the rope manager is active")
    }
    /// 282F038
    fn refresh_rope_tiles(&mut self, id: Id, delta: i32) {
        let rule = self.ropes().rule.clone();
        let tiles = self.footprint(&rule.range, self.grid(id), 0);
        let own = self.ropes();
        for at in tiles {
            if let Some(n) = own.available.get_mut(&at) {
                *n += delta;
            }
        }
    }
    /// 282E8B4, 282DEFC: the cached MountPoints are the units' root transforms.
    fn launch_rope(&mut self, id: Id, to: Id, key: &str) {
        let ability = self.ropes().ability.clone().unwrap_or_else(|| {
            let rule = self.ropes().rule.clone();
            let a = self
                .make_abilities(id, std::slice::from_ref(&rule.ability))
                .remove(0);
            self.ropes().ability = Some(a.clone());
            a
        });
        self.give_ability(
            &ability,
            id,
            &Assignment {
                family: Family::Attack,
                signal: None,
                board: Arc::default(),
                range: RangeOptions {
                    id: None,
                    radius: 0.,
                },
            },
        );
        let data = self
            .projectile_data(key)
            .expect("validated rope projectile");
        let shot = self.launch(Launch {
            data: &data,
            from: if key == HIT {
                Origin::Unit(id, ability)
            } else {
                Origin::Ability(ability)
            },
            start: Aim::Unit(ObjectPtr::new(self, id)),
            target: Aim::Unit(ObjectPtr::new(self, to)),
        });
        if let Some(shot) = shot.filter(|_| key == LINE) {
            self.manage_rope_shot(id, shot);
        }
    }
    pub(in crate::parts) fn has_rope_manager(&self) -> bool {
        self.env(KEY).and_then(|env| env.find::<Ropes>()).is_some()
    }
    /// 282E188 / 282EA84: rope lines and node emissions share the character's list.
    pub(in crate::parts) fn manage_rope_shot(&mut self, id: Id, shot: Id) {
        let ptr = ObjectPtr::new(self, shot);
        let managed = &mut self.ropes().managed;
        managed.ensure(id);
        managed.get_mut(&id).unwrap().push(ptr);
    }
    /// 282E4C8 / 29E6308 / 2833094: interrupt in order, then prune invalid handles of any key.
    pub(in crate::parts) fn finish_rope_shots(&mut self, id: Id, key: &str) -> bool {
        let Some(own) = self.manager_state::<Ropes>(KEY) else {
            return false;
        };
        let Some(shots) = own.managed.get(&id).filter(|_| !key.is_empty()) else {
            return true;
        };
        for ptr in shots.clone() {
            if let Some(shot) = ptr.lock(self).filter(|&s| &*self.shot(s).data.key == key) {
                self.stop_shot(shot);
            }
        }
        let mut shots = std::mem::take(self.ropes().managed.get_mut(&id).unwrap());
        shots.retain(|p| p.lock(self).is_some());
        self.ropes().managed.set(id, shots);
        true
    }
    /// 282F698: do not disconnect incoming links or remove the source.
    pub(in crate::parts) fn cut_rope(&mut self, id: Id) -> bool {
        let Some(own) = self.manager_state::<Ropes>(KEY) else {
            return false;
        };
        if let Some(link) = own.links.get_mut(&id) {
            let Some(to) = link.to.take() else {
                return true;
            };
            self.modify_ropes(id, -1);
            self.modify_ropes(to, -1);
        }
        self.finish_rope_shots(id, LINE)
    }
    /// 2831B74: the first acceptable peer in post-filter order wins.
    fn connect_rope(&mut self, id: Id) {
        self.refresh_rope_tiles(id, 1);
        let origin = rope_tile(self, self.grid(id));
        let own = self.ropes();
        let (rule, options) = (own.rule.clone(), own.options.clone());
        let mut found = self.find_on_tiles(&rule.range, self.grid(id), 0, &options);
        self.rank(&mut found, rule.sort, &self.reference(id), 128);
        for peer in found {
            if peer == id
                || !self.is_character(peer)
                || !origin && !rope_tile(self, self.grid(peer))
            {
                continue;
            }
            let tracked = self.ropes().links.get(&peer).copied();
            if !origin && tracked.is_none() || tracked.is_some_and(|r| r.count >= rule.limit) {
                continue;
            }
            let own = self.ropes();
            own.links.set(
                id,
                Relation {
                    to: Some(peer),
                    count: 1,
                },
            );
            if tracked.is_none() {
                own.links.set(
                    peer,
                    Relation {
                        count: 1,
                        ..Default::default()
                    },
                );
            } else {
                self.modify_ropes(peer, 1);
            }
            self.launch_rope(id, peer, LINE);
            return;
        }
        if origin {
            self.suicide(id, true, true);
        }
    }
    /// 282F350
    fn modify_ropes(&mut self, id: Id, delta: i32) {
        let own = self.ropes();
        let rule = own.rule.clone();
        let link = own.links.get_mut(&id).unwrap();
        let before = link.count;
        link.count += delta;
        let count = link.count;
        if delta > 0 {
            if count == rule.limit {
                self.refresh_rope_tiles(id, -1);
            }
            return;
        }
        if before == rule.limit {
            self.refresh_rope_tiles(id, 1);
        }
        if count == 0 && rope_tile(self, self.grid(id)) {
            let a = self
                .ropes()
                .ability
                .clone()
                .map(|a| AbilityPtr::new(self, &a));
            let board = rule.broken.join(self.board(self.env_board(KEY)));
            self.create_buff((id, None), &rule.broken, board, a.as_ref(), None);
            let link = self.ropes().links.get_mut(&id).unwrap();
            link.to = None;
            link.count = 0;
        }
    }
    /// 28313F8: inbound links lose their targets before the departing unit's line stops.
    fn disconnect_rope(&mut self, id: Id) {
        let Some(link) = self.ropes().links.get(&id).copied() else {
            return self.refresh_rope_tiles(id, -1);
        };
        let incoming: Vec<_> = self
            .ropes()
            .links
            .iter()
            .filter_map(|&(from, r)| (r.to == Some(id)).then_some(from))
            .collect();
        for from in incoming {
            self.modify_ropes(from, -1);
            self.ropes().links.get_mut(&from).unwrap().to = None;
        }
        if link.count < self.ropes().rule.limit {
            self.refresh_rope_tiles(id, -1);
        }
        if let Some(to) = link.to.filter(|to| self.ropes().links.get(to).is_some()) {
            self.modify_ropes(to, -1);
        }
        self.ropes().links.remove(&id);
        self.finish_rope_shots(id, LINE);
    }
    /// 282F830
    pub(in crate::parts) fn rope_count(&mut self, id: Id) -> Option<i32> {
        Some(
            self.manager_state::<Ropes>(KEY)?
                .links
                .get(&id)
                .map_or(0, |r| r.count),
        )
    }
    /// 282F920, 282F9EC: dictionary order, following either end, depth first.
    pub(in crate::parts) fn collect_rope(&mut self, id: Id) -> bool {
        fn visit(links: &Dictionary<Id, Relation>, found: &mut Vec<Id>, id: Id) {
            found.push(id);
            for &(from, link) in links.iter() {
                let Some(to) = link.to else { continue };
                let next = if from == id {
                    to
                } else if to == id {
                    from
                } else {
                    continue;
                };
                if !found.contains(&next) {
                    visit(links, found, next);
                }
            }
        }
        let Some(own) = self.manager_state::<Ropes>(KEY) else {
            return false;
        };
        own.burn.clear();
        visit(&own.links, &mut own.burn, id);
        true
    }
    pub(in crate::parts) fn rope_targets(&self) -> Option<&[Id]> {
        Some(&self.env(KEY)?.find::<Ropes>()?.burn)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{DATA, node, run};
    use super::*;
    use crate::engine::{Spawn, SpawnResult};
    use crate::stage::{Input, Member, Run, prefab::shipped::LEVEL_INPUTS};

    #[test]
    fn b1_spblls_uses_the_buff_ability_and_interrupts_only_matching_keys() {
        use super::super::tests::{managers, neighbours};
        use crate::engine::{Buff, action::BUFF};
        use crate::stage::prefab::shipped::Shipped;
        let key = "projectile_spblls";
        let emit = node(
            "trap_spblls_emit_projectile",
            "Act33SideEmitManagedProjectile",
            &[],
        )
        .unwrap();
        let finish = node("trap_spblls_hit", "Act33SideFinishManagedProjectiles", &[]).unwrap();
        let (mut b, source, target) = neighbours(managers(KEY, &[]).unwrap(), |run| {
            run.shots
                .insert(key.into(), Shipped::open().projectile(key).unwrap());
        });
        let ability = b.unit(source).modes[0].attack.clone().unwrap();
        let ptr = AbilityPtr::new(&b, &ability);
        let buff = Arc::new(BuffData::from(Buff {
            key: "test".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        }));
        let board = b.boards.insert(Default::default());
        for by in [None, Some(&ptr)] {
            let mut battle = b.clone();
            let mut s = battle.snapshot();
            s.buff =
                battle.create_buff((target, Some(source)), &buff, Default::default(), by, None);
            assert_eq!(
                battle.run_actions(&emit, Some(&board), BUFF, &mut s),
                by.is_some()
            );
            if by.is_none() {
                assert!(battle.ropes().managed.get(&source).is_none());
                continue;
            }
            assert!(battle.run_actions(&emit, Some(&board), BUFF, &mut s));
            let shots = battle.ropes().managed.get(&source).unwrap().clone();
            assert_eq!(shots.len(), 2);
            let mut miss = battle.clone();
            miss.boards
                .get_mut(&board)
                .put("projectile", BlackboardValue::String(LINE.into()));
            assert!(miss.run_actions(&finish, Some(&board), BUFF, &mut s));
            assert!(battle.run_actions(&finish, Some(&board), BUFF, &mut s));
            for shot in shots {
                assert_eq!(&*miss.shot(shot.lock(&miss).unwrap()).data.key, key);
                assert!(shot.lock(&battle).is_none());
            }
            assert!(battle.ropes().managed.get(&source).unwrap().is_empty());
        }
    }

    #[test]
    fn act33_rope_opens_deployment_and_spreads_only_over_live_links() {
        let squad = ["char_102_texas", "char_017_huang"]
            .into_iter()
            .enumerate()
            .map(|(i, key)| Member {
                card: i as u32 + 1,
                character: key.into(),
                phase: 2,
                level: 60,
                favor: 0,
                potential: 5,
                skill: 0,
                skill_level: 7,
                skin: None,
                module: None,
            })
            .collect();
        let level = Run::load(
            &DATA,
            "act33side_07",
            &LEVEL_INPUTS,
            &Input {
                squad,
                ..Default::default()
            },
        )
        .unwrap();
        let mut b = B::new(0);
        b.start_game(Arc::new(level));
        let [one, two] = [1, 2].map(|n| b.find_card(PlayerSide::Default, n).unwrap());
        let road = Grid { row: 2, col: 2 };
        let rope = Grid { row: 2, col: 3 };
        assert_eq!(&*b.tile(rope).key, "tile_merope");
        let spawn = Spawn {
            free: true,
            ..Default::default()
        };
        assert!(!b.extra_buildable(rope, Some(two)));
        let SpawnResult::Succeeded(Some(a)) = b.spawn_card(one, road, 1, spawn) else {
            panic!("road")
        };
        assert!(b.extra_buildable(rope, Some(two)));
        let check = node(
            "act33side_check_rope_cnt",
            "Act33SideFilterByTargetRopeCnt",
            &[],
        )
        .unwrap();
        let key = "enemy_mmdudu_lock_damage[trigger_all]";
        let collect = node(key, "Act33SideCollectCharactersWithRope", &[]).unwrap();
        let burn = node(key, "Act33SideBurnCharactersWithRope", &[]).unwrap();
        let mut unlinked = b.clone();
        let SpawnResult::Succeeded(Some(peer)) = b.spawn_card(two, rope, 1, spawn) else {
            panic!("rope")
        };
        assert_eq!(b.rope_count(peer), Some(1));
        assert!(
            b.shots()
                .iter()
                .any(|shot| &*b.shot(shot.lock(&b).unwrap()).data.key == LINE)
        );
        let cut = node(
            "enemy_mmfarm_cut_rope[trigger]",
            "Act33SideCutRopeBySource",
            &[],
        )
        .unwrap();
        let line = b.ropes().managed.get(&peer).unwrap()[0];
        let mut cut_battle = b.clone();
        let mut s = b.snapshot();
        let by = crate::engine::action::BUFF;
        assert!(!cut_battle.run_actions(&cut, None, by, &mut s));
        assert_eq!(cut_battle.rope_count(peer), Some(1));
        s.projectile = line.lock(&cut_battle);
        assert!(cut_battle.run_actions(&cut, None, by, &mut s));
        assert_eq!(cut_battle.rope_count(a), Some(0));
        assert_eq!(cut_battle.rope_count(peer), Some(0));
        assert!(cut_battle.ropes().links.get(&peer).is_some());
        assert!(line.lock(&cut_battle).is_none());
        assert!(line.lock(&b).is_some());
        for (battle, linked) in [(&mut b, true), (&mut unlinked, false)] {
            assert_eq!(run(battle, a, &check, &[]).0, !linked);
            assert!(run(battle, a, &collect, &[]).0);
            assert_eq!(
                battle.rope_targets().unwrap().len(),
                if linked { 2 } else { 1 }
            );
        }
        let hp = b.unit(peer).hp;
        assert!(
            run(
                &mut b,
                a,
                &burn,
                &[("dot_value", BlackboardValue::Number(100.))]
            )
            .0
        );
        assert!(b.unit(peer).hp < hp);
        b.suicide(peer, true, true);
        super::super::tests::frames(&mut b, 90);
        assert!(run(&mut b, a, &check, &[]).0);
        assert!(run(&mut b, a, &collect, &[]).0);
        assert_eq!(b.rope_targets(), Some([a].as_slice()));
    }
}
