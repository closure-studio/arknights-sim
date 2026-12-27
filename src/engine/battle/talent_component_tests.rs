use super::reborn_tests::grant;
use super::skill_component_tests::charged;
use super::skill_tests::{alone, only};
use crate::engine::BlackboardValue as Value;
use crate::stage::prefab::registered_tests::talent_part;
use serde_json::json;
use std::sync::Arc;

#[test]
fn first_assignment_finishes_before_any_talent_is_attached() {
    use crate::engine::{BattleController as B, InstanceId as Id};
    use crate::entity::{TalentClass, TalentInstance};
    #[derive(Debug)]
    struct Order(Arc<std::sync::Mutex<Vec<usize>>>);
    impl TalentClass for Order {
        fn assign(&self, _: &mut B, _: Id, i: usize) {
            self.0.lock().unwrap().push(i);
        }
        fn attach(&self, _: &mut B, _: Id, i: usize) {
            self.0.lock().unwrap().push(2 + i);
        }
    }
    let (mut b, id) = charged();
    grant(&mut b, id, false);
    let mut spec = b.unit(id).talents.last().unwrap().spec.clone();
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    spec.class = Arc::new(Order(calls.clone()));
    spec.mode = None;
    spec.ability = None;
    b.unit_mut(id).talents = vec![TalentInstance::new(spec.clone()); 2];
    b.assign_talents(id, false, None);
    assert_eq!(*calls.lock().unwrap(), [0, 1, 2, 3]);
    calls.lock().unwrap().clear();
    b.assign_talents(id, false, Some(&[Some(spec.clone()), Some(spec)]));
    assert_eq!(*calls.lock().unwrap(), [0, 2, 1, 3]);
}
#[test]
fn reassign_invalidates_and_reactivates_only_valid_components() {
    let (mut b, id) = charged();
    grant(&mut b, id, false);
    grant(&mut b, id, true);
    let mut rows: Vec<_> = b
        .unit(id)
        .talents
        .iter()
        .map(|t| Some(t.spec.clone()))
        .collect();
    let last = rows.len() - 1;
    let old = rows[last].take();
    b.assign_talents(id, false, Some(&rows));
    assert!(!b.unit(id).talents[last].owner);
    assert!(!b.try_reborn(id, true));
    rows[last] = old;
    b.assign_talents(id, false, Some(&rows));
    assert!(b.unit(id).talents[last].owner);
    assert!(b.try_reborn(id, true));
}

#[test]
fn empty_probability_keys_keep_the_last_synced_value_and_detach_by_registrar() {
    use crate::engine::ability::Channel;
    use crate::entity::{Registrant, TalentInstance};
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    let attack = b.channel(id, Channel::Attack).unwrap();
    let key = b.unit(id).combat.strike.unwrap();
    let class = talent_part(
        "character/char_185_frncat",
        &[
            ("_isModeTalent", json!(1)),
            ("_syncProbWithBuffKey", json!("sync")),
        ],
    );
    let mut spec = super::ability_component_tests::talent(key, Some(0), false);
    spec.class = class.clone();
    let i = b.unit(id).talents.len();
    b.unit_mut(id).talents.push(TalentInstance::new(spec));
    b.mount_talent(id, i, true);
    assert_eq!(b.unit(id).talents[i].probability, 1.);
    assert!(class.before(&mut b, id, i, Channel::Attack, &attack));
    assert!(b.has_replacement(id, Registrant::Talent(i)));
    b.mount_talent(id, i, false);
    assert!(!b.has_replacement(id, Registrant::Talent(i)));
    b.mount_talent(id, i, true);
    let sync = b
        .add_buff(id, Some(id), super::buff_tests::buff("sync", &[]))
        .unwrap()
        .unwrap();
    let board = b.unit(id).buffs.board(sync.uid).unwrap().clone();
    b.write(Some(&board), "prob", Value::Number(0.));
    class.before(&mut b, id, i, Channel::Attack, &attack);
    assert_eq!(b.unit(id).talents[i].probability, 0.);
    b.remove_buff(sync);
    b.add_buff(id, Some(id), super::buff_tests::buff("sync", &[]))
        .unwrap();
    class.before(&mut b, id, i, Channel::Attack, &attack);
    assert_eq!(b.unit(id).talents[i].probability, 0.);
    assert!(!b.has_replacement(id, Registrant::Talent(i)));
}

#[test]
fn family_gate_precedes_guaranteed_attachment_and_detaches_after_attack() {
    let mut b = alone("char_226_hmau", &[], |_| {});
    let id = only(&b);
    let a = b.main_skill(id);
    let kind = crate::engine::ability::Channel::Attack;
    let attack = b.channel(id, kind).unwrap();
    let key = b.unit(id).combat.strike.unwrap();
    let index = b.unit(id).talents.len();
    let mut spec = super::ability_component_tests::talent(key, None, false);
    Arc::make_mut(&mut spec.data.board).put("p", Value::Number(1.));
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    for (mask, attached) in [(0, false), (31, true)] {
        let class = talent_part(
            "module/f12yin_equip_2_2_p3",
            &[("_familyMask", json!(mask)), ("_probKey", json!("p"))],
        );
        assert!(class.before(&mut b, id, index, kind, &attack));
        assert_eq!(b.ability(&a).attached, attached);
        class.after(
            &mut b,
            id,
            index,
            kind,
            &attack,
            crate::entity::FinishReason::Normal,
        );
        assert!(!b.ability(&a).attached);
    }
}
