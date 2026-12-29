use super::super::tests::{frames, managers, neighbours, node, run};
use super::*;
use crate::engine::BlackboardValue as V;
use serde_json::json;

const KEY: &str = "env_008_act29side_audio_type_switcher";
const OPEN: &str = "trap_portlexi[active]";

fn plan(board: &[(&str, f32)]) -> (B, Id, Id) {
    let board: Vec<_> = board.iter().map(|&(k, v)| (k, V::Number(v))).collect();
    neighbours(managers(KEY, &board).unwrap(), |run| {
        // They stand for two portals.
        for own in &mut run.squad {
            own.member.character = "trap_136_portlexi".into();
        }
    })
}
/// Each mood with the frames that it has lasted.
fn moods(b: &mut B, count: u32) -> Vec<(Mood, u32)> {
    let mut seen: Vec<(Mood, u32)> = Vec::new();
    for _ in 0..count {
        frames(b, 1);
        let mood = b.mood(KEY).unwrap();
        match seen.last_mut() {
            Some(last) if last.0 == mood => last.1 += 1,
            _ => seen.push((mood, 1)),
        }
    }
    seen
}

/// 282A90C, 282B2A0 and 282BD58: the entries count in their order. A stage without a mood takes a place among those that
/// say how long a mood lasts, and a new stage ends the wait of the last one.
#[test]
fn the_stages_follow_one_another_and_their_moods_fade() {
    use Mood::{Depressed, Enthusiastic, None};
    let stages = |[one, two, three]: [f32; 3]| {
        [
            ("none", 24.),
            ("enthusiastic", 2.),
            ("duration_audio_buff", one),
            ("depressed", 1.),
            ("duration_audio_buff", two),
            ("none", 1.),
            ("depressed", 1.),
            ("duration_audio_buff", three),
        ]
    };
    for (lasts, moods) in [
        (
            [1., 5., 0.5],
            vec![
                (Enthusiastic, 30),
                (None, 30),
                (Depressed, 30),
                (None, 30),
                (Depressed, 15),
            ],
        ),
        (
            [5., 0.5, 1.],
            vec![
                (Enthusiastic, 60),
                (Depressed, 15),
                (None, 45),
                (Depressed, 30),
            ],
        ),
        // It never ends without a duration.
        (
            [5., 1., 0.],
            vec![
                (Enthusiastic, 60),
                (Depressed, 30),
                (None, 30),
                (Depressed, 0),
            ],
        ),
    ] {
        let (mut b, ..) = plan(&stages(lasts));
        let copy = b.clone();
        let mut seen = self::moods(&mut b, 260);
        assert_eq!(seen.remove(0).0, None);
        let last = seen.pop().unwrap();
        match moods.last().unwrap() {
            (mood, 0) => {
                assert_eq!(last.0, *mood);
                assert_eq!(seen, moods[..moods.len() - 1]);
            }
            _ => {
                assert_eq!(last.0, None);
                assert_eq!(seen, moods);
            }
        }
        assert_eq!(copy.mood(KEY), Some(None));
    }
}

/// 282C150, 282C434 and 282C0C0 through the nodes of the boss.
#[test]
fn a_boss_takes_over_the_music() {
    use Mood::{Depressed, Enthusiastic, None};
    let (mut b, id, _) = plan(&[
        ("none", 24.),
        ("enthusiastic", 1.),
        ("duration_audio_buff", 9.),
    ]);
    let switch = "Act29SideSwitchCurretnAudioType";
    // The template has the node of the start and that of every later time.
    let by_boss = |start: bool| {
        let fields = [
            ("_switchToOposite", json!(!start)),
            ("_isTriggeredByBoss", json!(!start)),
            ("_isFirstTime", json!(start)),
        ];
        node("enemy_ltniak[switch_audiotype]", switch, &fields).unwrap()
    };
    let (first, other) = (by_boss(true), by_boss(false));
    let turn = node("trap_condtr[trigger_other_condtr_skill]", switch, &[]).unwrap();
    let mute = node("enemy_ltniak[end_audio_when_dead]", switch, &[]).unwrap();
    let is = |mood: &str| {
        let fields = [("_audioType", json!(mood))];
        let check = "Act29SideCheckCurrentAudioType";
        node("enemy_ltniak[stunned_mark]", check, &fields).unwrap()
    };
    let is = [is("None"), is("Enthusiastic"), is("Depressed")];
    let mood = |b: &mut B| {
        let held = is.each_ref().map(|list| run(b, id, list, &[]).0);
        let own = b.mood(KEY).unwrap();
        assert_eq!(held, [None, Enthusiastic, Depressed].map(|m| m == own));
        own
    };
    let long = |name: &str| {
        [
            ("duration", V::Number(1.)),
            ("type", V::String(name.into())),
        ]
    };
    // Turning nothing leaves nothing.
    assert!(run(&mut b, id, &turn, &[]).0);
    assert_eq!(mood(&mut b), None);
    let mut planned = b.clone();
    assert!(run(&mut b, id, &first, &long("depressed")).0);
    assert_eq!(moods(&mut b, 80), [(Depressed, 29), (None, 51)]);
    // The plan has nothing to say any more.
    assert_eq!(moods(&mut planned, 80).len(), 2);
    for then in [Enthusiastic, Depressed] {
        assert!(run(&mut b, id, &other, &long("")).0);
        assert_eq!(mood(&mut b), then);
    }
    assert!(run(&mut b, id, &turn, &[]).0);
    assert_eq!(mood(&mut b), Enthusiastic);
    // The next one is not the opposite of that, but of what a boss has asked for.
    assert!(run(&mut b, id, &other, &long("")).0);
    assert_eq!(mood(&mut b), Enthusiastic);
    assert!(run(&mut b, id, &mute, &[]).0);
    assert_eq!(moods(&mut b, 40), [(None, 40)]);
    // Without the environment each of them fails.
    b.remove_env(KEY);
    for list in [&first, &other, &turn, &mute].into_iter().chain(&is) {
        assert!(!run(&mut b, id, list, &long("depressed")).0);
    }
}

/// 282B8A8: whoever is born joins the row, of which one is open.
#[test]
fn portals_open_one_after_another() {
    let (mut b, one, other) = plan(&[("none", 9.), ("duration_portal_active", 1.)]);
    let open =
        |b: &B| [one, other].map(|id| b.enabled_buffs(id, OPEN, crate::engine::By::Anyone).count());
    let mut seen = Vec::new();
    for _ in 0..120 {
        frames(&mut b, 1);
        let now = open(&b);
        match seen.last_mut() {
            Some((last, count)) if *last == now => *count += 1,
            _ => seen.push((now, 1)),
        }
    }
    let turns: Vec<_> = seen
        .iter()
        .map(|(open, _)| open.iter().sum::<usize>())
        .collect();
    assert!(turns.iter().all(|&count| count == 1), "{seen:?}");
    assert!(
        seen[1..seen.len() - 1].iter().all(|row| row.1 == 30),
        "{seen:?}"
    );
    assert!(seen.len() >= 4, "{seen:?}");
    // The start of the battle opens the one whose turn it is.
    let at = open(&b);
    for id in [one, other] {
        b.remove_buffs(id, OPEN, None);
    }
    assert_eq!(open(&b), [0, 0]);
    b.emit(BattleEvent::GameStart, None, Arg::Nothing);
    assert_eq!(open(&b), [0, 0]);
    b.emit(BattleEvent::Playing, None, Arg::Nothing);
    assert_eq!(open(&b), at);
}

#[test]
fn first_portal_opens_after_the_wave_and_playing() {
    use super::super::tests::DATA;
    use crate::stage::{Run, prefab::shipped::LEVEL_INPUTS};
    use crate::trace::Event;
    let run = Run::load(&DATA, "act29side_08", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = B::new(0);
    b.record_trace();
    b.start_game(run.into());
    let trace = b.take_trace().unwrap();
    let mut rows = trace.iter().map(|r| &r.event);
    assert!(rows.any(|e| matches!(
        e,
        Event::Wave {
            completed: 0,
            state: 0
        }
    )));
    assert!(rows.any(|e| matches!(e, Event::State { from: 1, to: 2, .. })));
    assert!(rows.any(|e| matches!(e, Event::BuffNew {key, ..} if key == OPEN)));
}

#[test]
fn a_plan_must_have_numbers() {
    let board = [("none", V::String("9".into()))];
    let why = managers(KEY, &board).err().unwrap().to_string();
    assert!(why.contains("none"), "{why}");
}
