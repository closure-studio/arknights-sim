use super::*;
use crate::engine::BuffEvent;
use crate::engine::Fp;
use crate::engine::context::Layer;
use crate::engine::{BoardRef, action::FROM_PROJECTILE};
use crate::entity::{AbilityPtr, AbilityRef, Body, Effects, Shot};
use crate::math::{EPS, round4};

#[derive(Clone)]
pub(super) struct Projectile {
    ability: AbilityPtr,
    source: ObjectPtr,
    target: ObjectPtr,
    board: BoardRef,
    effects: Effects,
    missed: bool,
    speed: f32,
    arc: Option<ArcMotion>,
    position: [f32; 3],
    destination: [f32; 3],
    time: Fp,
    lifetime: Fp,
}
#[derive(Clone, Copy)]
struct ArcMotion {
    velocity: f32,
    gravity: f32,
    descending: bool,
}

fn xy_squared([x, y, _]: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = x - b[0];
    let dy = y - b[1];
    dx * dx + dy * dy
}

impl ArcMotion {
    // ParacurveMovement.OnInit (2EEDDB0, 2EEDFA4): unrounded mount positions.
    fn new(shot: &Shot, start: [f32; 3], end: [f32; 3]) -> Option<Self> {
        let arc = shot.arc?;
        let distance = xy_squared(start, end).sqrt();
        let raise = if distance > arc.threshold + EPS {
            arc.raise
        } else {
            0.
        };
        let t = distance / shot.speed;
        let gravity = if t < 0.05 {
            0.
        } else {
            let drop = (raise - start[2] + end[2]).max(0.);
            2. * (raise + drop + 2. * (raise * drop).sqrt()) / (t * t)
        };
        Some(Self {
            velocity: (2. * raise * gravity).sqrt(),
            gravity,
            descending: false,
        })
    }

    // 2EEF164, 2EEF3A4, 2EEF54C: retime the descent before updating velocity.
    fn advance(&mut self, [x, y, z]: [f32; 3], end: [f32; 3], speed: f32, dt: f32) -> f32 {
        self.descending |= self.velocity <= 0.;
        let dz = self.velocity * dt;
        let z = if self.descending && (end[2] - z).abs() <= dz.abs() {
            end[2]
        } else {
            z - dz
        };
        if self.descending {
            let t = (xy_squared([x, y, z], end).sqrt() / speed).max(0.01);
            self.gravity = 2. * (end[2] - z + t * self.velocity) / (t * t);
        }
        self.velocity -= dt * self.gravity;
        z
    }
}
impl Projectile {
    // ParacurveMovement (2EEF070) advances and checks XY; AdvancedMovement (2ED0768) uses XYZ.
    fn distance_squared(&self) -> f32 {
        let d = xy_squared(self.position, self.destination);
        let dz = self.destination[2] - self.position[2];
        if self.arc.is_none() { d + dz * dz } else { d }
    }

    fn next_position(&mut self, h: f32) -> [f32; 3] {
        let end = self.destination;
        let length = self.distance_squared().sqrt();
        let step = |i: usize| {
            let pos = self.position[i];
            if length <= h * self.speed {
                end[i]
            } else if length > EPS {
                pos + ((end[i] - pos) / length * h) * self.speed
            } else {
                pos
            }
        };
        let (x, y) = (step(0), step(1));
        let z = match &mut self.arc {
            Some(arc) => arc.advance([x, y, self.position[2]], end, self.speed, h),
            None => step(2),
        };
        [x, y, z]
    }
}
impl BattleController {
    pub(crate) fn root_position(&self, id: InstanceId) -> [f32; 3] {
        if self.is_enemy(id) {
            let (x, y) = self.enemy(id).map_position();
            [x, y, 0.]
        } else {
            let c = self.character(id);
            let (x, y) = c.tile.center();
            [x, y, -c.height]
        }
    }
    // MountPoint.mapPositionV3 (29D32A8 → 296F394) goes through world space.
    fn mount(&self, id: InstanceId, [mut dx, mut dy, dz]: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.root_position(id);
        if self.is_enemy(id) {
            let holder = self.enemy(id).holder;
            dx += holder.0;
            dy += holder.1;
        }
        let (a, b) = self.game().unwrap().stage().map.anchor();
        [(dx + x) + a - a, (dy + y) + b - b, dz + z]
    }
    fn hit_point(&self, id: InstanceId) -> [f32; 3] {
        let unit = self.unit(id);
        let Body { graphic, hit, .. } = unit.body.unwrap();
        let pose = unit.pose();
        self.mount(id, graphic.point(hit[usize::from(pose.back)], pose))
    }
    /// Whoever has launched this projectile, and whom it follows.
    pub(in crate::engine) fn shot_ends(&self, id: InstanceId) -> (ObjectPtr, ObjectPtr) {
        let Payload::Projectile(p) = &self.object_manager.instances[id.0].payload else {
            unreachable!("only a projectile is one in a snapshot")
        };
        (p.source, p.target)
    }
    pub(crate) fn shot_missed(&self, id: InstanceId) -> bool {
        matches!(&self.object_manager.instances[id.0].payload, Payload::Projectile(p) if p.missed)
    }
    pub(crate) fn launch(
        &mut self,
        a: &AbilityRef,
        target: InstanceId,
        shot: &Shot,
        effects: Effects,
    ) {
        let owner = self.ability_owner(a);
        let source = self.instance_uid(owner);
        let unit = self.unit(owner);
        let point = unit
            .playback
            .as_ref()
            .and_then(|play| Some(play.clip.muzzle.as_ref()?.point(play.elapsed, unit.pose())));
        let muzzle = self.mount(owner, point.unwrap_or([0.; 3]));
        let position = muzzle.map(round4);
        let destination = self.hit_point(target);
        let p = Projectile {
            ability: AbilityPtr::new(self, a),
            source: ObjectPtr::new(self, owner),
            target: ObjectPtr::new(self, target),
            board: self.ability(a).board.clone(),
            missed: self.ability(a).missed,
            effects,
            speed: shot.speed,
            arc: ArcMotion::new(shot, muzzle, destination),
            position,
            destination,
            time: Fp::from(0),
            lifetime: shot.lifetime,
        };
        let id = self.allocate(PlayerSide::Default, None);
        let uid = self.instance_uid(id);
        self.record(Event::Allocate { uid });
        self.born(id, |b, id| {
            b.object_manager.instances[id.0].payload = Payload::Projectile(p)
        });
        if self.trace().is_some() {
            self.record(Event::Launch {
                uid,
                source,
                key: shot.key.to_string(),
            });
        }
        // Projectile.OnProjectileBorn 29EB14C.
        let given = Layer {
            projectile: Some(ObjectPtr::new(self, id)),
            ..Layer::default()
        };
        self.raise(BuffEvent::ProjectileBorn, owner, given);
    }
    pub(super) fn fly(&mut self, id: InstanceId, mut p: Projectile, dt: Fp) {
        let uid = self.instance_uid(id);
        p.time = p.time + dt;
        let time = p.time.raw_value();
        let target = p.target.lock(self);
        // OnTick asks this before the movement (29E7094): it does not move in the step in which its
        // time is over, even if it would arrive in it.
        let over = p.time >= p.lifetime;
        if over {
            self.record(Event::ProjStop { uid });
        } else {
            if let Some(t) = target {
                p.destination = self.hit_point(t);
            }
            p.position = p.next_position(dt.as_float()).map(round4);
            if p.distance_squared() > 0.1 * 0.1 {
                let position = (p.position[0].to_bits(), p.position[1].to_bits());
                self.object_manager.instances[id.0].payload = Payload::Projectile(p);
                self.record(Event::Fly {
                    uid,
                    time,
                    position,
                });
                return;
            }
            self.record(Event::ProjReached { uid });
        }
        // Wherever it is (29EB4B4, 29EC6F4; 40-p51-a battle 4, seq 782992-783009).
        let hit = target.filter(|&t| self.alive(t));
        if let Some(t) = hit {
            // A source that is no object any more is null, whose UID is 0.
            let source = p.source.lock(self);
            let layer = Layer {
                ability: p.ability.lock(self).cloned(),
                source: Some(p.source),
                target: Some(ObjectPtr::new(self, t)),
                projectile: Some(ObjectPtr::new(self, id)),
                main_target: target,
                ..Layer::default()
            };
            // Projectile.OnHitTarget 29EBE5C, before its actions.
            if let Some(source) = source {
                self.raise(BuffEvent::ProjectileHitTarget, source, layer.clone());
            }
            self.within(
                |top| *top = layer,
                |battle| {
                    battle.apply_attachments(&p.effects.attachments, t, source, &p.board);
                    for data in p.effects.buffs.iter() {
                        if !p.missed || !data.damage_missable {
                            battle.new_buff_from_boards(t, source, data, &p.board, None);
                        }
                    }
                    if let Some(list) = &p.effects.actions {
                        let mut snapshot = battle.snapshot();
                        battle.run_actions(list, Some(&p.board), FROM_PROJECTILE, &mut snapshot);
                    }
                },
            );
        }
        let impact = hit.map(|t| Event::Impact {
            uid,
            target: self.instance_uid(t),
            force: 1,
            result: 1,
        });
        if over {
            // The hit stops it once more (29E24FC), and its movement reaches the end last (29DD6EC).
            if let Some(impact) = impact {
                self.record(Event::ProjStop { uid });
                self.record(impact);
            }
            self.record(Event::ProjReached { uid });
            self.record(Event::ProjRecycle { uid });
        } else {
            self.record(Event::ProjStop { uid });
            self.record(Event::ProjRecycle { uid });
            if let Some(impact) = impact {
                self.record(impact);
            }
        }
        self.recycle_slot(id);
        self.record(Event::FlyEnd { uid, time });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::battle::ability_tests::{MAIN_01_01, captured_battle};
    use crate::entity::Pose;

    // Replay the step on a copy with the target sampled by P3, before round4 hides low bits.
    fn before_rounding(b: &mut BattleController, frame: u32, uid: u32) -> [u32; 3] {
        let projectile = |battle: &BattleController| {
            battle
                .object_manager
                .instances
                .iter()
                .find_map(|o| match &o.payload {
                    Payload::Projectile(p) if o.instance_uid() == uid => Some(p.clone()),
                    _ => None,
                })
                .unwrap()
        };
        while b.fixed_frame_cnt() < frame - 1 {
            b.on_tick(|_, _| {});
        }
        let mut p = projectile(b);
        b.on_tick(|_, _| {});
        p.destination = projectile(b).destination;
        p.next_position(b.delta_play_time()).map(f32::to_bits)
    }

    #[test]
    fn raised_left_arrow() {
        let mut b = captured_battle(MAIN_01_01);
        // 41-p51-b battle 2, F4086 and F4088, UID 479: rise and retimed descent.
        assert_eq!(
            before_rounding(&mut b, 4086, 479),
            [1084899907, 1068829025, 3208876400]
        );
        assert_eq!(
            before_rounding(&mut b, 4088, 479),
            [1084472800, 1065940993, 3205292191]
        );
    }

    #[test]
    fn short_mocock_shot() {
        // 41-p51-b battle 2, F2687, UID 397: below the raise threshold, targeting a skin.
        assert_eq!(
            before_rounding(&mut captured_battle(MAIN_01_01), 2687, 397),
            [1084025522, 1079030772, 3197237101]
        );
    }

    #[test]
    fn flipped_muzzle() {
        // 41-p51-b battle 2, F4595, UID 504: back face, left.
        assert_eq!(
            before_rounding(&mut captured_battle(MAIN_01_01), 4595, 504),
            [1084855828, 1075786062, 3208339801]
        );
    }

    /// 94-p56c battle 3: the 16 molotovs that hit Meteor on (3,3) while she faced right end at
    /// x = 2.97 (impacts 1721818-2133441). To the left her FaceSwitcher moves the other way, as in the
    /// launch of 94-p56c battle 4 (seq 2475249). Her back has the point 2 ulp above that of her front.
    #[test]
    fn the_point_of_a_hit_follows_the_face_and_the_side() {
        let mut b = captured_battle(include_str!(
            "../../../tests/references/94-p56c.4.wk_armor_2.trace"
        ));
        while b.fixed_frame_cnt() < 1445 {
            b.on_tick(|_, _| {});
        }
        let found = b.operators().find(|&(id, _)| b.instance_uid(id) == 580);
        let id = found.unwrap().0;
        let baked = b.unit(id).body.unwrap().hit;
        assert_eq!(
            baked.map(|[_, y, _]| y.to_bits()),
            [0x3fd8_2d86, 0x3fd8_2d88]
        );
        let (x, _) = b.character(id).tile.center();
        let at = |b: &mut BattleController, back, left| {
            let unit = b.unit_mut(id);
            (unit.back, unit.left) = (back, left);
            b.hit_point(id)
        };
        let [right, left] = [false, true].map(|left| at(&mut b, false, left));
        assert_eq!([right, left].map(|[at, ..]| round4(at - x)), [-0.03, 0.03]);
        // Hers alone lies off the plane of the graphic, 0.0963 behind it, which a turn of 180° about y
        // brings before it (26B0C94-B8). The camera sees it lower by 0.026 then.
        assert_eq!(
            [0, 1].map(|i| round4([right, left][i][1] - right[1])),
            [0., -0.026]
        );
        // On her tile those 2 ulp are rounded away, so here the two points lie further apart.
        b.unit_mut(id).body.as_mut().unwrap().hit = [[0., 1., 0.], [0., 2., 0.]];
        let [front, back] = [false, true].map(|back| at(&mut b, back, false));
        assert!(back[1] > front[1] + 0.1);
    }

    const TURN: &str = include_str!("../../../tests/references/95-p56d.2.main_04-02.trace");

    fn found(b: &BattleController, uid: u32) -> InstanceId {
        let mut units = b.units().map(|(id, _)| id);
        units.find(|&id| b.instance_uid(id) == uid).unwrap()
    }
    /// 95-p56d battle 2, where Meteor (84) turns from right to left at F1312, with her back shown.
    fn turning(frame: u32) -> (BattleController, InstanceId) {
        let mut b = captured_battle(TURN);
        while b.fixed_frame_cnt() < frame {
            b.on_tick(|_, _| {});
        }
        let id = found(&b, 84);
        (b, id)
    }

    /// What the shots 91 and, at F1433, 96 aim at (aim56 of 95-p56d battle 2). Specter turns under a
    /// shot too (12, battle 0): her point is in the axis but for the roll of her skin.
    #[test]
    fn a_shot_follows_its_target_through_a_turn() {
        let (mut b, id) = turning(1311);
        for (frame, point) in [
            (1312, [0x407e_147b, 0x400e_09ba, 0xbf03_1812_u32]),
            (1313, [0x407d_0435, 0x400d_d88a, 0xbf04_6cd8]),
            (1314, [0x407c_7014, 0x400d_571a, 0xbf07_ed9c]),
            (1315, [0x4080_20c5, 0x400d_34bc, 0xbf08_dbb9]),
            (1316, [0x4080_51f4, 0x400c_ac99, 0xbf0c_8ae9]),
            (1317, [0x4080_d364, 0x400c_6288, 0xbf0e_8c0a]),
            (1433, [0x4080_f5c3, 0x400c_5fbe, 0xbf0e_9f60]),
        ] {
            while b.fixed_frame_cnt() < frame {
                b.on_tick(|_, _| {});
            }
            assert_eq!(b.hit_point(id).map(f32::to_bits), point, "{frame}");
        }
        let mut b = captured_battle(include_str!(
            "../../../tests/references/95-p56d.0.main_04-02.trace"
        ));
        for (frame, z) in [(1391, 0xbe7f_97d0_u32), (1392, 0xbe7f_97d1)] {
            while b.fixed_frame_cnt() < frame {
                b.on_tick(|_, _| {});
            }
            assert_eq!(b.hit_point(found(&b, 12))[2].to_bits(), z, "{frame}");
        }
    }

    #[test]
    fn a_muzzle_turns_and_a_point_in_the_axis_stays() {
        let (mut b, id) = turning(1314);
        let target = b.enemies().next().unwrap().0;
        let slot = b
            .channel(id, crate::engine::ability::Channel::Attack)
            .unwrap();
        let shot = b
            .ability(&slot)
            .class
            .concrete()
            .downcast_ref::<crate::parts::ability::attack::RangedAttack>()
            .unwrap()
            .shot
            .clone();
        let key = b.anim_key(&slot).unwrap();
        b.play_ability_clip(&slot, &key, 1.);
        let playback = b.unit_mut(id).playback.as_mut().unwrap();
        playback.elapsed = 0.5;
        let muzzle = playback.clip.muzzle.clone().unwrap();
        let root = b.root_position(id)[0];
        // She stands almost edge-on.
        let pose = b.unit(id).pose();
        let still = Pose { turn: None, ..pose };
        let beside = |pose| (muzzle.point(0.5, pose)[0]).abs();
        assert!(beside(still) > 0.16 && beside(pose) < 0.01);
        let expected = muzzle.point(0.5, pose)[0] + root;
        let count = b.object_manager.instances.len();
        b.launch(&slot, target, &shot, Effects::default());
        let Payload::Projectile(p) = &b.object_manager.instances[count].payload else {
            unreachable!("the shot is the newest object");
        };
        assert!((p.position[0] - expected).abs() < 2e-4);
        // 57-refs battle 0: the slime 155 turns at F3332 under the arrow 166, whose aim it does not
        // change, for its point is in the axis.
        let mut b = captured_battle(include_str!(
            "../../../tests/references/57-refs.0.main_01-01.trace"
        ));
        let mut turned = 0;
        while b.fixed_frame_cnt() < 3340 {
            b.on_tick(|_, _| {});
            if b.fixed_frame_cnt() < 3332 {
                continue;
            }
            let id = found(&b, 155);
            let body = b.unit(id).body.unwrap();
            let pose = b.unit(id).pose();
            turned += u32::from(pose.turn.is_some());
            let still = Pose { turn: None, ..pose };
            let points = [pose, still].map(|pose| body.graphic.point(body.hit[0], pose));
            assert_eq!(points[0], points[1]);
        }
        assert_eq!(turned, 6);
    }

    #[test]
    fn skin_roll() {
        // 19-sB battle 2, F387, UID 282: FaceSwitcher roll changes the launch point.
        let mut b = captured_battle(include_str!(
            "../../../tests/references/19-sB.2.main_01-09.trace"
        ));
        assert_eq!(
            before_rounding(&mut b, 387, 282),
            [1085526252, 1076575917, 3209082410]
        );
    }
}
