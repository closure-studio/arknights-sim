use super::*;
use crate::stage::{GridPosition, Input, Member, Module, Operation, Run};

fn squad(character: &str, skill: i32, module: Option<Module>) -> Input {
    Input {
        squad: vec![Member {
            card: 0x8000_0001,
            character: character.into(),
            phase: 2,
            level: 60,
            favor: 100,
            potential: 0,
            skill,
            skill_level: 10,
            skin: None,
            module,
        }],
        operations: vec![],
    }
}

fn run(input: &Input) -> Result<Run, LoadError> {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    Run::load(&DATA, "main_00-01", &LEVEL_INPUTS, input)
}

const TRAIT: &str = "rosmon_e_003_trait";

#[test]
fn rosmon_module_three_squad() {
    let module = Module {
        id: "uniequip_003_rosmon".into(),
        level: 3,
    };
    let mut input = squad("char_391_rosmon", 1, Some(module));
    input.operations.push(Operation {
        stamp: 0,
        op: 0,
        card: input.squad[0].card,
        tile: GridPosition { row: 1, col: 2 },
        direction: 1,
    });
    let mut run = run(&input).unwrap();
    assert!(run.templates.contains_key(TRAIT));
    let key = "rosmon_e_003_summon[self]";
    let list = run.templates[key].lists[&Event::BuffStart].clone();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let host = b.operators().next().unwrap().0;
    assert_eq!(b.tokens(host).count(), 0);
    let mut s = b.snapshot();
    s.buff = b
        .add_buff(
            host,
            Some(host),
            Buff {
                key: key.into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    let spawn = list.node(0);
    let mut occupied = b.clone();
    let far = GridPosition { row: 3, col: 4 };
    let near = GridPosition { row: 2, col: 3 };
    // 336FF60–336FF9C takes max(-hatred), even if the stronger enemy came first.
    for at in [near, far, near] {
        let route = occupied.stage().routes.level[2].clone();
        let enemy = occupied
            .spawn_enemy(
                crate::engine::scheduler::MAIN,
                "enemy_1007_slime",
                route,
                false,
                Default::default(),
            )
            .unwrap();
        occupied.enemy_mut(enemy).place(at.center());
        occupied.update_current_tile(enemy, false);
        if at == far {
            occupied.set_hatred_offset(enemy, Fp::from(100));
        }
    }
    let [a, z] = *occupied.enemies_on(near) else {
        panic!("expected two enemies on the nearer tile");
    };
    for (first, last, expected) in [(0, 200, far), (200, 0, far), (200, 300, near)] {
        let mut check = occupied.clone();
        check.set_hatred_offset(a, Fp::from(first));
        check.set_hatred_offset(z, Fp::from(last));
        assert!(spawn.execute(&mut check, None, BUFF, &mut s));
        assert_eq!(check.grid(check.tokens(host).next().unwrap()), expected);
    }
    assert_eq!(b.tokens(host).count(), 0);
    assert!(spawn.execute(&mut b, None, BUFF, &mut s));
    let token = b.tokens(host).next().unwrap();
    assert_eq!(
        b.character_data(token).member.character,
        "token_10012_rosmon_shield"
    );
    assert_eq!(b.grid(token), GridPosition { row: 2, col: 2 });
    assert_eq!(b.unit(token).direction, 3);
    let wrong = read(key, Event::BuffStart, &[], |l| {
        l[0]["_tokenId"] = json!("no_such_card")
    })
    .unwrap();
    assert!(
        !wrong[key].lists[&Event::BuffStart]
            .node(0)
            .execute(&mut b, None, BUFF, &mut s)
    );
    let card = b.related_card(host, true).unwrap();
    b.card_mut(card).deployed = b.card(card).max_deploy;
    assert!(b.max_deployed(card));
    assert!(spawn.execute(&mut b, None, BUFF, &mut s));
    assert_eq!(b.tokens(host).count(), 1);
    reject(key, Event::BuffStart, "_maxTileCnt", |l| {
        l[0]["_maxTileCnt"] = json!(-1)
    });
    reject(key, Event::BuffStart, "_targetMotion", |l| {
        l[0]["_targetMotion"] = json!("INVALID")
    });
}

fn spot() -> (Battle, Id) {
    let mut input = squad("char_284_spot", 0, None);
    input.squad[0].phase = 0;
    input.squad[0].level = 1;
    input.squad[0].skill_level = 1;
    input.operations.push(Operation {
        stamp: (1_f32 / 30.).to_bits(),
        op: 0,
        card: input.squad[0].card,
        tile: GridPosition { row: 2, col: 2 },
        direction: 1,
    });
    let mut run = run(&input).unwrap();
    run.initial = run.cap;
    let mut b = Battle::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    (b, id)
}

#[test]
fn tmoris_hides_the_skill_fallback_not_the_attack_tiles() {
    let (key, e) = ("tmoris_t_1", Event::BuffStart);
    let hide = |hide| {
        let t = read(key, e, &[], |l| {
            *l = l[0]["_failNodes"].take();
            l[0]["_hide"] = json!(hide);
        })
        .unwrap();
        t[key].lists[&e].clone()
    };
    let (hide, show) = (hide(true), hide(false));
    let (mut b, id) = spot();
    assert!(b.skill(id).fields.cast);
    let mut s = b.snapshot();
    assert!(!b.run_actions(&hide, None, BUFF, &mut s));
    s.buff = Some(BuffId { target: id, uid: 0 });
    let tiles = b.attack_range_tiles(id, false);
    let at = tiles[0].center();
    let display = b
        .unit(id)
        .ranges
        .iter()
        .position(|r| b.point_in_range(r, at, false))
        .unwrap();
    b.skill_mut(id).display = Some(crate::entity::RangeId(display));
    let mut visible = b.clone();
    assert!(b.run_actions(&hide, None, BUFF, &mut s));
    b.unit_mut(id).attack_tiles = [None, None];
    assert_eq!(b.attack_range_tiles(id, false), tiles);
    assert!(b.attack_contains(id, at, false));
    for battle in [&mut b, &mut visible] {
        let u = battle.unit_mut(id);
        Arc::make_mut(&mut u.combat).modes[u.mode].display = None;
        u.modes[u.mode].trigger = None;
    }
    assert!(visible.attack_contains(id, at, false));
    assert!(!b.attack_contains(id, at, false));
    assert!(b.run_actions(&show, None, BUFF, &mut s));
    assert!(b.attack_contains(id, at, false));
    Arc::make_mut(&mut b.skill_mut(id).fields).cast = false;
    assert!(b.run_actions(&hide, None, BUFF, &mut s));
    assert!(b.attack_contains(id, at, false));
    b.character_mut(id).skill = None;
    assert!(!b.run_actions(&hide, None, BUFF, &mut s));
}

/// 2A55D48-D70: the range of the mode that `_rangeIdModeIndex` names, whatever the current one is.
#[test]
fn a_refused_mode_ends_the_battle_when_its_skill_range_is_read() {
    use crate::engine::BattleError;
    // Skill 3 names mode 2, which no run executes yet.
    assert!(run(&squad("char_4027_heyak", 2, None)).is_ok());
    let (mut b, id) = spot();
    let at = b.attack_range_tiles(id, false)[0].center();
    let error = Log::load::<()>(|log| {
        let rule = crate::read::Rule::Data("bad range");
        Err(log.refuse("test".as_ref(), "_modes[1]", rule))
    });
    let refusal = crate::entity::Refusal(error.unwrap_err().into());
    Arc::make_mut(&mut b.unit_mut(id).combat).modes[1].refusal = Some(refusal);
    assert!(b.attack_contains(id, at, false));
    assert!(b.game().unwrap().checked_result().is_ok());
    b.skill_mut(id).display = None;
    let u = b.unit_mut(id);
    Arc::make_mut(&mut u.combat).modes[u.mode].display = None;
    u.modes[u.mode].trigger = None;
    assert!(!b.attack_contains(id, at, false));
    let error = b.game().unwrap().checked_result().unwrap_err();
    assert!(matches!(error, BattleError::Mode(error) if error.mode == 1));
}

#[test]
fn agoat2_squad() {
    let run = run(&squad("char_1016_agoat2", 0, None)).unwrap();
    assert!(run.templates.contains_key("agoat2_t_1"));
}

#[test]
fn chimes_squad() {
    let run = run(&squad("char_4083_chimes", 0, None)).unwrap();
    assert!(run.templates.contains_key("peak_performance"));
}

#[test]
fn rosmon_reads_the_current_skill_then_updates_mode_attacks() {
    let e = Event::BuffStart;
    let assign = read(TRAIT, e, &[], |l| *l = l[0]["_succeedNodes"].take()).unwrap();
    let change = |mode: Option<i32>| {
        let t = read(TRAIT, e, &[], |l| {
            only(l, 1);
            if let Some(i) = mode {
                l[0]["_modeIndex"] = json!(i);
            }
        })
        .unwrap();
        t[TRAIT].lists[&e].clone()
    };
    let (mut b, id) = spot();
    let mut s = b.snapshot();
    s.buff = Some(BuffId { target: id, uid: 0 });
    b.skill_mut(id).board = Arc::new(skill("skchr_rosmon_2"));
    let mut bb = Blackboard::default();
    bb.put("equip_atk_scale", V::Number(1.));
    let board = b.boards.insert(bb);
    let list = &assign[TRAIT].lists[&e];
    assert!(b.run_actions(list, Some(&board), BUFF, &mut s));
    let stun = "rosmon_s2_stun_equip.stun";
    let prob = "rosmon_s2_stun_equip.prob";
    assert_eq!(b.board(Some(&board)).number(stun), Some(1.5));
    assert_eq!(b.board(Some(&board)).number(prob), Some(0.2));
    let attack = b.unit(id).modes[0].attack.clone().unwrap();
    let target = b.ability(&attack).board.clone();
    assert!(b.run_actions(&change(Some(100)), Some(&board), BUFF, &mut s));
    assert!(!b.board(Some(&target)).has(stun));
    assert!(b.run_actions(&change(None), Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&target)).number(stun), Some(1.5));
    assert!(!b.run_actions(&change(None), None, BUFF, &mut s));
    Arc::make_mut(&mut b.skill_mut(id).board).remove("attack@stun");
    assert!(b.run_actions(list, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).number(stun), Some(1.));
    assert_eq!(b.board(Some(&target)).number(stun), Some(1.5));
    reject(TRAIT, e, "_modeIndex", |l| {
        only(l, 1);
        l[0]["_modeIndex"] = json!(false);
    });
    reject(TRAIT, e, "_targetType", |l| {
        *l = l[0]["_succeedNodes"].take();
        l[0]["_targetType"] = json!("MISSING");
    });
}
