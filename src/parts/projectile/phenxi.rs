use super::read::Row;
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, ProjectilePart};
use crate::engine::{BattleController, Fp};
use crate::entity::{Aim, PartRef, ProjectileData, ProjectileEvent, States};
use crate::math::{EPS, Vec2, norm};
use crate::read::Result;
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
struct Phenxi(Arc<ProjectileData>);

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    Ok(Arc::new(Phenxi(r.launched("_projectileKey")?)))
}

#[derive(Clone, Default)]
struct Bombs {
    start: Vec2,
    end: Vec2,
    direction: Vec2,
    spacing: f32,
    index: i32,
    actions: ActionList,
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    let (x, y) = (a.0 - b.0, a.1 - b.1);
    (x * x + y * y).sqrt()
}

impl ProjectilePart for Phenxi {
    fn init_state(&self, own: &mut States) {
        own.add(Bombs::default());
    }

    // 2EB0BCC, 3018578. No shipped skin hooks the parent projectile.
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        // A pooled part still has the bombs of its last flight.
        *b.shot_part_mut(me) = Bombs::default();
        let point = |aim| b.aim_point(aim).ok().flatten().map(|[x, y, _]| (x, y));
        let (Some(start), Some(end)) = (point(start), point(target)) else {
            return;
        };
        let shot = b.shot(me.projectile);
        let board = b.board(Some(&shot.payload.board));
        let spacing = board.number("dist").unwrap_or(1.);
        if spacing <= EPS || distance(start, end) <= 0.05 + EPS {
            return;
        }
        let mut actions = shot.payload.actions[ProjectileEvent::HitObject as usize].clone();
        if let Some(a) = shot
            .ability
            .as_ref()
            .and_then(|a| a.lock(b))
            .filter(|a| b.ability(a).class.targets_tiles())
            .cloned()
        {
            let scale = Fp::from_float(board.number("atk_scale_2").unwrap_or(0.));
            actions = b.split_shot(&a, &actions, scale);
        }
        *b.shot_part_mut(me) = Bombs {
            start,
            end,
            direction: norm((end.0 - start.0, end.1 - start.1)),
            spacing,
            index: 1,
            actions,
        };
    }

    // 2EB1278 emits at most one per tick, even when several thresholds were crossed.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let bombs = b.shot_part::<Bombs>(me);
        let [x, y, _] = b.shot(me.projectile).position;
        let step = bombs.spacing * bombs.index as f32;
        if bombs.index == 0
            || distance((x, y), bombs.end) <= 0.05 + EPS
            || distance((x, y), bombs.start) < step - EPS
        {
            return;
        }
        let x = bombs.start.0 + bombs.direction.0 * step;
        let y = bombs.start.1 + bombs.direction.1 * step;
        let z = b.tile_point(GridPosition::from_vector_position(x, y))[2];
        let actions = bombs.actions.clone();
        // 2EB19E4–2EB1A10: inherit the payload before replacing the hit list.
        if let Some(child) = b.launch(Launch {
            data: &self.0,
            from: Origin::Projectile(me.projectile),
            start: Aim::None,
            target: Aim::Fixed([x, y, z]),
        }) {
            b.register_actions(child, ProjectileEvent::HitObject, &actions, false, false);
        }
        b.shot_part_mut::<Bombs>(me).index += 1;
    }
}

#[test]
fn b4_phenxi_emits_at_the_threshold_not_the_current_position() {
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_phenxi_s2")
        .unwrap();
    let (mut b, owner, _) = crate::engine::edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(a),
            start: Aim::Fixed([1., 1., 0.]),
            target: Aim::Fixed([5., 1., 0.]),
        })
        .unwrap();
    let (index, (_, part)) = data
        .parts
        .iter()
        .enumerate()
        .find(|(_, (name, _))| *name == "PhenxiS2Behaviour")
        .unwrap();
    let me = PartRef {
        projectile: id,
        index,
    };
    for (x, next) in [(1.9, 1), (2.4, 2)] {
        b.shot_mut(id).position[0] = x;
        part.tick(&mut b, me, Fp::default());
        assert_eq!(b.shot_part::<Bombs>(me).index, next);
    }
    let child = b
        .shots()
        .into_iter()
        .filter_map(|p| p.lock(&b))
        .find(|&id| b.shot(id).data.key.as_ref() == "projectile_chr_phenxi_s2_2")
        .unwrap();
    assert_eq!(&b.shot(child).position[..2], &[2., 1.]);
}

#[test]
fn b4_phenxi_forgets_the_last_flight_when_the_next_is_too_short() {
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_phenxi_s2")
        .unwrap();
    let (mut b, owner, _) = crate::engine::edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let mut parts = data.parts.iter();
    let index = parts
        .position(|(name, _)| *name == "PhenxiS2Behaviour")
        .unwrap();
    let bombs = |b: &BattleController| {
        let shots = b.shots().into_iter().filter_map(|p| p.lock(b));
        shots
            .filter(|&id| b.shot(id).data.key.as_ref() == "projectile_chr_phenxi_s2_2")
            .count()
    };
    for (start, end, more) in [(1., 5., 1), (7., 7., 0)] {
        let projectile = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed([start, 1., 0.]),
                target: Aim::Fixed([end, 1., 0.]),
            })
            .unwrap();
        let before = bombs(&b);
        b.shot_mut(projectile).position[0] = start + 1.4;
        let me = PartRef { projectile, index };
        data.parts[index].1.tick(&mut b, me, Fp::default());
        assert_eq!(bombs(&b) - before, more);
        b.stop_shot(projectile);
    }
}
