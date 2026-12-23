use super::ability_tests::{SPOT, load};
use super::side_tests::advance_until;
use super::*;
use crate::engine::Buff;
use crate::entity::Effect;

/// The draws of 55-a battle 3, bits of the value and whether the hit missed: seed 78182649, Spot
/// E1 L55 whose heals keep `spot_t_1` with a `prob` of 0.2 on him from F935 to F1711 (#701447 to
/// #782200).
const DRAWS: [(u32, bool); 38] = [
    (1049624946, false),
    (1055121514, false),
    (1061212173, false),
    (1063787352, false),
    (1032827630, true),
    (1065119773, false),
    (1065333766, false),
    (1057749474, false),
    (1052934621, false),
    (1045174409, true),
    (1053702694, false),
    (1015283059, true),
    (1062249312, false),
    (1062483626, false),
    (1048617847, false),
    (1059414791, false),
    (1062770134, false),
    (1057392273, false),
    (1042396262, true),
    (1061295761, false),
    (1063466956, false),
    (1042401745, true),
    (1030750931, true),
    (1015641844, true),
    (1055138766, false),
    (1058813119, false),
    (1061309495, false),
    (1045686397, false),
    (1016626524, true),
    (1062758995, false),
    (1063242822, false),
    (1058673309, false),
    (1060460339, false),
    (1059902916, false),
    (1060304054, false),
    (1050105895, false),
    (1061187265, false),
    (1060512858, false),
];

#[test]
fn the_hits_draw_the_values_of_the_capture_in_its_order() {
    let mut run = load("main_00-01", &[(SPOT, 300, (2, 2), 1)]);
    run.initial = run.cap;
    let mut b = BattleController::new(78182649);
    b.record_trace();
    b.start_game(Arc::new(run));
    advance_until(&mut b, |b| b.operators().count() == 1);
    let spot = b.operators().next().unwrap().0;
    let buff = Buff {
        key: "spot_t_1".into(),
        lifetime: None,
        modifiers: Vec::new(),
        flags: Vec::new(),
    };
    let evade = Effect::Evade {
        physical: true,
        arts: false,
        probability: Fp::from_float(0.2),
    };
    b.start_buff(spot, Some(spot), buff, Some(evade));
    let uid = b.instance_uid(spot);
    let hits = |b: &BattleController| {
        let mut hits: Vec<(u32, bool)> = Vec::new();
        let mut drawn = None;
        for r in b.trace().unwrap() {
            match r.event {
                Event::Draw { index, value, .. } => {
                    assert_eq!(index as usize, hits.len());
                    drawn = Some(value);
                }
                Event::Damage { uid: hit, .. } if hit == uid => {
                    hits.push((drawn.take().expect("no draw"), false));
                }
                Event::Cancel {
                    uid: hit, reason, ..
                } if hit == uid => {
                    assert_eq!(reason, 2);
                    hits.last_mut().unwrap().1 = true;
                }
                _ => {}
            }
        }
        hits
    };
    advance_until(&mut b, |b| hits(b).len() >= DRAWS.len());
    assert_eq!(hits(&b)[..DRAWS.len()], DRAWS);
}
