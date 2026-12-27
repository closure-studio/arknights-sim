use super::{Faults, shipped::Shipped};
use crate::engine::{BattleController, InstanceId, RangeOptions, SelectorRef, edited_neighbours};
use crate::entity::{Searches, Targeting};
use serde_json::{Value, json};

fn selector(
    b: &mut BattleController,
    owner: InstanceId,
    key: &str,
    path: i64,
    changes: &[(&str, Value)],
) -> SelectorRef {
    let mut searches = Searches::default();
    let slot = Shipped::sample(key, changes, |_, _, h| {
        Faults::read(|f| Ok(super::selector(f, h, Some(path), true)?.set_up(&mut searches)))
            .unwrap()
    });
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let s = b.unit(owner).selectors[slot.0].clone();
    let targeting = Targeting {
        ability: None,
        board: Default::default(),
        purpose: 0,
        range: RangeOptions {
            id: None,
            radius: -1.,
        },
    };
    b.reset_selector(&s, &targeting, None);
    s
}

#[test]
fn w3_tile_filters() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let end = b
        .all_tiles()
        .find(|&at| &*b.tile(at).key == "tile_end")
        .unwrap();
    for flag in [0, 1] {
        let s = selector(
            &mut b,
            owner,
            "enemy/enemy_7054_xbsmi",
            5572237894066604017,
            &[("_ignoreBlackList", json!(flag))],
        );
        let mut tiles = vec![end];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(
            tiles.is_empty(),
            flag == 1,
            "2B3B498: false skips the blacklist"
        );
    }
    let at = b.root_tile(owner).unwrap();
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    for (from, removed) in [(owner, true), (enemy, false)] {
        let s = selector(
            &mut b,
            from,
            "enemy/enemy_1505_frstar",
            7712880139332712172,
            &[],
        );
        let mut tiles = vec![at, end];
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(!tiles.contains(&at), removed);
        assert!(tiles.contains(&end));
    }
    let key = "enemy/enemy_2123_dyjsww";
    let id = 339739611985193967;
    let empty = b
        .all_tiles()
        .find(|&at| {
            b.bottom(at).is_none() && !matches!(&*b.tile(at).key, "tile_end" | "tile_start")
        })
        .unwrap();
    for (name, other, expected) in [
        ("tile_end", empty, vec![end]),
        ("tile_start", empty, vec![]),
        ("tile_end", at, vec![end]),
    ] {
        let s = selector(
            &mut b,
            enemy,
            key,
            id,
            &[("_tileOrTokenIdListPreferred", json!([name]))],
        );
        let mut tiles = vec![other, end];
        let mut random = b.random_imp().clone();
        if other == empty {
            random.next();
        }
        b.selector(&s)
            .class
            .clone()
            .post_filter_tiles(&mut b, &s, &mut tiles);
        assert_eq!(tiles, expected);
        assert_eq!(b.random_imp().next(), random.next());
    }
    Shipped::sample(key, &[("_tileSortType", json!(1))], |_, _, h| {
        let errors = Faults::read(|f| super::selector(f, h, Some(id), true))
            .err()
            .unwrap();
        assert!(errors.iter().any(|(field, _)| field == "_tileSortType"));
    });
}
