//! The two that pull an enemy along the ground. No shipped projectile has them, so these are made for it.
use super::super::projectile_rule_tests::{attached, field, link, piercing};
use super::super::projectile_tests::{fire, made};
use super::*;
use crate::engine::projectile::ProjectilePart;
use crate::engine::{BuffEvent, Forces, UnitClass};
use crate::entity::AbilityRef;
use crate::parts::projectile::class::Lasso;
use crate::parts::projectile::pull::{Net, Part, PullsTarget};
use crate::parts::unit::enemy::EnemyClass;

/// `pullForces` of gamedata_const.json.
fn forces() -> Forces {
    Forces {
        levels: vec![0., 2., 10., 40., 42., 44., 46.],
        zero: 3,
    }
}
fn pulls(offset: f32) -> Arc<dyn ProjectilePart> {
    Arc::new(PullsTarget {
        offset,
        duration: 0.5,
        forces: forces(),
    })
}

/// Says from where and how strongly something begins to pull it, and when that lets it go.
#[derive(Debug)]
struct Dragged(Log);
impl UnitClass for Dragged {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn begin_pull(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        source: ObjectPtr,
        way: Vec2,
        force: f32,
    ) -> bool {
        self.0
            .say(format!("begin{:?}*{force}", (round4(way.0), round4(way.1))));
        EnemyClass.begin_pull(b, id, source, way, force)
    }
    fn end_pull(&self, b: &mut BattleController, id: InstanceId, source: ObjectPtr) {
        self.0.say("end".into());
        EnemyClass.end_pull(b, id, source);
    }
}

/// Spot at (2,2), who looks to the right, his ability, and an enemy at x = 3.4, before the wall. They tell what each step brings.
struct Scene {
    b: BattleController,
    a: AbilityRef,
    spot: InstanceId,
    id: InstanceId,
    log: Log,
}
impl Scene {
    fn new(shot: &Arc<crate::entity::ProjectileData>) -> Self {
        let (mut b, a, [id, ..]) = field(shot.clone());
        b.set_position(id, (3.4, 2.));
        let spot = b.ability_owner(&a);
        let log = Log::default();
        b.unit_mut(id).class = Arc::new(Dragged(log.clone()));
        for (event, word) in [
            (BuffEvent::MakeEnemyUnbalanced, "52"),
            (BuffEvent::EndPulling, "53"),
        ] {
            let log = log.clone();
            does(&mut b, spot, event, move |b, given| {
                assert_eq!(given.target, Some(id));
                log.say(format!("{word}:{:?}", state(b, id)));
            });
        }
        Self {
            b,
            a,
            spot,
            id,
            log,
        }
    }
    /// What `steps` bring, each with its number.
    fn run(&mut self, steps: usize) -> Vec<(usize, String)> {
        let told = (1..=steps).map(|step| {
            run_for(&mut self.b, 1);
            (step, self.log.take())
        });
        told.filter(|(_, told)| !told.is_empty()).collect()
    }
    /// The steps until something is told, and that.
    fn next(&mut self) -> (usize, String) {
        let told = (1..99).find_map(|step| {
            run_for(&mut self.b, 1);
            Some((step, self.log.take())).filter(|told| !told.1.is_empty())
        });
        told.expect("something happens")
    }
    fn x(&self) -> f32 {
        self.b.enemy(self.id).map_position().0
    }
}

/// 2EB6A54, 2EB7138, 2EB6CEC, 2B814F0, 2B81C74: from the step after the hit it pulls to the place before its owner,
/// there it only holds, and the end of the link lets go once, in whose step the enemy moves by itself again.
#[test]
fn a_shot_pulls_whom_it_hits_until_its_link_ends() {
    let lasso = Lasso {
        base: link(1., false),
        keeps_after_switch: false,
    };
    let shot = Arc::new(made("test", lasso, vec![attached(), pulls(0.8)]));
    let mut scene = Scene::new(&shot);
    fire(&mut scene.b, &scene.a, &shot, scene.id);
    let told = scene.run(3);
    let begun = "begin(1.0, 0.0)*40 52:Unbalance";
    assert_eq!(told, [(2, begun.into())]);
    let mut last = 3.4;
    while scene.x() - 2.8 > 0.05 {
        assert!(scene.x() < last, "{} {last}", scene.x());
        last = scene.x();
        assert!(scene.run(1).is_empty());
    }
    assert_eq!(scene.next().1, "end 53:Move");
    assert!((scene.x() - 2.8).abs() <= 0.06, "{}", scene.x());
    assert_eq!(scene.b.enemy(scene.id).forced.pulls, []);
    assert_eq!(scene.run(9), []);
}

/// 2B8198C: a shot without a link ends without a word, and one that is gone pulls nobody.
#[test]
fn a_pull_ends_with_the_shot_that_it_is_from() {
    let shot = Arc::new(made("test", piercing(0.3), vec![pulls(0.)]));
    let mut scene = Scene::new(&shot);
    let own = fire(&mut scene.b, &scene.a, &shot, scene.id);
    let ptr = ObjectPtr::new(&scene.b, own);
    scene.b.hit_with(own, scene.id, true);
    assert_eq!(scene.run(3).len(), 1);
    assert_eq!(scene.b.enemy(scene.id).forced.pulls, [ptr]);
    advance_until(&mut scene.b, |b| ptr.lock(b).is_none());
    let told = scene.run(8);
    assert_eq!(told, []);
    assert_ne!(state(&scene.b, scene.id), EnemyState::Unbalance);
    assert_eq!(scene.b.enemy(scene.id).forced.pulls, []);
}

/// 29DEE80, 29E1BD0, 29DFB34, 29DF8C8, 29DF3DC: to the target of the ability, then on to its owner, and half as long
/// for one that is too heavy. The enemy hears of two beginnings of the one source and of one end.
#[test]
fn a_net_pulls_to_the_target_and_then_to_its_owner() {
    let net = |level| Net {
        base: link(1., true),
        prefix: String::new(),
        level,
        parts: [
            Part {
                time: 0.6,
                ends: false,
            },
            Part {
                time: 2.,
                ends: true,
            },
        ],
        keeps_place: true,
        offset: 0.8,
        most_random: 0.1,
        forces: forces(),
    };
    let cast = |level| {
        let shot = Arc::new(made("test", net(level), vec![attached()]));
        let mut scene = Scene::new(&shot);
        let target = ObjectPtr::new(&scene.b, scene.id);
        let cast = &mut scene.b.ability_mut(&scene.a).cast;
        (cast.point, cast.targets) = ((3.1, 2.), vec![target]);
        let before = scene.b.clone();
        let own = fire(&mut scene.b, &scene.a, &shot, scene.id);
        assert_eq!(drawn(&before, &scene.b), 1);
        let more = before.clone().random_imp().value() * 0.1;
        (scene, own, 2.8 + more)
    };

    let (mut scene, _, end) = cast(1);
    let told = scene.run(17);
    assert_eq!(told, [(2, "begin(1.0, 0.0)*42 52:Unbalance".into())]);
    assert!((scene.x() - 3.1).abs() <= 0.06, "{}", scene.x());
    assert_eq!(scene.next().1, "begin(1.0, 0.0)*42 52:Unbalance");
    // It has been stopped at the first place, and the second pull stops it again (29DF940, 29E1FBC). Its beginning
    // keeps the enemy unbalanced for a while (2B81464).
    assert_eq!(scene.next().1, "end 53:Unbalance");
    assert_eq!(scene.b.enemy(scene.id).forced.velocity, (0., 0.));
    assert!((scene.x() - end).abs() <= 0.06, "{} {end}", scene.x());
    assert_eq!(scene.run(9), []);

    // The force of two levels less, for .3 instead of .6 seconds.
    let (mut scene, ..) = cast(-2);
    let told = scene.run(20);
    assert_eq!(told[0], (2, "begin(1.0, 0.0)*2 52:Unbalance".into()));
    assert_eq!(told[1].0, 2 + 9, "{told:?}");
    // One without any force lets go in the step in which it would begin (29E1E94, 29DF580).
    let (mut scene, own, _) = cast(-3);
    let own = ObjectPtr::new(&scene.b, own);
    assert_eq!(scene.run(4), [(1, "end 53:Combat".into())]);
    assert!(
        own.lock(&scene.b)
            .is_none_or(|own| scene.b.shot(own).stopped)
    );
}

/// 29E1BD0, 2B8198C: whoever has cast it is gone, and so is what pulls by it.
#[test]
fn a_net_lets_go_when_its_owner_dies() {
    let lasso = Lasso {
        base: link(5., false),
        keeps_after_switch: false,
    };
    let shot = Arc::new(made("test", lasso, vec![attached(), pulls(0.5)]));
    let mut scene = Scene::new(&shot);
    fire(&mut scene.b, &scene.a, &shot, scene.id);
    scene.run(4);
    scene.b.suicide(scene.spot, false, true);
    let words: Vec<_> = scene.run(6).into_iter().map(|(_, told)| told).collect();
    assert_eq!(words, ["end"]);
    assert_eq!(scene.b.enemy(scene.id).forced.pulls, []);
}
