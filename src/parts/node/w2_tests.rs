use super::{BuffTable, Field, Log, Path, Subject, Templates, User};
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, BuffEvent, By, Fp, InstanceId, Modifier,
    ObjectPtr,
    ability::Channel,
    action::{ActionList, BUFF, FROM_ABILITY},
    context::{AttackInfo, Snapshot},
    edited_neighbours,
};
use crate::entity::{Attribute, BUFF_ATTACK, DamageType, Flag, MELEE, NORMAL, Provider, RANGED};
use crate::parts::NODES;
use crate::read::Table;
use crate::stage::{GameData, Parameters, UnitRef, prefab::shipped::LEVEL_INPUTS};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub(super) fn talent(character: &str, index: usize, candidate: usize) -> Blackboard {
    const FILE: &str = "data/excel/character_table.json";
    static CHARS: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
        let row = CHARS.get(log, character)?.unwrap();
        let board = &row["talents"][index]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, Path::new(FILE), board))
    })
    .unwrap()
}

static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data")).unwrap());

pub(super) fn enemy(key: &str, talent: &str) -> Blackboard {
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

pub(super) fn templates(
    names: &[&str],
    board: &Blackboard,
) -> Result<BTreeMap<String, super::BuffTemplate>, crate::read::LoadError> {
    const FILE: &str = "data/battle/buff_template_data.json";
    static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
    Log::load(|log| {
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
        if names.contains(&"empty") && !t.read.contains_key("empty") {
            t.read(&[("empty", Subject { own: false })], board, user)?;
        }
        Ok(t.read)
    })
}

/// 315CBF0: the target of an event about the owner is the owner, that of a component's own list whomever its
/// ability reaches. Only the modes of the unit that is being read are known before the battle.
#[test]
fn a_literal_mode_is_one_of_the_unit_that_the_node_reaches() {
    let (name, root) = ("glady_s_3[end]", Path::new("data"));
    let file = root.join("battle/buff_template_data.json");
    let raw: BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let (buffs, rows, board) = (BuffTable::new(root), BTreeMap::new(), Blackboard::default());
    let read = |component: bool| {
        Log::load(|log| {
            let mut t = Templates::new(NODES, &raw, (&buffs, &rows), (root, &LEVEL_INPUTS));
            let (file, path) = (&*file, name);
            let user = User { log, file, path };
            if component {
                let list = &raw[name]["eventToActions"]["ON_BUFF_START"];
                let list = Field::root(log, file, list);
                t.component_actions(list, &board, user, super::Preprocess::None)?;
            } else {
                t.read(&[(name, Subject { own: true })], &board, user)?;
            }
            Ok(t.modes.len())
        })
    };
    assert_eq!([read(false).unwrap(), read(true).unwrap()], [1, 0]);
}

fn load(
    names: &[&str],
    event: BuffEvent,
    board: &Blackboard,
) -> (BattleController, InstanceId, InstanceId, ActionList) {
    let loaded = templates(names, board).unwrap();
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

fn slow_from(b: &mut BattleController, source: InstanceId, target: InstanceId) -> Snapshot {
    let key = "sluggish[inf]";
    let slow = Log::load(|log| {
        BuffTable::new(Path::new("data")).entry(
            User {
                log,
                file: Path::new("data/buff_table.json"),
                path: key,
            },
            key,
            &Blackboard::default(),
            |_, _| {},
        )
    })
    .unwrap();
    let mut s = b.snapshot();
    s.source = Some(source);
    s.target = Some(target);
    s.buff = Some(
        b.create_buff((target, s.source), &slow, Blackboard::default(), None, None)
            .unwrap(),
    );
    s
}

#[test]
fn boundary_nearl_branches_use_live_damage_not_a_projectile_cache() {
    let board = Blackboard::default();
    let (mut b, from, _, list) = load(
        &["nearl2_s_3[damage]", "empty"],
        BuffEvent::BuffStart,
        &board,
    );
    let to = first_enemy(&mut b);
    let mut s = slow_from(&mut b, from, to);
    let h = b.boards.insert(board);
    for (blocker, kind) in [
        (ObjectPtr::NULL, DamageType::Physical),
        (ObjectPtr::new(&b, from), DamageType::Pure),
    ] {
        let mut b = b.clone();
        b.enemy_mut(to).blocker = blocker;
        let info = AttackInfo::new(b.unit(from).atk(), kind, Fp::from(1));
        let expected = b.unit(to).calculate(&info, Some(b.unit(from)));
        let before = b.unit(to).max_hp();
        b.unit_mut(to).hp = before;
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(before - b.unit(to).hp, expected);
    }
}

#[test]
fn boundary_only_direct_preprocessed_hits_need_a_cache() {
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let shipped = Shipped::open();
    shipped
        .ability(AssetKind::Enemy, "enemy_1067_snslime_2", "BslimeTalent_1")
        .unwrap();
    for key in [
        "projectile_chr_rosmon_s1",
        "projectile_chr_rosmon_a",
        "projectile_chr_rosmon_b",
        "projectile_chr_ines_guard_back",
        "projectile_enemy_shchmr_fire_damage",
        "projectile_enemy_shchmr_fire",
    ] {
        shipped.projectile(key).unwrap();
    }
}

#[test]
fn rosmon_flights_keep_separate_attacks_when_the_source_leaves() {
    use crate::engine::{
        BlackboardValue,
        projectile::{Launch, Origin},
    };
    use crate::entity::{Aim, ProjectileEvent};
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_rosmon_s1")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let ability = b.unit(owner).modes[0].attack.clone().unwrap();
    let shots = [60, 120].map(|atk| {
        b.unit_mut(owner).overwrite(Attribute::Atk, Fp::from(atk));
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(ability.clone()),
                start: Aim::Fixed(b.root_position(owner)),
                target: Aim::Unit(ObjectPtr::new(&b, target)),
            })
            .unwrap();
        (shot, b.unit(owner).atk())
    });
    assert_ne!(shots[0].1, shots[1].1);
    b.unit_mut(owner).overwrite(Attribute::Atk, Fp::from(180));
    let current = b.unit(owner).atk();
    let mut gone = b.clone();
    for (shot, atk) in shots {
        // AttachToTarget resolves on the next tick. Model the expired source at impact.
        gone.shot_mut(shot).source = ObjectPtr::NULL;
        for (base, attack, by) in [(&b, current, Some(owner)), (&gone, atk, None)] {
            let loss = |ratio| {
                let mut b = base.clone();
                let board = b.shot(shot).payload.board.clone();
                b.write(
                    Some(&board),
                    "equip_atk_scale",
                    BlackboardValue::Number(ratio),
                );
                let before = b.unit(target).hp;
                b.run_shot_actions(shot, ProjectileEvent::HitObject, Some(target));
                before - b.unit(target).hp
            };
            let info = AttackInfo::new(attack, DamageType::Arts, Fp::from(1));
            assert_eq!(
                loss(1.) - loss(0.),
                base.unit(target)
                    .calculate(&info, by.map(|id| base.unit(id)))
            );
        }
    }
}

#[test]
fn boundary_ayer_spell_hits_without_projectile_preprocessing() {
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let ability = Shipped::open()
        .ability(
            AssetKind::Skill,
            "skchr_ayer_2",
            "AnimatedActionToTargetAbility",
        )
        .unwrap();
    let spell = ability
        .specs
        .last()
        .unwrap()
        .class
        .concrete()
        .downcast_ref::<crate::parts::ability::action::ToTarget>()
        .unwrap();
    let (mut b, from, to) = edited_neighbours(|_| {});
    b.remove_buff_by_key(to, "moeshd_t_1[aura]");
    let board = b.boards.insert(skill("skchr_ayer_2"));
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    let before = b.unit(to).hp;
    assert!(b.run_actions(&spell.actions, Some(&board), FROM_ABILITY, &mut s));
    assert!(b.unit(to).hp < before);
}

#[test]
fn boundary_ulika_turns_the_givers_range_with_the_owner_and_excludes_the_owner() {
    let board = talent("char_4091_ulika", 0, 0).attack();
    let (mut b, owner, source, list) =
        load(&["ulika_t_1[stun]", "empty"], BuffEvent::BuffStart, &board);
    let mut s = slow_from(&mut b, source, owner);
    let h = b.boards.insert(board);
    for (dir, hit) in [(2, false), (0, true)] {
        let mut b = b.clone();
        b.set_direction(owner, dir);
        assert!(list.node(0).execute(&mut b, Some(&h), BUFF, &mut s));
        assert!(!b.unit(owner).stunned());
        assert_eq!(b.unit(source).stunned(), hit);
    }
    b.finish_me(source, crate::engine::Reason::Withdraw);
    assert!(!list.node(0).execute(&mut b, Some(&h), BUFF, &mut s));
}

/// 31B66E0-31B7520, 31B75B0-31B7700: only the attack of a character names the range. Without one, and without a range
/// ID, the node fails (31B5E88).
#[test]
fn boundary_the_target_range_needs_a_character_provider() {
    let mut board = Blackboard::default();
    board.put("atk_scale", BlackboardValue::Number(0.3));
    let keys = [
        "rogue_5_extra_aoe_damage[skill_start]",
        "rogue_5_extra_aoe_damage[damage]",
        "empty",
    ];
    let (mut b, id, _, list) = load(&keys, BuffEvent::SkillStart, &board);
    let enemy = first_enemy(&mut b);
    let at = b.ability_position(id);
    b.enemy_mut(enemy).place(at);
    b.on_tick(|_, _| {});
    let own = b.channel(id, Channel::Attack).unwrap();
    assert!(b.ability(&own).range.id.is_some());
    // The enemy gets the same attack, so that only its class decides.
    b.unit_mut(enemy).attack_override = Some(own.clone());
    assert!(b.channel(enemy, Channel::Attack).is_some());
    // What the enemy and the operator lose.
    let run = |mut b: BattleController, owner| {
        let mut s = slow_from(&mut b, owner, owner);
        let h = b.boards.insert(board.clone());
        let before = [enemy, id].map(|id| b.unit(id).hp);
        let done = b.run_actions(&list, Some(&h), BUFF, &mut s);
        let after = [enemy, id].map(|id| b.unit(id).hp);
        (done, [before[0] - after[0], before[1] - after[1]])
    };
    let zero = Fp::from(0);
    let info = AttackInfo::new(b.unit(id).atk(), DamageType::Arts, Fp::from_float(0.3));
    let hit = b.unit(enemy).calculate(&info, None);
    assert!(hit > zero);
    assert_eq!(run(b.clone(), id), (true, [hit, zero]));
    assert_eq!(run(b.clone(), enemy), (false, [zero, zero]));
    b.ability_mut(&own).range.id = None;
    assert_eq!(run(b, id), (false, [zero, zero]));
}

#[test]
fn boundary_akkord_reads_the_range_and_child_aoe_before_the_effect() {
    let board = skill("skchr_akkord_2").attack();
    let loaded = templates(&["akkord_s_2[aoe]", "akkord_s_2[aoe_damage]"], &board).unwrap();
    let effect = &loaded["akkord_s_2[aoe_damage]"].lists[&BuffEvent::BuffStart];
    let (mut b, from, _) = edited_neighbours(|_| {});
    let mut s = parent(&b, from);
    assert!(effect.node(2).execute(&mut b, None, BUFF, &mut s));
    s.buff = None;
    assert!(!effect.node(2).execute(&mut b, None, BUFF, &mut s));
}

#[test]
fn ccwitch_uses_the_stripped_combat_scale_and_requires_a_live_source() {
    let bb = enemy("enemy_1096_ccwitch", "combat")
        .attack()
        .talent("ccwitch_rage_attack");
    let (b, from, to, list) = load(&["enemy_ccwitch_t"], BuffEvent::BuffStart, &bb);
    let mut losses = Vec::new();
    for board in [Blackboard::default(), bb] {
        let mut b = b.clone();
        b.remove_buff_by_key(to, "moeshd_t_1[aura]");
        let mut s = b.snapshot();
        s.target = Some(to);
        let h = b.boards.insert(board);
        let before = b.unit(to).hp;
        assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(b.unit(to).hp, before);
        s.source = Some(from);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        losses.push(before - b.unit(to).hp);
    }
    assert!(losses[1] > losses[0]);
}

#[test]
fn whitew_addition_reads_the_attacker_not_the_victim() {
    let board = equipment("uniequip_002_whitew");
    let (mut b, from, to, list) = load(&["whitew_e_002_tr"], BuffEvent::CalculateDamage, &board);
    b.remove_buff_by_key(to, "moeshd_t_1[aura]");
    let scale = Fp::from_float(board.number("atk_scale_m").unwrap());
    let h = b.boards.insert(board);
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    let info = AttackInfo::new(b.unit(from).atk(), DamageType::Arts, scale);
    let loss = b.unit(to).calculate(&info, Some(b.unit(from)));
    assert!(loss > Fp::default());
    for atk in [b.unit(to).atk(), Fp::default()] {
        b.unit_mut(to).overwrite(Attribute::Atk, atk);
        let hp = b.unit(to).hp;
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(hp - b.unit(to).hp, loss);
    }
    s.source = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn thorns_uses_the_ranged_key_only_on_a_ranged_enemy() {
    let bb = talent("char_293_thorns", 0, 0);
    let (mut b, from, _, list) = load(&["thorns_t_1", "empty"], BuffEvent::BuffTrigger, &bb);
    let to = first_enemy(&mut b);
    let stun = Log::load(|log| {
        let file = Path::new("data/buff_table.json");
        BuffTable::new(Path::new("data")).entry(
            User {
                log,
                file,
                path: "stun",
            },
            "stun",
            &Blackboard::default(),
            |_, _| {},
        )
    })
    .unwrap();
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    s.buff = Some(
        b.create_buff(
            (to, s.source),
            &stun,
            talent("char_159_peacok", 0, 0),
            None,
            None,
        )
        .unwrap(),
    );
    let h = b.boards.insert(bb);
    for (way, key) in [(RANGED, "damage[ranged]"), (MELEE, "damage[normal]")] {
        let mut b = b.clone();
        b.enemy_mut(to).way = way;
        let info = AttackInfo::new(b.fp(Some(&h), key, 0.), DamageType::Arts, Fp::from(1));
        let loss = b.unit(to).calculate(&info, Some(b.unit(from)));
        let before = b.unit(to).max_hp();
        b.unit_mut(to).hp = before;
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(before - b.unit(to).hp, loss);
    }
}

#[test]
fn medic2_uses_a_fixed_heal_unless_heal_free() {
    use crate::stage::AssetKind;
    let character = "char_285_medic2";
    let bb = talent(character, 0, 0);
    let record = LEVEL_INPUTS
        .asset_record(AssetKind::Character, character)
        .unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_str(record).unwrap();
    let serialized = rows
        .iter()
        .find(|r| r[1] == "Torappu.Battle.Abilities.AnimatedActionToTargetAbility")
        .unwrap()[2]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|v| v[0].as_str().filter(|s| s.contains("FixedValueHeal")))
        .unwrap();
    let raw = serde_json::from_str(serialized).unwrap();
    let list = Log::load(|log| {
        let file = Path::new("prefab_data/character/char_285_medic2.json");
        let root = Path::new("data");
        let (table, rows, buffs) = (BTreeMap::new(), BTreeMap::new(), BuffTable::new(root));
        let mut t = Templates::new(NODES, &table, (&buffs, &rows), (root, &LEVEL_INPUTS));
        t.ability_actions(
            Field::root(log, file, &raw),
            &bb,
            User {
                log,
                file,
                path: "_actions.SerializedState",
            },
        )
    })
    .unwrap();
    let (mut b, from, to) = edited_neighbours(|_| {});
    let amount = Fp::from_float(bb.number("value").unwrap());
    let h = b.boards.insert(bb);
    let mut s = b.snapshot();
    s.source = Some(from);
    s.target = Some(to);
    let max = b.unit(to).max_hp();
    b.unit_mut(to).hp = max - amount;
    for free in [true, false] {
        b.give_flags(to, Provider::Skill, &[Flag::HealFree], free);
        assert_eq!(b.run_actions(&list, Some(&h), FROM_ABILITY, &mut s), !free);
        assert_eq!(b.unit(to).hp, if free { max - amount } else { max });
    }
}

fn skill(key: &str) -> Blackboard {
    Log::load(|log| {
        let file = Path::new("data/excel/skill_table.json");
        let row = Table::new(file.into()).get(log, key)?.unwrap();
        Blackboard::read(&Field::root(log, file, &row["levels"][0]["blackboard"]))
    })
    .unwrap()
}

#[test]
fn phatom_counts_board_applications_and_zero_still_succeeds() {
    let board = skill("skchr_phatom_2");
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

fn first_enemy(b: &mut BattleController) -> InstanceId {
    while b.enemies().next().is_none() {
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    }
    b.enemies().next().unwrap().0
}

#[test]
fn myrtle_grants_one_block_only_in_front_and_ends_the_grant() {
    let board = equipment("uniequip_002_myrtle");
    let (mut b, id, other, list) = load(
        &["myrtle_trait_e[trigger]", "empty"],
        BuffEvent::BuffTrigger,
        &board,
    );
    let mut s = parent(&b, id);
    let extra = board.int("block_cnt").unwrap();
    let h = b.boards.insert(board);
    let (own, base) = (b.block_cnt(id), b.block_cnt(other));
    for (direction, expected) in [(2, base), (0, base + extra), (0, base + extra)] {
        b.set_direction(id, direction);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(b.block_cnt(id), own);
        assert_eq!(b.block_cnt(other), expected);
    }
    b.end_derived(s.buff.unwrap(), true);
    assert_eq!(b.block_cnt(other), base);
}

#[test]
fn muwork_marks_the_giver_only_when_attack_finds_a_recipient() {
    use crate::stage::{GridPosition, Input, Member, Operation, Run};
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_281_popka".into(),
            phase: 0,
            level: 1,
            favor: 0,
            potential: 0,
            skill: -1,
            skill_level: 0,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: (1_f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 3, col: 5 },
            direction: 3,
        }],
    };
    let mut run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let board = Blackboard::default();
    let key = "muwork_withdraw";
    let loaded = templates(&[key, "muwork_target[get_mark]", "empty"], &board).unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffStart].clone();
    run.templates.extend(loaded);
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    while b.fixed_frame_cnt() < 30 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(
        b.enabled_buffs(id, "popka_common_effect_1", By::Anyone)
            .next()
            .unwrap(),
    );
    let h = b.boards.insert(board);
    let marked = |b: &BattleController| {
        b.enabled_buffs(id, "muwork_target[mark]", By::Only(Some(id)))
            .next()
            .is_some()
    };
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert!(!marked(&b));
    let enemy = first_enemy(&mut b);
    b.hold(id, &[enemy]);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert!(marked(&b));
}

#[test]
fn astesi_replaces_the_previous_blockees_weakness_on_release() {
    let board = equipment("uniequip_002_astesi");
    let (mut b, id, _, list) = load(
        &["astesi_e_002_trait", "damage_scale[mag]"],
        BuffEvent::OwnerBlockeeChanged,
        &board,
    );
    let enemy = first_enemy(&mut b);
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
