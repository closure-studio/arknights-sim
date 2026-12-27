use super::*;
use crate::engine::battle::node_tests::{act, run};
use crate::engine::{Arg, BattleEvent as E, Listener};
use serde_json::json;
use std::sync::Mutex;

#[test]
fn wiring_location_and_plugin_use_separate_live_pool_entries() {
    let (mut b, id) = crate::engine::battle::buff_tests::crowd();
    let log = Arc::new(Mutex::new(Vec::new()));
    let events = log.clone();
    let listen: Listener = Arc::new(move |_, (_, arg)| events.lock().unwrap().push(arg));
    b.events.listen(E::PredefinedLocation, false, &listen);
    b.events.listen(E::Plugin(2009), false, &listen);
    let plugin=act("BattleEventCenterEmitPluginEvt",json!({"_eventId":2009,"_strVal":"rest","_intVal":7,"_floatVal":0.,"_floatValFromBlackboard":true,"_floatValBlackboardKey":"by","_emitWithTarget":true,"_target":"TARGET"})).with("by",3.);
    let gain=act("GainToken",json!({"_rechargeTiming":"NORMAL","_getPlayerSideFromActionTargetType":false,"_targetType":"TARGET","_spiltTokenKey":false,"_effectKeys":[],"_extraLogKey":"","_extraAudioKey":""})).says("token_key","token");
    let count = b.hand(PlayerSide::Default).count();
    assert!(run(&mut b, id, 0, &[gain.clone(), plugin.clone()]));
    b.events.forget(E::Plugin(2009), &listen);
    assert!(run(
        &mut b,
        id,
        0,
        &[gain.but("_extraAudioKey", json!("sound")), plugin]
    ));
    assert_eq!(b.hand(PlayerSide::Default).count(), count);
    let loc = Arg::Location("token".into());
    assert_eq!(
        *log.lock().unwrap(),
        [
            loc.clone(),
            Arg::Plugin(
                "rest".into(),
                7,
                3.,
                Some(crate::engine::ObjectPtr::new(&b, id))
            ),
            loc
        ]
    );
}
#[test]
fn wiring_cooperation_loss_and_revive_are_side_specific() {
    use crate::engine::battle::{ability_tests, side_tests::start};
    use crate::{
        parts::mode::Cooperation,
        read::{Field, Log},
        stage::effects::{Effects, Input},
    };
    let input = ability_tests::input(&[
        ("char_284_spot", 300, (2, 2), 1),
        ("char_500_noirc", 640, (2, 3), 1),
    ]);
    let mut r = open(BattleInput::replay(&input, &StoryState::cleared(STAGE))).unwrap();
    r.operations.clear();
    let (a, c) = (PlayerSide::SideA, PlayerSide::SideB);
    r.current = a;
    r.squad[0].side = a;
    r.squad[1].side = c;
    let mut b = start(r);
    b.mode_state.add(Cooperation::default());
    let path =
        std::path::Path::new("tests/level_inputs/globalbuffs/cooperate_common_global_buff.json");
    let mut effects = Effects::default();
    Log::load(|log| {
        let v = log.json(path)?;
        effects.component(
            &DATA.0,
            &DATA.1,
            Input {
                key: "cooperate_common_global_buff".into(),
                ..Default::default()
            },
            Field::root(log, path, &v).object()?,
        )
    })
    .unwrap();
    b.add_global(effects.globals.remove(0), false);
    let log = Arc::new(Mutex::new(Vec::new()));
    for event in [E::LifeZero, E::Revive] {
        let out = log.clone();
        let cb: Listener = Arc::new(move |_, (_, arg)| out.lock().unwrap().push((event, arg)));
        b.events.listen(event, false, &cb);
    }
    let hp = b.game().unwrap().player(c).life_point;
    b.set_life_point(a, 0, true);
    b.tick_globals(Fp::from(100));
    assert_eq!(b.game().unwrap().player(c).life_point, hp);
    assert_eq!(
        *log.lock().unwrap(),
        [(E::LifeZero, Arg::Side(a)), (E::Revive, Arg::Side(a))]
    );
}
