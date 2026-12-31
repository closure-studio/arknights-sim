use super::super::shipped::Shipped;
use super::*;
use crate::engine::{BattleController, InstanceId, TargetOptions, Validator, edited_neighbours};
use crate::entity::Element;

fn takes(b: &mut BattleController, v: &Validator, owner: InstanceId, target: InstanceId) -> bool {
    let mut checks = vec![];
    v.set_data(&Default::default(), &mut checks);
    b.checks_take(
        v,
        &mut checks,
        &|b, o| Some(TargetOptions::bind(o, b, owner)),
        Some(owner),
        target,
        false,
    )
}

#[test]
fn a3_mlyss_extra_range_skips_duplicate_boxes() {
    use super::super::{Seen, hierarchy, shipped::LEVEL_INPUTS};
    let file = std::path::Path::new("prefab_data/token/token_10030_mlyss_wtrman.json");
    let row = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let seen = Seen::default();
    let h = hierarchy(file, &row, &LEVEL_INPUTS.schema, &seen).unwrap();
    let c = h
        .components
        .values()
        .find(|c| c.name.ends_with(".AutoLoadBoxRangeWithExtraRange"))
        .unwrap();
    let (_, data) = Faults::read(|f| super::read_range(f, &h, c)).unwrap();
    let (mut b, _, _) = edited_neighbours(|_| {});
    let range = b.make_free_range(data);
    let mut count = |id: &str| {
        b.reset_range(
            &range,
            &crate::engine::RangeOptions {
                id: Some(id.into()),
                radius: -1.,
            },
            &Default::default(),
        );
        b.grid_range(&range).shapes.len()
    };
    let single = count("0-1");
    assert!(single > 0);
    assert!(count("1-1") > single);
}

#[test]
fn a3_ftshad_self_validator_only_accepts_owner() {
    use super::super::{Seen, hierarchy, shipped::LEVEL_INPUTS};
    let file = std::path::Path::new("prefab_data/token/trap_221_ftshad.json");
    let row = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let seen = Seen::default();
    let h = hierarchy(file, &row, &LEVEL_INPUTS.schema, &seen).unwrap();
    let c = h
        .components
        .values()
        .find(|c| c.name.ends_with(".SelfValidator"))
        .unwrap();
    let v =
        Faults::read(|f| super::ability::read_validator(f, &h, c, None, &mut Vec::new())).unwrap();
    let (mut b, owner, other) = edited_neighbours(|_| {});
    assert!(takes(&mut b, &v, owner, owner));
    assert!(!takes(&mut b, &v, owner, other));
}

#[test]
fn botany_ep_break_recovery_validator_through_loader() {
    let v = Shipped::sample("character/char_4223_botany", &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| c.name.ends_with("FilterIsInEpBreakRecoveryValidator"))
            .expect("char_4223_botany has FilterIsInEpBreakRecoveryValidator");
        Faults::read(|f| super::ability::read_validator(f, h, c, None, &mut Vec::new())).unwrap()
    });
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().next().unwrap().0;
    assert!(!takes(&mut b, &v, owner, target));
    b.unit_mut(target).ep.recovering = true;
    b.unit_mut(target).ep.element = Some(Element::Water);
    assert!(takes(&mut b, &v, owner, target));
    // Counterexample: recovering from Fire instead of Water fails.
    b.unit_mut(target).ep.element = Some(Element::Fire);
    assert!(!takes(&mut b, &v, owner, target));
}

#[test]
fn snhunt_skill1_loads_hunter_bullet_trigger_through_skill_loader() {
    let trigger = Shipped::sample("skill/skchr_snhunt_1", &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| c.name.ends_with("HunterBulletTrigger"))
            .expect("skchr_snhunt_1 has HunterBulletTrigger");
        Faults::read(|f| super::any_trigger(f, h, c.id)).unwrap()
    });
    assert!(trigger.selector.is_some());
}

#[test]
fn fuze_skill2_loads_fuze_trigger_through_loader() {
    let trigger = Shipped::sample("skill/skchr_fuze_2", &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| c.name.ends_with("FuzeSkill2Trigger"))
            .expect("skchr_fuze_2 has FuzeSkill2Trigger");
        Faults::read(|f| super::any_trigger(f, h, c.id)).unwrap()
    });
    assert!(trigger.selector.is_none());
}
