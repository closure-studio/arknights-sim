use super::*;
use crate::engine::{By, action::ActionList};

/// 31B8CD8 to 31B8D78: the target leaves before the limit counts, so it takes no place.
#[test]
fn a_limit_takes_the_first_and_none_without_a_number() {
    let (key, event) = ("token_radian_tower3_s_3[normal_aoe]", Event::BuffStart);
    let damage = "token_radian_tower3_s_3[normal_aoe_damage]";
    let loaded = read(key, event, &[damage], |_| {}).unwrap();
    let first = loaded[key].lists[&event].clone();
    let field = "_removeExcludeTargetBeforeShrink";
    let counted = read(key, event, &[damage], |l| l[0][field] = json!(false));
    let counted = counted.unwrap()[key].lists[&event].clone();
    let wrong = read(key, event, &[damage], |l| {
        l[0]["_limitMaxTarget"] = json!("MISSING");
    });
    let why = wrong.err().unwrap().to_string();
    assert!(why.contains("._limitMaxTarget"), "{why}");
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(loaded));
    let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let route = b.cursor(b.main_cursor(target)).route.clone();
    let mut near = vec![target];
    for _ in 0..3 {
        let main = crate::engine::scheduler::MAIN;
        let made = b.spawn_with_route(
            main,
            "enemy_1000_gopro_2",
            route.clone(),
            &Default::default(),
        );
        near.push(made.unwrap());
    }
    b.on_tick(|_, _| {});
    let at = b.enemy(target).map_position();
    for &enemy in &near {
        b.enemy_mut(enemy).place(at);
    }
    let hits = |list: &ActionList, most: Option<f32>| {
        let mut b = b.clone();
        let mut board = Blackboard::default();
        if let Some(most) = most {
            board.put("max_target", V::Number(most));
        }
        let buff = attach(&mut b, target, id, key, Blackboard::default());
        let mut s = b.snapshot();
        s.buff = Some(buff);
        let h = b.boards.insert(board);
        let from = b.trace().unwrap().len();
        assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        let new = b.trace().unwrap()[from..].iter();
        let new = new.filter_map(|r| match &r.event {
            crate::trace::Event::BuffNew { uid, key, .. } if key == damage => Some(*uid),
            _ => None,
        });
        let new: Vec<_> = new.collect();
        assert!(!new.contains(&b.instance_uid(target)));
        new.len()
    };
    for (most, expected) in [(Some(2.), 2), (Some(9.), 3), (Some(0.), 0), (None, 0)] {
        assert_eq!(hits(&first, most), expected, "{most:?}");
    }
    // The target is the first of the list and keeps its place there.
    assert_eq!(hits(&counted, Some(2.)), 1);
}

/// 31B66E0 to 31B7520: the attack of the target names the range, and only a character has one here.
#[test]
fn the_attack_of_the_target_names_the_range() {
    let (key, event) = ("angel2_t_1[target]", Event::BuffStart);
    let field = "_useTargetRangeInsteadOfSource";
    let [by_target, by_source] = [true, false].map(|target| {
        let loaded = read(key, event, &["empty"], |l| {
            let mut node = l[4].take();
            assert_eq!(node[field], json!(true));
            node[field] = json!(target);
            *l = json!([node]);
        });
        loaded.unwrap()
    });
    let lists = [&by_target, &by_source].map(|loaded| loaded[key].lists[&event].clone());
    let (mut b, id, _) = edited_neighbours(|run| run.templates.extend(by_target));
    let [by_target, by_source] = lists;
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let at = b.ability_position(id);
    b.enemy_mut(enemy).place(at);
    b.on_tick(|_, _| {});
    let run = |list: &ActionList, target, source| {
        let mut b = b.clone();
        let buff = attach(&mut b, target, source, "empty", Blackboard::default());
        let mut s = b.snapshot();
        s.buff = Some(buff);
        let h = b.boards.insert(Blackboard::default());
        let done = b.run_actions(list, Some(&h), BUFF, &mut s);
        let mark = "angel2_t_1[target][mark]";
        let by = By::Only(Some(source));
        // Whoever is an enemy of the source.
        let marked = if source == id { enemy } else { id };
        (done, b.enabled_buffs(marked, mark, by).count())
    };
    assert_eq!(run(&by_target, id, enemy), (true, 1));
    assert_eq!(run(&by_source, id, enemy), (false, 0));
    assert_eq!(run(&by_target, enemy, id), (false, 0));
    assert_eq!(run(&by_source, enemy, id), (true, 1));
}
