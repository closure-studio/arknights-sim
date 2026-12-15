use arknights_sim::{Battle, Deploy, Outcome, Replay, Scenario, batch};
use std::{fs, sync::LazyLock};

static STAGE: LazyLock<Scenario> = LazyLock::new(|| {
    Scenario::from_json(
        &fs::read("data/levels/obt/main/level_main_00-01.json").unwrap(),
        &fs::read("data/levels/enemydata/enemy_database.json").unwrap(),
    )
    .unwrap()
});

fn fixture() -> (&'static Scenario, Replay) {
    let job = serde_json::from_value(serde_json::json!({
        "seed":42,
        "squad":[
            {"id":"a","cost":5,"attack":120,"range":5,"interval":10,"crit_bps":5000},
            {"id":"b","cost":5,"attack":200,"range":2,"interval":30}
        ],
        "timeline":[
            {"frame":0,"deploy":{"slot":0,"row":1,"col":5}},
            {"frame":300,"deploy":{"slot":1,"row":4,"col":3}}
        ]
    }))
    .unwrap();
    (&STAGE, job)
}

#[test]
fn restore_replays_every_remaining_frame() {
    let (stage, job) = fixture();
    let mut battle = Battle::new(stage, job).unwrap();
    for _ in 0..167 {
        battle.step(&[]).unwrap();
    }
    let checkpoint = battle.snapshot();
    let mut tail = vec![];
    while battle.observe().result == Outcome::Running {
        tail.push(battle.step(&[]).unwrap().clone());
    }
    assert!(battle.step(&[]).is_err());
    battle.restore(&checkpoint);
    assert_eq!(battle.next_frame(), 167);
    for expected in tail {
        assert_eq!(battle.step(&[]).unwrap(), &expected);
    }
}

#[test]
fn invalid_frame_is_atomic_and_branches_are_independent() {
    let (stage, mut job) = fixture();
    job.timeline.clear();
    let initial = Battle::new(stage, job).unwrap();
    let mut branch = initial.snapshot();
    let d = Deploy {
        slot: 0,
        row: 1,
        col: 5,
    };
    let other = Deploy {
        slot: 1,
        row: 1,
        col: 5,
    };
    assert!(branch.step(&[d.clone(), other]).is_err());
    assert_eq!(branch.observe(), initial.observe());
    assert_eq!(branch.next_frame(), 0);
    branch.step(&[d]).unwrap();
    assert_eq!(branch.observe().deployed_slots(), &[0]);
    assert!(initial.observe().deployed_slots().is_empty());
    let empty = initial.run().unwrap();
    assert_eq!(empty.result, Outcome::Win);
    assert_eq!(empty.leaked, 11);
}

#[test]
fn seeded_rolls_and_isolated_jobs() {
    let (stage, job) = fixture();
    let mut other = job.clone();
    other.seed = 3;
    let hp = |job| {
        let mut battle = Battle::new(stage, job).unwrap();
        while battle.observe().spawned == 0 {
            battle.step(&[]).unwrap();
        }
        battle.observe().enemies[&1].hp
    };
    assert_eq!(hp(job.clone()) - hp(other), 120);
    let mut bad = job.clone();
    bad.timeline[0].deploy.row = 0;
    let results: Vec<_> = batch(stage, [job.clone(), bad, job]).collect();
    assert!(results[1].is_err());
    assert_eq!(results[0].as_ref().unwrap(), results[2].as_ref().unwrap());
}

#[test]
fn invalid_deployments() {
    let (stage, job) = fixture();
    for (row, col) in [(0, 0), (1, 5), (99, 99)] {
        let mut bad = job.clone();
        bad.timeline[1].deploy = Deploy { slot: 1, row, col };
        assert!(Battle::new(stage, bad).unwrap().run().is_err());
    }
    let mut expensive = job;
    expensive.squad[1].cost = 16;
    assert!(Battle::new(stage, expensive).unwrap().run().is_err());
}
