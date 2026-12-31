//! What loads once loads for good: the lines that `examples/support_census.rs` prints for what loads, as
//! they were before the framework of P5X. A change may only add to them.
use crate::common::{MIRROR, PREFABS};
use arknights_sim::stage::{GridPosition, Input, Member, Module, Operation, Run, Stage};

/// The lines that `load` refuses.
fn lost(lines: &str, load: impl Fn(&str) -> bool) -> Vec<&str> {
    lines.lines().filter(|line| !load(line)).collect()
}

/// `<character> E<phase> L<level> P<potential> skill <index> <level> module <None or Some("<id> <level>")>`
fn build(line: &str) -> Member {
    let words = line.split(|c: char| " \"()".contains(c));
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    let (build, module) = words.split_at(8);
    let [
        character,
        phase,
        level,
        potential,
        "skill",
        skill,
        skill_level,
        "module",
    ] = build
    else {
        panic!("{line}");
    };
    let number = |word: &str| word.parse::<i32>().unwrap();
    let after = |word: &str, prefix| number(word.strip_prefix(prefix).unwrap());
    Member {
        card: 1,
        character: (*character).into(),
        phase: after(phase, "E") as usize,
        level: after(level, "L"),
        favor: 0,
        potential: after(potential, "P") as u32,
        skill: number(skill),
        skill_level: number(skill_level),
        skin: None,
        module: match module {
            ["None"] => None,
            ["Some", id, level] => Some(Module {
                id: (*id).into(),
                level: number(level),
            }),
            _ => panic!("{line}"),
        },
    }
}

#[test]
fn every_stage_of_the_baseline_loads() {
    let lost = lost(include_str!("../baseline/stages.txt"), |line| {
        let id = line.strip_prefix("stage ").unwrap();
        Stage::load(&MIRROR, id, &PREFABS).is_ok()
    });
    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn main_00_06_loads_with_a_blocking_cleared_story() {
    Stage::load(&MIRROR, "main_00-06", &PREFABS).unwrap();
}

#[test]
fn every_enemy_of_the_baseline_is_admitted() {
    let lost = lost(include_str!("../baseline/enemies.txt"), |line| {
        let key = line.strip_prefix("admitted ").unwrap();
        PREFABS.admit_enemy(key).is_ok()
    });
    assert!(lost.is_empty(), "{lost:#?}");
}

#[test]
fn every_operator_of_the_baseline_loads() {
    let lost = lost(include_str!("../baseline/operators.txt"), |line| {
        let member = build(line);
        // Two on the ground, two above it.
        [(1, 1), (2, 2), (2, 1), (3, 3)].iter().any(|&(row, col)| {
            let input = Input {
                squad: vec![member.clone()],
                operations: vec![Operation {
                    stamp: 1f32.to_bits(),
                    op: 0,
                    card: 1,
                    tile: GridPosition { row, col },
                    direction: 1,
                }],
            };
            Run::load(&MIRROR, "main_00-01", &PREFABS, &input).is_ok()
        })
    });
    assert!(lost.is_empty(), "{lost:#?}");
}
