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
