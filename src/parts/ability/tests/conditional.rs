use super::*;
use crate::engine::Buff;

const HORN: (AssetKind, &str, &str) = (
    Character,
    "char_4039_horn",
    "RangedAttackWithConditionalActions",
);

#[test]
fn a_conditional_shot_checks_its_owner_at_launch_not_its_victim_at_impact() {
    let (mut b, id, target) = both();
    let mut own = Shipped::open();
    // The behaviour linked to this attack is a separate, unregistered component.
    own.drop(HORN.0, HORN.1, "BehaviourLink");
    let a = attach_of(&own, &mut b, id, HORN, &[("s2.magic_atk_scale", 0.5)]);
    let mark = Arc::new(
        Buff {
            key: "horn_s_2[overload_mark]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        }
        .into(),
    );
    b.give_ability_buff(&a, target, &mark).unwrap();
    let base = b.basic_actions(&a).unwrap().len();
    assert_eq!(b.shot_actions(&a, 0).unwrap().len(), base);
    assert!(b.shot_actions(&a, 1).is_none());
    let owner_mark = b.give_ability_buff(&a, id, &mark).unwrap();
    let before = b.shots();
    let effects = b.ability_effects(&a);
    b.cast_on_target(&a, Some(target), &effects);
    let shot = b
        .shots()
        .into_iter()
        .find(|p| !before.contains(p))
        .unwrap()
        .lock(&b)
        .unwrap();
    assert!(b.remove_buff(owner_mark));
    assert!(b.shot_actions(&a, 1).is_none());
    let actions = &b.shot(shot).payload.actions;
    assert_eq!(actions[0].len(), base + 3);
    assert_eq!(actions[1].len(), 1);
    assert!(actions[2..].iter().all(|list| list.is_empty()));

    // Without a source, only the attack cached on the direct conditional node can deal this hit.
    let mut lost = b.clone();
    let attack = b.unit(id).atk();
    lost.unit_mut(id).overwrite(Attribute::Atk, attack + attack);
    assert_ne!(lost.unit(id).atk(), attack);
    assert_eq!(lost.shot_actions(&a, 0).unwrap().len(), base);
    let mut snapshot = lost.snapshot();
    snapshot.target = Some(target);
    let info = AttackInfo::new(b.unit(id).atk(), DamageType::Arts, Fp::from_float(0.5));
    let expected = b.unit(target).calculate(&info, None);
    assert!(expected > Fp::from(0));
    let result = lost.run_node(
        &actions[0],
        base + 1,
        true,
        Some(&b.shot(shot).payload.board),
        crate::engine::action::FROM_PROJECTILE,
        &mut snapshot,
    );
    assert_eq!(result, Some(true));
    assert_eq!(b.unit(target).hp - lost.unit(target).hp, expected);

    let hits = Arc::new(Mutex::new(Vec::new()));
    let seen = hits.clone();
    let listener: Listener = Arc::new(move |_, (_, arg)| {
        if let Arg::Modifier(m) = arg {
            seen.lock().unwrap().push(m.damage.unwrap());
        }
    });
    b.unit_mut(target)
        .events
        .listen(UnitEvent::TakeDamage, false, &listener);
    b.run_shot_actions(shot, ProjectileEvent::HitObject, Some(target));
    assert_eq!(
        *hits.lock().unwrap(),
        [DamageType::Physical, DamageType::Arts]
    );
}

#[test]
fn dctapm_checks_itself_even_with_an_enemy_validator_or_none() {
    let from = (Enemy, "enemy_10248_dctapm", HORN.2);
    let (mut b, _, enemy) = both();
    let a = attach(&mut b, enemy, from, &[]);
    let base = b.basic_actions(&a).unwrap().len();
    assert_eq!(b.shot_actions(&a, 0).unwrap().len(), base + 2);

    let action = json!([{"$type":"Torappu.Battle.Action.Nodes+ShakeCamera, Assembly-CSharp", "_allowNoSource": true, "_duration":0., "_strength":0., "_vibrato":0, "_randomness":0.}]);
    let none = json!([[[0, 0], 1, [action.to_string(), []]]]);
    let own = checks::changed(from, from.2, &[("_conditionalActions", none)]);
    let a = attach_of(&own, &mut b, enemy, from, &[]);
    assert_eq!(b.shot_actions(&a, 1).unwrap().len(), 1);
}

#[test]
fn a_conditional_shot_rejects_bad_nested_fields() {
    for (row, field) in [
        (json!([[0, 0], 7, ["[]", []]]), "actionEvent"),
        (json!([[0, -1], 0, ["[]", []]]), "ownerValidator"),
        (json!([[0, 0], 0, ["!", []]]), "actions.SerializedState"),
    ] {
        let own = checks::changed(HORN, HORN.2, &[("_conditionalActions", json!([row]))]);
        let why = own
            .ability(HORN.0, HORN.1, HORN.2)
            .err()
            .unwrap()
            .to_string();
        assert!(
            why.contains("_conditionalActions") && why.contains(field),
            "{why}"
        );
    }
}
