//! From the pool to its birth.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BoardRef, BuffEvent, CoroutineId, Fp, InstanceId, ObjectPtr};
use crate::entity::{
    AbilityPtr, AbilityRef, Aim, Part, Payload, Projectile, ProjectileData, ProjectileEvent, Spare,
    States,
};
use crate::math::{EPS, round4};
use crate::trace::Event;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// Who launches it.
#[derive(Clone)]
pub(crate) enum Origin {
    /// 29E3B34: the owner of the ability, which gives whether it misses.
    Ability(AbilityRef),
    /// 29E4B34: whoever is given. Whether it misses is as the last flight from the pool had it.
    Unit(InstanceId, AbilityRef),
    /// 29E52AC: the source of another projectile, from where that one is. It takes its lists.
    Projectile(InstanceId),
}
pub(crate) struct Launch<'a> {
    pub data: &'a Arc<ProjectileData>,
    pub from: Origin,
    pub start: Aim,
    pub target: Aim,
}

impl BattleController {
    /// 26DF55C–6D4 allocates both objects before initializing either. A child projectile has no skin hook.
    pub(crate) fn launch(&mut self, shot: Launch<'_>) -> Option<InstanceId> {
        let owner = match &shot.from {
            Origin::Ability(a) => self.ability(a).owner.lock(self),
            Origin::Unit(id, _) => Some(*id),
            Origin::Projectile(_) => None,
        };
        self.launch_from(shot, owner, None)
    }

    /// 26DF3B8: the source chooses the skin; only the logic projectile receives the volley board.
    pub(crate) fn launch_from(
        &mut self,
        shot: Launch<'_>,
        owner: Option<InstanceId>,
        shared: Option<BoardRef>,
    ) -> Option<InstanceId> {
        let pair = owner.filter(|&id| self.is_character(id)).and_then(|id| {
            self.character_data(id)
                .replacements
                .get(shot.data.key.as_ref())
                .cloned()
        });
        let Some(pair) = pair else {
            return self.make_shot(shot, false, None, shared);
        };
        let logic = self
            .projectile_data(&pair.logic)
            .expect("validated skin logic projectile");
        let graphic = self
            .projectile_data(&pair.graphic)
            .expect("validated skin graphic projectile");
        let owner = owner.unwrap();
        // 26DFAD0: only a skin with battle logic enabled requires the original muzzle.
        let muzzle = matches!(&shot.start,Aim::Mount(p, crate::entity::MountKind(2)) if p.lock(self)==Some(owner));
        let start = if !pair.skin_logic || muzzle {
            self.aim_at(owner, pair.muzzle)
        } else {
            shot.start
        };
        let player = self.unit(owner).player_side;
        let first = self.allocate(player, None, logic.name);
        let second = self.allocate(player, None, graphic.name);
        let main = self.make_shot(
            Launch {
                data: &logic,
                from: shot.from.clone(),
                target: shot.target,
                start,
            },
            false,
            Some(first),
            shared,
        )?;
        let visual = self.make_shot(
            Launch {
                data: &graphic,
                ..shot
            },
            true,
            Some(second),
            None,
        )?;
        let ptr = ObjectPtr::new(self, visual);
        self.shot_mut(main).graphic = ptr;
        if let Some(index) = self.shot(visual).movement {
            let class = self.shot(visual).parts[index].class.clone();
            class.logic_attached(
                self,
                crate::entity::PartRef {
                    projectile: visual,
                    index,
                },
                main,
            );
        }
        Some(main)
    }
    fn make_shot(
        &mut self,
        shot: Launch<'_>,
        only_graphic: bool,
        allocated: Option<InstanceId>,
        shared_board: Option<BoardRef>,
    ) -> Option<InstanceId> {
        let Launch {
            data,
            from,
            start,
            target,
        } = shot;
        let spare = self.take_spare(&data.key);
        let (source, ability, managed) = match &from {
            Origin::Ability(a) => (self.ability(a).owner, Some(AbilityPtr::new(self, a)), true),
            Origin::Unit(id, a) => (
                ObjectPtr::new(self, *id),
                Some(AbilityPtr::new(self, a)),
                false,
            ),
            Origin::Projectile(id) => {
                let parent = self.shot(*id);
                (parent.source, parent.ability.clone(), false)
            }
        };
        let missed = match &from {
            Origin::Unit(..) => spare.as_ref().is_some_and(|spare| spare.missed),
            Origin::Ability(a) => self.ability(a).missed,
            Origin::Projectile(_) => {
                let ability = ability.as_ref().and_then(|own| own.lock(self));
                ability.is_some_and(|a| self.ability(a).missed)
            }
        };
        let start = match &from {
            Origin::Projectile(id) => Aim::Fixed(self.shot(*id).position),
            Origin::Ability(_) | Origin::Unit(..) => start,
        };
        let payload = self.payload_of(&from, data.base.controller.own_board);
        let owner = source.lock(self);
        // 29E55A4: that of the other projectile, whatever its source has become.
        let (player, side) = match &from {
            Origin::Projectile(id) => (self.shot(*id).player, self.shot(*id).side),
            Origin::Ability(_) | Origin::Unit(..) => {
                self.sides(source).expect("a unit has launched it")
            }
        };
        let [x, y, z] = self.aim_point(&start).ok()?.unwrap_or_default();
        let (parts, own, host) = match spare {
            Some(spare) => {
                self.set_coroutine_host_active(spare.host, true);
                (spare.parts, spare.own, spare.host)
            }
            None => {
                let mut own = States::default();
                data.class.init_state(&mut own);
                let parts = data.parts.iter().map(|(_, class)| {
                    let mut own = States::default();
                    class.init_state(&mut own);
                    Part {
                        class: class.clone(),
                        uid: 0,
                        own,
                    }
                });
                (parts.collect(), own, self.create_coroutine_host(true))
            }
        };
        let id = allocated.unwrap_or_else(|| self.allocate(player, None, data.name));
        let uid = self.instance_uid(id);
        let zero = Fp::from(0);
        self.place_projectile(
            id,
            Projectile {
                callbacks: Default::default(),
                ranges: Vec::new(),
                only_graphic,
                logic: ObjectPtr::NULL,
                graphic: ObjectPtr::NULL,
                data: data.clone(),
                own,
                side,
                player,
                source,
                source_at: owner.map_or((0., 0.), |id| {
                    let [x, y, _] = self.root_position(id);
                    (x, y)
                }),
                start_at: (x, y),
                ability,
                missed,
                trace: None,
                trace_at: None,
                payload,
                shared_board,
                time: zero,
                life: zero,
                limit: 0,
                keep: zero,
                stopped: false,
                eliminated: false,
                reached: false,
                forced: false,
                count: 0,
                hits: Vec::new(),
                position: [0.; 3],
                facing: (1., 0.),
                tilt: 1.,
                host,
                parts,
                ready: false,
                movement: None,
                scales: Vec::new(),
                adjustable: false,
                eliminatable: false,
            },
        );
        // 29E3F3C: Entity.Init takes its position from the start, not the source.
        let shot = self.shot_mut(id);
        shot.position = [shot.start_at.0, shot.start_at.1, z].map(round4);
        self.record(Event::Launch {
            uid,
            source: source.cached_uid(),
            // Projectile.Type (cs 795008): NORMAL, ONLY_LOGIC and ONLY_GRAPHIC, the two halves of a skin.
            launch_type: match (allocated, only_graphic) {
                (None, _) => 0,
                (Some(_), false) => 1,
                (Some(_), true) => 2,
            },
            key: data.key.to_string(),
        });
        self.set_up_shot(id, &start, &target)?;
        if managed && data.base.managed {
            if let Some(owner) = owner {
                let own = ObjectPtr::new(self, id);
                self.managed_shots(owner).push(own);
            }
        }
        Some(id)
    }

    /// _InitInline 29E4678.
    fn set_up_shot(&mut self, id: InstanceId, start: &Aim, target: &Aim) -> Option<()> {
        let class = self.shot(id).data.class.clone();
        class.init(self, id);
        let life = class.life(self, id);
        self.shot_mut(id).life = life;
        let limit = class.limit(self, id);
        self.shot_mut(id).limit = limit;
        let keep = class.keep(self, id);
        self.shot_mut(id).keep = keep;
        self.trace_target(id, target);
        self.each_part(id, |battle, class, me| {
            let uid = battle.next_unique_id();
            battle.shot_mut(id).parts[me.index].uid = uid;
            class.init(battle, me, start, target);
        });
        // Movement may have refused a live target mount. Never give birth from a stale pose.
        self.game()?.checked_result().ok()?;
        let shot = self.shot_mut(id);
        shot.ready = true;
        // _InitOuterAdjustableSettings 29E5F7C: nobody slows what does not move by itself, whatever it says.
        let moves = shot
            .movement
            .is_some_and(|at| shot.parts[at].class.adjustable() == Some(true));
        let base = &shot.data.base;
        shot.adjustable = moves && base.adjustable.unwrap_or(base.main.is_some());
        shot.eliminatable = base.eliminatable.unwrap_or(shot.adjustable);
        let (key, most) = (base.delay_key.clone(), base.delay);
        let board = shot.payload.board.clone();
        let most = match key {
            Some(key) => self.board(Some(&board)).number(&key).unwrap_or(most),
            None => most,
        };
        // 29E6084: one below zero is zero.
        let delay = if most <= EPS {
            0.
        } else {
            // 29E4948: normal replay uses trivial; ArkHook redirects manual mode's imp here too.
            self.random_trivial().range_float(0., most)
        };
        if delay <= EPS {
            self.shot_born(id);
            return Some(());
        }
        // 29E4AA0: its object is off until then.
        let host = self.shot(id).host;
        self.places.show(id, false);
        self.set_coroutine_host_active(host, false);
        // AsyncUtil.InvokeFixedDelayGlobal: recycling does not cancel it. Native asks nothing when it comes, and
        // so it would give birth to whatever the pool has made of the object since; here one that was interrupted
        // before its birth is not born.
        let own = ObjectPtr::new(self, id);
        self.invoke_async_fixed_seconds(
            None,
            move |battle| {
                if let Some(id) = own.lock(battle) {
                    battle.places.show(id, true);
                    battle.set_coroutine_host_active(host, true);
                    battle.shot_born(id);
                }
            },
            delay,
        );
        Some(())
    }
    /// AsyncUtil.InvokeAsyncFixedSeconds on a projectile, which takes the wait with it.
    pub(crate) fn shot_after(
        &mut self,
        id: InstanceId,
        seconds: f32,
        call: impl FnOnce(&mut Self, InstanceId)
        + Clone
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe
        + 'static,
    ) -> CoroutineId {
        let own = ObjectPtr::new(self, id);
        self.invoke_async_fixed_seconds(
            Some(self.shot(id).host),
            move |battle| {
                if let Some(id) = own.lock(battle) {
                    call(battle, id);
                }
            },
            seconds,
        )
    }

    /// OnProjectileBorn 29EB028.
    fn shot_born(&mut self, id: InstanceId) {
        self.shot(id).data.class.clone().born(self, id);
    }
    pub(crate) fn common_shot_born(&mut self, id: InstanceId) {
        self.born(id, |battle, id| {
            // 29E49C4/29EB0D8: the delay has elapsed, but born actions have not run yet.
            if let Some((main, index)) = battle
                .shot(id)
                .data
                .base
                .main
                .clone()
                .zip(battle.game().unwrap().run.effects.clone())
            {
                index.create(battle, &main, battle.shot_source(id), None, false);
            }
            battle.run_shot_actions(id, ProjectileEvent::Born, None);
            if let Some(source) = battle
                .shot_source(id)
                .filter(|_| !battle.shot(id).only_graphic)
            {
                let given = Layer {
                    projectile: Some(ObjectPtr::new(battle, id)),
                    ..Layer::default()
                };
                battle.raise(BuffEvent::ProjectileBorn, source, given);
            }
            battle.each_part(id, |battle, class, me| class.born(battle, me));
        });
    }

    /// ActionController.Init 29E44B4, or InitFromProjectile 29E586C, which takes the lists as they are now.
    fn payload_of(&mut self, from: &Origin, own_board: bool) -> Payload {
        let mut payload = match from {
            Origin::Ability(a) | Origin::Unit(_, a) => Payload {
                board: self.ability(a).board.clone(),
                buffs: self.active_buffs(a).to_vec(),
                attachments: self.attachments(a),
                actions: ProjectileEvent::ALL
                    .map(|event| self.shot_actions(a, event as u8).unwrap_or_default()),
                given: Default::default(),
                closing: Default::default(),
                times: 0,
            },
            Origin::Projectile(id) => Payload {
                given: Default::default(),
                closing: Default::default(),
                times: 0,
                ..self.shot(*id).payload.clone()
            },
        };
        if own_board {
            payload.board = self.copy_board(&payload.board);
        }
        payload
    }
    pub(crate) fn copy_board(&mut self, board: &BoardRef) -> BoardRef {
        let copy = self.board(Some(board)).clone();
        self.boards.insert(copy)
    }

    /// OnRecycle 29E3AB8. The object keeps what it was until the frame is over.
    pub(super) fn recycle_shot(&mut self, id: InstanceId) {
        let uid = self.instance_uid(id);
        self.record(Event::ProjRecycle { uid });
        self.unwatch_shot(id);
        self.shot_mut(id).shared_board = None; // OnRecycle 29E3B18.
        self.set_coroutine_host_active(self.shot(id).host, false);
        let shot = self.shot(id);
        let (key, spare) = (
            shot.data.key.clone(),
            Spare {
                parts: shot.parts.clone(),
                own: shot.own.clone(),
                missed: shot.missed,
                host: shot.host,
            },
        );
        self.leave_spare(key, spare);
        self.recycle_projectile(id);
    }
}
