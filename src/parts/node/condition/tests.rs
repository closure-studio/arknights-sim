use crate::engine::{
    BattleController as Battle, Blackboard, Buff, BuffData, BuffEvent, BuffId, DamageType, Flag,
    Fp, InstanceId, Modifier, ObjectPtr, context::AttackInfo, edited_neighbours,
};
use crate::entity::Provider;
use crate::parts::{
    NODES,
    buff::BuffTable,
    node::{Subject, Templates, User},
};
use crate::read::{Field, Log, Table};
use crate::stage::prefab::shipped::LEVEL_INPUTS;
use std::{collections::BTreeMap, path::Path, sync::Arc};

fn talent(character: &str, talent: usize, candidate: usize) -> Blackboard {
    let file = Path::new("data/excel/character_table.json");
    Log::load(|log| {
        let row = Table::new(file.into()).get(log, character)?.unwrap();
        let board = &row["talents"][talent]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, file, board))
    })
    .unwrap()
}

fn attach(b: &mut Battle, id: InstanceId, name: &str, board: Blackboard) -> BuffId {
    let file = Path::new("data/battle/buff_template_data.json");
    let root = Path::new("data");
    let table = Table::new(file.into());
    let read = Log::load(|log| {
        let mut raw = BTreeMap::new();
        for key in [name, "empty"] {
            raw.insert(key.into(), table.get(log, key)?.unwrap());
        }
        let buffs = BuffTable::new(root);
        let breaks = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
        t.read(
            &[(name, Subject { own: true })],
            &board,
            User {
                log,
                file,
                path: name,
            },
        )?;
        Ok(t.read)
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().run)
        .templates
        .extend(read);
    let mut data = BuffData::from(Buff {
        key: name.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(name.into());
    b.create_buff((id, Some(id)), &Arc::new(data), board, None, None)
        .unwrap()
}

#[test]
fn kroos_rolls_once_per_calculation_and_only_a_hit_stuns() {
    let (mut base, target, owner) = edited_neighbours(|_| {});
    let high = talent("char_1021_kroos2", 0, 2);
    let low = talent("char_1021_kroos2", 0, 0);
    let scale = Fp::from_float(high.number("atk_scale").unwrap());
    let low_p = low.number("prob").unwrap();
    let high_p = high.number("prob").unwrap();
    while !(low_p + 1e-5..high_p).contains(&base.random_imp().clone().value()) {
        base.random_imp().next();
    }
    let mut expected = base.random_imp().clone();
    expected.next();
    let next = expected.next();
    for (board, hit) in [(high, true), (low, false)] {
        let mut b = base.clone();
        attach(&mut b, owner, "kroos2_t_1[critical]", board);
        let mut info = AttackInfo::new(Fp::from(1), DamageType::Physical, Fp::from(1));
        b.calculate_damage(Some(owner), target, &mut info, true);
        assert_eq!(info.atk_scale, if hit { scale } else { Fp::from(1) });
        assert_eq!(b.unit(target).has(Flag::Stunned), hit);
        assert_eq!(b.random_imp().next(), next);
    }
}

#[test]
fn cqbw_only_amplifies_the_named_stun() {
    let (mut base, _, owner) = edited_neighbours(|_| {});
    let board = talent("char_113_cqbw", 1, 0);
    let scale = Fp::from_float(board.number("damage_scale").unwrap());
    attach(&mut base, owner, "cqbw_t_2", board);
    for (flag, expected) in [
        (Flag::Stunned, scale),
        (Flag::StunnedNoAmplifyDamage, Fp::from(1)),
    ] {
        let mut b = base.clone();
        b.give_flags(owner, Provider::State, &[flag], true);
        assert!(b.unit(owner).stunned());
        let info = AttackInfo::new(Fp::from(1), DamageType::Physical, Fp::from(1));
        let mut hit = Modifier::damage(Fp::from(1), &info, None, ObjectPtr::new(&b, owner));
        b.raise_modifier(BuffEvent::TakeDamage, owner, &mut hit);
        assert_eq!(hit.value(), expected);
    }
}

#[test]
fn crosly_ends_on_any_listed_flag_when_counters_change() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let buff = attach(&mut b, owner, "crosly_s_2[end]", Blackboard::default());
    b.give_flags(owner, Provider::State, &[Flag::Cold], true);
    assert!(b.unit(owner).buffs.is_enabled(buff.uid));
    b.give_flags(owner, Provider::State, &[Flag::Cold], false);
    b.give_flags(owner, Provider::State, &[Flag::Frozen], true);
    assert!(!b.unit(owner).buffs.mapped(buff.uid));
}
