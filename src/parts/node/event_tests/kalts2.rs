//! Package a4: the skills of char_1052_kalts2.
use super::token_projectile::prefab_node;
use super::*;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{CardRef, PlayerSide, Reason, Spawn, SpawnResult};
use crate::entity::card::{CardBuff, Lifetime};
use crate::entity::{AbilityEvent, Aim, SkillEvent};
use crate::parts::behaviour::counter::Count;
use crate::stage::AssetKind::Character;
use crate::stage::{GameData, GridPosition, Input, Member, Run};

const KEY: &str = "char_1052_kalts2";
const CARDS: [u32; 3] = [0x8000_0003, 0x8000_0004, 0x8000_0005];
const SPOTS: [GridPosition; 3] = [
    GridPosition { row: 4, col: 5 },
    GridPosition { row: 3, col: 4 },
    GridPosition { row: 3, col: 6 },
];
const FREE: Spawn = Spawn {
    manual: false,
    strict: false,
    free: true,
    force: true,
    ignore_advanced: false,
    keep_state: false,
};

/// Her and two others, all of them deployed.
fn squad(skill: i32) -> (Battle, [InstanceId; 3]) {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    let member = |(card, key): (u32, &str)| Member {
        card,
        character: key.into(),
        phase: if key == KEY { 2 } else { 0 },
        level: 1,
        favor: 0,
        potential: 0,
        skill: if key == KEY { skill } else { -1 },
        skill_level: if key == KEY { 7 } else { 0 },
        skin: None,
        module: None,
    };
    let keys = [KEY, "char_500_noirc", "char_502_nblade"];
    let input = Input {
        squad: CARDS.into_iter().zip(keys).map(member).collect(),
        ..Input::default()
    };
    let run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    let ids = [0, 1, 2].map(|i| {
        let c = card(&b, i);
        match b.spawn_card(c, SPOTS[i], 2, FREE) {
            SpawnResult::Succeeded(Some(id)) => id,
            _ => panic!("{i} did not deploy"),
        }
    });
    for _ in 0..60 {
        b.on_tick(|_, _| {});
    }
    (b, ids)
}
fn card(b: &Battle, i: usize) -> CardRef {
    b.find_card(PlayerSide::Default, CARDS[i]).unwrap()
}
fn shot(b: &mut Battle, id: InstanceId, to: Aim) -> InstanceId {
    let data = crate::stage::prefab::shipped::Shipped::open()
        .projectile("projectile_chr_kalts2_s3_2")
        .unwrap();
    let a = b.named_ability(id, "StartTransporting").unwrap();
    let shot = b.launch(Launch {
        data: &data,
        from: Origin::Ability(a),
        start: Aim::Fixed([5., 3., 0.]),
        target: to,
    });
    shot.unwrap()
}
fn transport(name: &str, field: &str) -> ActionList {
    checked_node(prefab_node(Character, KEY, name), field)
}

/// 26968F4: SpellOn of either child counts at the group, whatever else it does.
#[test]
fn a_shot_of_either_child_counts_once_at_the_group() {
    let (b, [id, ..]) = squad(1);
    let find = |path| {
        let mut parts = b.unit(id).parts.iter();
        parts.find(|a| b.ability(a).path == path).unwrap().clone()
    };
    let group = find(-3067727881558729121);
    for child in [285691056112426591, -4301081198235787681] {
        let child = find(child);
        for (event, expected) in [(AbilityEvent::SpellEnd, 0), (AbilityEvent::SpellOn, 1)] {
            let mut b = b.clone();
            let i = b.behaviour_index::<Count>(&group).unwrap();
            let count = b.behaviour_mut::<Count>(&group, i);
            *count = Count::default();
            count.maximum = 5;
            b.ability_event(&child, event);
            assert_eq!(b.behaviour::<Count>(&group, i).used, expected);
        }
    }
}

/// 32648B0, with BUFF_SOURCE.
#[test]
fn the_shield_needs_a_source_of_the_second_phase() {
    let list = node(
        "kalts2_t_2[s2]",
        "FilterCharacterEvolvePhase",
        "_phaseLevel",
    );
    let (mut b, [id, other, _]) = squad(0);
    let enemy = moving_enemy(&mut b);
    for (source, expected) in [(id, true), (other, false), (enemy, false)] {
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, other, source));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
    }
}

/// 33522E0: an operator on the next row covers her, a token does not. 3353FF8 only draws.
#[test]
fn she_fades_behind_an_operator_above_her() {
    let key = "kalts2_dither_ctrl";
    let covered = pick(&template(key), "Kalts2CheckShouldTriggerDither")
        .unwrap()
        .clone();
    let covered = checked_node(covered, "_target");
    let fade = node(key, "SetDitherIntensityOnAnimatorBehaviour", "_target");
    for token in [false, true] {
        let (mut b, below, above) = edited_neighbours(|run| {
            if token {
                run.squad[1].profession = 128;
            }
        });
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, below, below));
        assert_eq!(b.run_actions(&covered, None, BUFF, &mut s), !token);
        s.buff = Some(attach(&mut b, above, above));
        assert!(!b.run_actions(&covered, None, BUFF, &mut s));
        assert!(b.run_actions(&fade, None, BUFF, &mut s));
        s.buff = None;
        assert!(!b.run_actions(&fade, None, BUFF, &mut s));
    }
}

/// 31A6E0C: the cell of the shot goes to the named ability of a source that lives.
#[test]
fn the_ability_learns_where_she_flies() {
    let list = transport("AssignProjectileGridPosToAbilityBB", "_abilityName");
    let (mut b, [id, ..]) = squad(2);
    let mut s = b.snapshot();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let own = shot(&mut b, id, Aim::Tile(SPOTS[1]));
    s.projectile = Some(own);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let a = b.named_ability(id, "StartTransporting").unwrap();
    let board = b.board(Some(&b.ability(&a).board));
    assert_eq!(board.int("kalts2_row"), Some(3));
    assert_eq!(board.int("kalts2_col"), Some(5));
    b.suicide(id, true, true);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

/// 335880C: she lands where her card could be placed, and dies anywhere else.
#[test]
fn she_lands_only_where_she_can_be_placed() {
    let list = transport("Kalts2S3CheckAbleToLand", "_targetType");
    let (b, [id, ..]) = squad(2);
    let free = Spawn {
        ignore_advanced: true,
        ..Spawn::default()
    };
    let c = card(&b, 0);
    let fits = |b: &Battle, at| (0..4).any(|d| b.check_facing(c, at, d, free, false));
    let good = b.all_tiles().find(|&at| fits(&b, at)).unwrap();
    // A road, which is no place for a ranged operator.
    let bad = GridPosition { row: 3, col: 5 };
    assert!(!b.tile(bad).highland && !fits(&b, bad));
    for (to, lands) in [
        (Some(good), true),
        (Some(bad), false),
        (Some(SPOTS[1]), false),
        (None, false),
    ] {
        let mut b = b.clone();
        let own = shot(&mut b, id, Aim::Tile(SPOTS[1]));
        match to {
            Some(at) => b.trace_target(own, &Aim::Tile(at)),
            None => b.trace_target(own, &Aim::None),
        }
        let mut s = b.snapshot();
        s.source = Some(id);
        s.projectile = Some(own);
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), lands, "{to:?}");
        assert_eq!(b.alive(id), lands, "{to:?}");
    }
}

const WITHDRAW: &str = "kalts2_s_3[withdraw]";
const CHECKER: &str = "kalts2_buildable_checker";

fn shared(b: &mut Battle, id: InstanceId) -> (Option<i32>, String, String) {
    let board = b.shared_data(id);
    let text = |key| board.text(key).unwrap_or_default().to_owned();
    (board.int("cnt"), text("card_uid_1"), text("card_uid_2"))
}

/// 3366DC0 and 334121C, then OnInit 2A5D6A8 on the pooled recorder: its own count is still there.
#[test]
fn the_recorder_hands_two_cards_over_and_counts_them_again() {
    let affect = node(
        WITHDRAW,
        "Kalts2S3RecordSkillAffectedCardInfo",
        "_targetType",
    );
    let save = transport("Kalts2S3RecordCardInfoToSharedBlackboard", "_sourceType");
    let (mut b, [id, one, two]) = squad(2);
    let own = shot(&mut b, id, Aim::Tile(SPOTS[1]));
    let mut s = b.snapshot();
    // Without her recorder nothing is recorded.
    s.buff = Some(attach(&mut b, id, one));
    assert!(!b.run_actions(&affect, None, BUFF, &mut s));
    for (target, expected) in [
        (one, (Some(1), CARDS[1].to_string(), "0".to_owned())),
        (two, (Some(2), CARDS[1].to_string(), CARDS[2].to_string())),
        (one, (Some(3), CARDS[1].to_string(), CARDS[2].to_string())),
    ] {
        s.projectile = None;
        s.buff = Some(attach(&mut b, target, id));
        assert!(b.run_actions(&affect, None, BUFF, &mut s));
        assert!(!b.run_actions(&save, None, BUFF, &mut s));
        s.projectile = Some(own);
        assert!(b.run_actions(&save, None, BUFF, &mut s));
        assert_eq!(shared(&mut b, id), expected);
    }
    let inherit = "kalts2_restore_skill_progress";
    b.shared_data(id).put(inherit, V::Number(1.));
    b.skill_event(id, SkillEvent::OnInit);
    assert_eq!(shared(&mut b, id), (Some(0), "0".into(), "0".into()));
    assert!(b.run_actions(&save, None, BUFF, &mut s));
    let twice = (Some(6), CARDS[1].to_string(), CARDS[2].to_string());
    assert_eq!(shared(&mut b, id), twice);
    // Without the mark nothing is taken over, and only the first card is forgotten.
    b.shared_data(id).put(inherit, V::Number(0.));
    b.skill_event(id, SkillEvent::OnInit);
    assert!(b.run_actions(&save, None, BUFF, &mut s));
    assert_eq!(
        shared(&mut b, id),
        (Some(6), "0".into(), CARDS[2].to_string())
    );
}

/// Where the card `i` can go.
fn places(b: &Battle, i: usize) -> Vec<GridPosition> {
    let how = Spawn::default();
    let fits = |&at: &GridPosition| b.check_facing(card(b, i), at, 1, how, false);
    b.all_tiles().filter(fits).collect()
}

/// 3340C2C and 2A5E3A8: a withdrawn card can only come back into the range of her who withdrew it.
#[test]
fn a_withdrawn_card_returns_only_into_her_range() {
    let check = node(
        WITHDRAW,
        "Kalts2S3ApplyExtraBuildableChecker",
        "_targetType",
    );
    let cancel = node(
        "kalts2_s_3_interrupt",
        "Kalts2S3CancelExtraBuildableChecker",
        "_sourceType",
    );
    let affect = node(
        WITHDRAW,
        "Kalts2S3RecordSkillAffectedCardInfo",
        "_targetType",
    );
    let (mut b, [id, one, _]) = squad(2);
    let (before, others) = (places(&b, 1), places(&b, 2));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, one, id));
    assert!(b.run_actions(&affect, None, BUFF, &mut s));
    assert!(b.run_actions(&check, None, BUFF, &mut s));
    let near = places(&b, 1);
    let mut expected = before.clone();
    expected.retain(|at| b.attack_contains(id, at.center(), false));
    assert_eq!(near, expected);
    assert!(!near.is_empty() && near.len() < before.len());
    assert_eq!(places(&b, 2), others);
    s.buff = Some(attach(&mut b, id, id));
    let mut gone = b.clone();
    assert!(b.run_actions(&cancel, None, BUFF, &mut s));
    assert_eq!(places(&b, 1), before);
    // Her death ends it by itself: OnOwnerFinish 2A5DA1C.
    gone.unit_mut(id).finish_reason = Some(Reason::MoveLikeRespawnSelf);
    gone.skill_event(id, SkillEvent::Leave);
    assert_eq!(places(&gone, 1), near);
    gone.unit_mut(id).finish_reason = Some(Reason::Withdraw);
    gone.skill_event(id, SkillEvent::Leave);
    assert_eq!(places(&gone, 1), before);
}

/// 3339D10: the recorded cards lose what the withdrawal gave them. A third one makes it forget the second.
#[test]
fn an_interrupted_skill_takes_its_card_buffs_back() {
    let rows = |name| node("kalts2_s_3_interrupt", name, "_sourceType");
    let (punish, reset) = (
        rows("Kalts2S3ApplyPunishBuff"),
        rows("Kalts2S3ResetCardRecord"),
    );
    let affect = node(
        WITHDRAW,
        "Kalts2S3RecordSkillAffectedCardInfo",
        "_targetType",
    );
    let (mut b, [id, one, two]) = squad(2);
    let keys = [
        "kalts2_s_3[card_buff]",
        "char_angel2_target_free",
        CHECKER,
        "other",
    ];
    for (i, key) in [1, 2].into_iter().flat_map(|i| keys.map(|key| (i, key))) {
        let buff = CardBuff {
            checker: None,
            key: key.into(),
            board: Blackboard::default(),
            ratio: false,
            owner: ObjectPtr::NULL,
            stack_key: String::new(),
            advance: 0,
            uid: None,
            source: None,
            life: Lifetime::Next,
        };
        let c = card(&b, i);
        b.add_card_buff(c, buff);
    }
    let left = |b: &Battle, i| b.card(card(b, i)).buffs.len();
    let mut s = b.snapshot();
    for (affected, reset_first, expected) in [
        (&[][..], false, [4, 4]),
        (&[one], false, [2, 4]),
        (&[one, two], false, [2, 2]),
        (&[one, two, one], false, [2, 4]),
        (&[one, two], true, [4, 4]),
    ] {
        let mut b = b.clone();
        for &target in affected {
            s.buff = Some(attach(&mut b, target, id));
            assert!(b.run_actions(&affect, None, BUFF, &mut s));
        }
        s.buff = Some(attach(&mut b, id, id));
        if reset_first {
            assert!(b.run_actions(&reset, None, BUFF, &mut s));
        }
        assert!(b.run_actions(&punish, None, BUFF, &mut s));
        assert_eq!([left(&b, 1), left(&b, 2)], expected);
        s.buff = Some(attach(&mut b, id, one));
        assert!(b.run_actions(&punish, None, BUFF, &mut s));
        s.buff = Some(attach(&mut b, one, id));
        assert!(!b.run_actions(&punish, None, BUFF, &mut s));
    }
}

/// 2B334A0: of the tiles only those of her own tokens are left.
#[test]
fn she_transports_to_her_own_token() {
    let (mut b, [id, other, _]) = squad(2);
    let token = b.token_card(id).expect("her token");
    let at = GridPosition { row: 3, col: 7 };
    let SpawnResult::Succeeded(Some(_)) = b.spawn_card(token, at, 1, FREE) else {
        panic!("the token did not deploy");
    };
    for (owner, expected) in [(id, vec![at]), (other, vec![])] {
        let mut searches = crate::entity::Searches::default();
        let slot = crate::stage::prefab::shipped::shipped_selector(
            "character/char_1052_kalts2",
            -1596075085870178721,
            &mut searches,
        );
        b.unit_mut(owner).searches = searches.into();
        b.set_up_searches(owner);
        let sel = b.unit(owner).selectors[slot.0].clone();
        let a = b.named_ability(id, "StartTransporting").unwrap();
        b.reset_selector(&sel, &b.targeting(&a), None);
        let mut tiles = vec![SPOTS[0], at, SPOTS[1], GridPosition { row: 3, col: 5 }];
        let filter = crate::parts::tile_filters(43).unwrap().shorten;
        filter(&mut b, &sel, &mut tiles);
        assert_eq!(tiles, expected);
    }
}
