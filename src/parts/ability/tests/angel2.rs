//! What listens to the ammunition of others, and the attack whose end forgets its spells.
use super::*;
use crate::entity::FinishReason;

const LISTENER: (AssetKind, &str, &str) =
    (Character, "char_1041_angel2", "ListenAmmoConsumeAbility");
const SELF: &str = "angel2_t_1[self]";
const TARGET: &str = "angel2_t_1[target]";

/// Two operators and the first enemy; the buffs in `names` do nothing.
fn plain(names: &[&str]) -> (BattleController, [InstanceId; 3]) {
    let (b, id, other) = edited_neighbours(|run| {
        run.templates.extend(KNOWN.clone());
        let named = |name: &&str| (name.to_string(), KNOWN["empty"].clone());
        run.templates.extend(names.iter().map(named));
    });
    let enemy = b.enemies().next().unwrap().0;
    (b, [id, other, enemy])
}

/// 3094298: only a consumer that the validator takes counts, and only the buffs of the owner go with the ability.
#[test]
fn who_uses_ammunition_gets_a_buff_and_so_does_the_listener() {
    let (mut b, [id, other, enemy]) = plain(&[SELF, TARGET]);
    let mut own = Shipped::open();
    let file = std::fs::read("prefab_data/character/char_1041_angel2.json").unwrap();
    let record: serde_json::Value = serde_json::from_slice(&file).unwrap();
    // The template of the second one has a node of another part, and here both of them last.
    for (field, at, key) in [
        ("_buffsToOwner", 12, SELF),
        ("_buffsToConsumer", 13, TARGET),
    ] {
        let mut given = record[198][2][at].clone();
        assert_eq!([&given[0][1], &given[0][11]], [&json!(key); 2]);
        assert_eq!(given[0][24], json!(0));
        (given[0][11], given[0][24]) = (json!("empty"), json!(2));
        own.set(Character, LISTENER.1, (LISTENER.2, field), given);
    }
    let a = attach_of(&own, &mut b, id, LISTENER, &[]);
    let used = |b: &mut BattleController, who, count| {
        b.emit(BattleEvent::AmmoConsume, who, Arg::Ammo(count));
    };
    for who in [None, Some(enemy)] {
        used(&mut b, who, 2);
        assert_eq!((buffs(&b, id, SELF), buffs(&b, enemy, TARGET)), (0, 0));
    }
    used(&mut b, Some(other), 3);
    assert_eq!((buffs(&b, id, SELF), buffs(&b, other, TARGET)), (1, 1));
    for (who, key) in [(id, SELF), (other, TARGET)] {
        let buff = b
            .enabled_buffs(who, key, By::Only(Some(id)))
            .next()
            .unwrap();
        let board = b.unit(who).buffs.board(buff.uid);
        assert_eq!(b.board(board).int("times"), Some(3), "{key}");
    }
    b.detach_ability(&a);
    assert_eq!((buffs(&b, id, SELF), buffs(&b, other, TARGET)), (0, 1));
    used(&mut b, Some(other), 3);
    assert_eq!((buffs(&b, id, SELF), buffs(&b, other, TARGET)), (0, 1));
}

/// Its fields only draw the menu; the buffs are those of a passive ability.
#[test]
fn the_card_menu_is_a_passive_ability() {
    let key = "angel2_s_3[card_eff]";
    let (mut b, [id, ..]) = plain(&[key]);
    let class = "Angel2CharacterMenuRelativeAbility";
    let a = attach(&mut b, id, (Character, LISTENER.1, class), &[]);
    assert_eq!(buffs(&b, id, key), 1);
    b.detach_ability(&a);
    assert_eq!(buffs(&b, id, key), 0);
}

/// 303218C: not when nothing was cast, and not for the class below it.
#[test]
fn the_end_of_the_cast_forgets_the_spells() {
    let wisdel = "char_1035_wisdel";
    for (from, left) in [
        ((Character, wisdel, "MultiRangedAttackWithResetSpellCnt"), 0),
        ((Enemy, "enemy_1586_suiy", "MultiRangedAttack"), 3),
    ] {
        let (mut b, [id, _, enemy]) = plain(&["wisdel_t_1[bomb]"]);
        let a = attach(&mut b, id, from, &[("times", 3.)]);
        b.ability_mut(&a).cast.spells = 3;
        assert!(!b.finish_cast(&a, FinishReason::Normal, false));
        assert_eq!(b.ability(&a).cast.spells, 3);
        cast(&mut b, &a, enemy);
        b.ability_mut(&a).cast.spells = 3;
        assert!(b.finish_cast(&a, FinishReason::Interrupted, false));
        assert_eq!(b.ability(&a).cast.spells, left, "{from:?}");
    }
}
