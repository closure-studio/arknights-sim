use super::{BuffTable, Field, Log, Path, Subject, Templates, User};
use crate::engine::{
    BattleController, Blackboard, BuffEvent, Fp, InstanceId, Modifier, ObjectPtr,
    action::{ActionList, BUFF},
    context::AttackInfo,
    edited_neighbours,
};
use crate::entity::{BUFF_ATTACK, DamageType, NORMAL};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::prefab::shipped::LEVEL_INPUTS;
use std::collections::BTreeMap;
use std::sync::LazyLock;

fn talent(character: &str, index: usize, candidate: usize) -> Blackboard {
    const FILE: &str = "data/excel/character_table.json";
    static CHARS: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let row = CHARS.get(log, character)?.unwrap();
        let board = &row["talents"][index]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, Path::new(FILE), board))
    })
    .unwrap()
}

fn load(
    names: &[&str],
    event: BuffEvent,
    board: &Blackboard,
) -> (BattleController, InstanceId, InstanceId, ActionList) {
    const FILE: &str = "data/battle/buff_template_data.json";
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    let loaded = Log::load(|log| {
        let root = Path::new("data");
        let mut raw = BTreeMap::new();
        for &name in names {
            raw.insert(name.to_owned(), TABLE.get(log, name)?.unwrap());
        }
        let buffs = BuffTable::new(root);
        let rows = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
        let user = User {
            log,
            file: Path::new(FILE),
            path: names[0],
        };
        t.read(&[(names[0], Subject { own: true })], board, user)?;
        Ok(t.read)
    })
    .unwrap();
    let list = loaded[names[0]].lists[&event].clone();
    let (b, from, to) = edited_neighbours(|run| run.templates.extend(loaded));
    (b, from, to, list)
}

#[test]
fn bluep_poison_uses_the_board_without_a_source() {
    let board = talent("char_129_bluep", 0, 0);
    let (mut b, _, to, list) = load(&["poison"], BuffEvent::BuffTrigger, &board);
    b.remove_buff_by_key(to, "moeshd_t_1[aura]");
    let mut s = b.snapshot();
    let mut last = Fp::default();
    for bb in [board, talent("char_129_bluep", 0, 3)] {
        let board = b.boards.insert(bb);
        let before = b.unit(to).hp;
        s.target = None;
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.unit(to).hp, before);
        s.target = Some(to);
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        let loss = before - b.unit(to).hp;
        assert!(loss > last);
        last = loss;
    }
}

#[test]
fn bird_cost_is_based_on_target_maximum_not_current_or_source_hp() {
    let board = talent("token_10003_cgbird_bird", 1, 0);
    let (mut b, from, to, list) = load(
        &["periodic_damage_by_hp_ratio[skip_modifier_fix]"],
        BuffEvent::BuffTrigger,
        &board,
    );
    let board = b.boards.insert(board);
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    let max = b.unit(to).max_hp();
    assert_ne!(max, b.unit(from).max_hp());
    let loss = max * b.fp(Some(&board), "hp_ratio", 0.);
    for hp in [max, max / Fp::from(2)] {
        b.unit_mut(to).hp = hp;
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.unit(to).hp, hp - loss);
    }
    s.target = None;
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}

#[test]
fn asbest_checks_normal_and_magical_independently() {
    let board = talent("char_378_asbest", 0, 0);
    let (mut b, _, to, list) = load(&["asbest_t_1"], BuffEvent::TakeDamage, &board);
    let mut s = b.snapshot();
    let one = Fp::from(1);
    for (kind, attack, passes) in [
        (DamageType::Arts, NORMAL, true),
        (DamageType::Arts, BUFF_ATTACK, false),
        (DamageType::Physical, NORMAL, false),
    ] {
        s.modifier = Modifier::damage(
            one,
            &AttackInfo::new(one, kind, one),
            None,
            ObjectPtr::new(&b, to),
        );
        s.modifier.attack_type = attack;
        assert_eq!(b.run_node(&list, 0, true, None, BUFF, &mut s), Some(passes));
    }
}
