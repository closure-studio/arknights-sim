//! A paired card exists before the host's first ON_OWNER_BORN.
use super::super::ability_tests::input;
use super::super::side_tests::DATA;
use super::super::skill_tests::{only, run_to, sp};
use super::*;
use crate::stage::{Input, PrefabData};

const HOST: u32 = 0x8000_0003;
const TOKEN: u32 = 0x4000_0003;

fn member(key: &str, phase: usize, skill: i32) -> Input {
    let mut party = input(&[(key, 1, (4, 5), 1)]);
    party.operations.clear();
    let m = &mut party.squad[0];
    m.card = HOST;
    m.phase = phase;
    m.skill = skill;
    m.skill_level = if skill < 0 { 0 } else { 7 };
    party
}

fn battle(prefabs: &PrefabData, party: &Input) -> BattleController {
    let mut r = Run::load(&DATA.0, "main_00-01", prefabs, party).unwrap();
    r.initial = r.cap;
    r.stage.waves[0].fragments[0].pre_delay = 1000.;
    start(r)
}

#[test]
fn born_adds_the_selected_talent_count() {
    let stocks = [0, 1, 2].map(|phase| {
        let mut b = battle(&DATA.1, &member("char_4140_lasher", phase, -1));
        let c = b.find_card(LOCAL, TOKEN).unwrap();
        let before = b.card(c).stock;
        deploy(&mut b, HOST, WALL);
        (before, b.card(c).stock)
    });
    assert_eq!(stocks, [(0, 3), (0, 4), (0, 5)]);
}

#[test]
fn born_reads_cnt_or_defaults_to_one_on_isolated_graphs() {
    let prefabs = crate::stage::prefab::shipped::stock_prefabs();
    for (key, phase, tile, cnt, stock, cap) in [
        ("char_336_folivo", 0, WALL, Some(3), 3, 3),
        ("char_336_folivo", 1, WALL, Some(4), 4, 4),
        ("char_336_folivo", 2, WALL, Some(5), 5, 5),
        ("char_242_otter", 2, WALL, Some(5), 5, 6),
        ("char_179_cgbird", 2, WALL, Some(2), 2, 3),
        ("char_4117_ray", 1, WALL, None, 1, 1),
        ("char_4230_mcnist", 1, ROAD, None, 1, 1),
    ] {
        let mut b = battle(&prefabs, &member(key, phase, -1));
        let host = b.card_data(b.find_card(LOCAL, HOST).unwrap());
        let born = host
            .talents
            .iter()
            .find(|t| {
                t.ability.is_some_and(|k| {
                    let buffs = &host.combat.abilities[k.0].meta.passive;
                    buffs
                        .iter()
                        .any(|buff| buff.template.as_deref() == Some("charge_token[born]"))
                })
            })
            .unwrap();
        assert_eq!(born.data.board.int("cnt"), cnt, "{key} E{phase}");
        let c = b.find_card(LOCAL, TOKEN).unwrap();
        let before = b.card(c).stock;
        deploy(&mut b, HOST, tile);
        assert_eq!(
            (before, b.card(c).stock, b.card(c).max_stack),
            (0, stock, cap),
            "{key} E{phase}"
        );
    }
}

#[test]
fn refresh_replaces_remaining_mines_on_redeployment() {
    let mut b = battle(&DATA.1, &member("char_451_robin", 2, -1));
    let c = b.find_card(LOCAL, TOKEN).unwrap();
    let before = b.card(c).stock;
    let id = deploy(&mut b, HOST, WALL);
    assert_eq!(b.card(c).stock, 8);
    b.draw(c, false);
    assert!(b.withdraw(id, false, true, false));
    let host = b.find_card(LOCAL, HOST).unwrap();
    advance_until(&mut b, |b| b.available_card(host));
    assert_eq!(b.card(c).stock, 7);
    deploy(&mut b, HOST, WALL);
    assert_eq!((before, b.card(c).stock), (0, 8));
}

#[test]
fn silent_s2_charges_once_then_stops_recovery() {
    // r2a8 / r2b3 deployment stamps, isolated from the other operators and waves.
    for (inst, stamp, frame) in [(197, 0x4291_fff7, 2190), (221, 0x42e5_fff2, 3450)] {
        let mut party = input(&[("char_108_silent", frame, (4, 5), 1)]);
        let m = &mut party.squad[0];
        m.card = 0x8000_0000 | inst;
        (m.phase, m.level, m.favor, m.skill, m.skill_level) = (2, 80, 10070, 1, 7);
        party.operations[0].card = m.card;
        party.operations[0].stamp = stamp;
        let mut b = battle(&DATA.1, &party);
        let c = b.find_card(LOCAL, 0x4000_0000 | inst).unwrap();
        assert_eq!((b.card(c).stock, b.card(c).max_stack), (0, 1));
        run_to(&mut b, frame - 1);
        assert!(b.operators().next().is_none());
        run_to(&mut b, frame);
        let id = only(&b);
        for (elapsed, points, stock) in [
            (0, 0, 0),
            (29, 0, 0),
            (30, 1, 0),
            (660, 21, 0), // The 22nd point arrives and is spent in the same frame.
            (661, 0, 1),
            (721, 0, 1),
        ] {
            run_to(&mut b, frame + elapsed);
            assert_eq!(
                (sp(&b, id), b.card(c).stock),
                (points << 32, stock),
                "F{}",
                frame + elapsed
            );
        }
        let casts: Vec<_> = b
            .trace()
            .unwrap()
            .iter()
            .filter_map(|r| match r.event {
                Event::Sp { before, after, .. } if after < before => Some((r.frame, before)),
                _ => None,
            })
            .collect();
        assert_eq!(casts, [(frame + 661, 22 << 32)]);
    }
}

#[test]
fn explicit_zero_on_skill_finish_clears_the_card() {
    let mut b = battle(&DATA.1, &member("char_1031_slent2", 2, 1));
    let c = b.find_card(LOCAL, TOKEN).unwrap();
    let before = b.card(c).stock;
    let id = deploy(&mut b, HOST, WALL);
    run_to(&mut b, 700);
    let ready = b.card(c).stock;
    assert!(b.use_skill(id));
    run_to(&mut b, 760);
    let active = b.card(c).stock;
    run_to(&mut b, 1150);
    assert_eq!((before, ready, active, b.card(c).stock), (0, 0, 1, 0));
}

#[test]
fn free_placement_does_not_need_or_spend_stock() {
    let mut b = battle(&DATA.1, &member("char_393_toledo", 2, 1));
    let c = b.find_card(LOCAL, TOKEN).unwrap();
    let before = b.card(c).stock;
    deploy(&mut b, HOST, WALL);
    let manual = b.available_card(c);
    let p = Spawn {
        free: true,
        ..Default::default()
    };
    assert!(matches!(
        b.spawn_card(c, ROAD, 3, p),
        SpawnResult::Succeeded(Some(_))
    ));
    assert_eq!((before, manual, b.card(c).stock), (0, false, 0));
}

#[test]
fn an_infinite_token_keeps_its_stock() {
    let b = battle(&DATA.1, &member("char_344_beewax", 2, 1));
    let c = b.find_card(LOCAL, TOKEN).unwrap();
    assert!(b.card_data(c).token.as_ref().unwrap().infinite);
    assert_eq!(b.card(c).stock, 1);
}
