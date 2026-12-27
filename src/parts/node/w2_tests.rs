use super::{BuffTable, Field, Log, Path, Subject, Templates, User};
use crate::engine::{
    BattleController, Blackboard, BuffEvent, By, Fp, InstanceId, Modifier, ObjectPtr,
    action::{ActionList, BUFF},
    context::{AttackInfo, Snapshot},
    edited_neighbours,
};
use crate::entity::{Attribute, BUFF_ATTACK, DamageType, Flag, NORMAL, Provider};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::{GameData, Parameters, UnitRef, prefab::shipped::LEVEL_INPUTS};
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

fn enemy(key: &str, talent: &str) -> Blackboard {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());
    let row = DATA
        .assemble(&LEVEL_INPUTS, UnitRef::Enemy { key, level: 0 })
        .unwrap();
    let Parameters::Enemy(data) = row.parameters else {
        unreachable!()
    };
    data.talent.blackboard.talent(talent)
}

fn equipment(key: &str) -> Blackboard {
    const FILE: &str = "data/excel/battle_equip_table.json";
    static EQUIP: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let row = EQUIP.get(log, key)?.unwrap();
        let part = &row["phases"][0]["parts"][0];
        let board = &part["overrideTraitDataBundle"]["candidates"][0]["blackboard"];
        Blackboard::read(&Field::root(log, Path::new(FILE), board))
    })
    .unwrap()
}

fn parent(b: &BattleController, id: InstanceId) -> Snapshot {
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(
        b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone)
            .next()
            .unwrap(),
    );
    s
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

#[test]
fn phatom_counts_board_applications_and_zero_still_succeeds() {
    let board = Log::load(|log| {
        let file = Path::new("data/excel/skill_table.json");
        let row = Table::new(file.into()).get(log, "skchr_phatom_2")?.unwrap();
        Blackboard::read(&Field::root(log, file, &row["levels"][0]["blackboard"]))
    })
    .unwrap();
    let (mut b, id, _, list) = load(
        &["phatom_s_2", "phatom_s_2[atk]", "switch_mode_after_attack"],
        BuffEvent::BuffStart,
        &board,
    );
    let mut s = parent(&b, id);
    let times = board.int("times").unwrap();
    let mut missing = board.clone();
    missing.remove("times");
    for (bb, expected) in [(missing, 0), (board, times)] {
        let h = b.boards.insert(bb);
        assert_eq!(
            b.run_node(&list, 0, true, Some(&h), BUFF, &mut s),
            Some(true)
        );
        assert_eq!(
            b.stack_of(id, "phatom_s_2[atk]", By::Anyone, false),
            expected
        );
    }
}

#[test]
fn peacok_resolves_the_stun_entry_but_does_not_force_it() {
    let board = talent("char_159_peacok", 0, 0);
    let (b, id, _, list) = load(&["peacok_t_1", "empty"], BuffEvent::OwnerLocate, &board);
    for immune in [false, true] {
        let mut b = b.clone();
        let mut s = parent(&b, id);
        if immune {
            b.give_flags(id, Provider::Skill, &[Flag::AntiStatusResistable], true);
        }
        let h = b.boards.insert(board.clone());
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(b.unit(id).stunned(), !immune);
    }
}

#[test]
fn cbshld_tests_its_own_children_and_replaces_the_two_terms() {
    let board = enemy("enemy_1329_cbshld", "def_reduce");
    let key = "enemy_cbshld_t";
    let (mut b, id, _, start) = load(&[key, "empty"], BuffEvent::BuffStart, &board);
    let take = b.running_game().run.templates[key].lists[&BuffEvent::TakeDamage].clone();
    let mut s = parent(&b, id);
    let uid = s.buff.unwrap().uid;
    let h = b.unit(id).buffs.board(uid).unwrap().clone();
    b.extend_board(&h, &board);
    assert!(!start.node(0).execute(&mut b, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&start, Some(&h), BUFF, &mut s));
    assert!(start.node(0).execute(&mut b, Some(&h), BUFF, &mut s));
    let max = board.int("max_stack_cnt").unwrap();
    for count in 1..=max / 2 {
        for i in 0..3 {
            assert!(take.node(i).execute(&mut b, Some(&h), BUFF, &mut s));
        }
        if count == max / 4 || count == max / 2 {
            for attr in [Attribute::Def, Attribute::Res] {
                let scale = Fp::from(count) / Fp::from(max);
                let base = Fp::from_float(board.number(attr.row().name).unwrap());
                assert_eq!(
                    b.unit(id).buffs.terms(uid, attr).unwrap().addition,
                    scale * base
                );
            }
        }
    }
    b.end_derived(s.buff.unwrap(), true);
    assert!(!start.node(0).execute(&mut b, Some(&h), BUFF, &mut s));
}

#[test]
fn astesi_replaces_the_previous_blockees_weakness_on_release() {
    let board = equipment("uniequip_002_astesi");
    let (mut b, id, _, list) = load(
        &["astesi_e_002_trait", "damage_scale[mag]"],
        BuffEvent::OwnerBlockeeChanged,
        &board,
    );
    while b.enemies().next().is_none() {
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
    let enemy = b.enemies().next().unwrap().0;
    let mut s = parent(&b, id);
    let h = b.boards.insert(board);
    for held in [true, false] {
        b.hold(
            id,
            if held {
                std::slice::from_ref(&enemy)
            } else {
                &[]
            },
        );
        assert_eq!(b.run_actions(&list, Some(&h), BUFF, &mut s), held);
        assert_eq!(
            b.enabled_buffs(enemy, "weak[magic]", By::Only(Some(id)))
                .next()
                .is_some(),
            held
        );
    }
}
