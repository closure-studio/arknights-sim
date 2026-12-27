use super::{Faults, shipped::Shipped};
use crate::engine::{
    Attribute, BattleController, Buff, Flag, Fp, InstanceId, RangeOptions, SelectorRef,
    TargetOptions, Validator, edited_neighbours,
};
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
        let tiles = h.components[&h.ids[&path]].name.ends_with("TileSelector");
        Faults::read(|f| Ok(super::selector(f, h, Some(path), tiles)?.set_up(&mut searches)))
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

fn enemy(b: &BattleController) -> InstanceId {
    b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0
}
fn mark(b: &mut BattleController, id: InstanceId, key: &str, flags: Vec<Flag>) {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            flags,
            modifiers: vec![],
            lifetime: None,
        },
    )
    .unwrap()
    .unwrap();
}
fn pick(b: &mut BattleController, s: &SelectorRef, ids: &[InstanceId]) -> Vec<InstanceId> {
    let mut found = ids.to_vec();
    b.selector(s).class.clone().post_filter(b, s, &mut found);
    found
}
fn validator(key: &str, path: i64) -> Validator {
    Shipped::sample(key, &[], |_, _, h| {
        Faults::read(|f| {
            super::ability::read_validator(
                f,
                h,
                &h.components[&h.ids[&path]],
                None,
                &mut Vec::new(),
            )
        })
        .unwrap()
    })
}
fn takes(b: &mut BattleController, v: &Validator, owner: InstanceId, target: InstanceId) -> bool {
    let mut checks = vec![];
    v.set_data(&Default::default(), &mut checks);
    b.checks_take(
        v,
        &mut checks,
        &|b, o| Some(TargetOptions::bind(o, b, owner)),
        Some(owner),
        target,
        false,
    )
}

#[test]
fn w3_sorts_use_capacity_and_exclude_stuns() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let owner = enemy(&b);
    b.unit_mut(c).overwrite(Attribute::TauntLevel, Fp::from(2));
    b.unit_mut(a).overwrite(Attribute::BlockCnt, Fp::from(3));
    b.unit_mut(c).overwrite(Attribute::BlockCnt, Fp::from(2));
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_2145_cadejo",
        -5189152512585137032,
        &[],
    );
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    b.unit_mut(a).overwrite(Attribute::BlockCnt, Fp::from(2));
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    let s = selector(
        &mut b,
        owner,
        "enemy/enemy_1022_dmage",
        6555588460083539341,
        &[],
    );
    assert_eq!(pick(&mut b, &s, &[c, a]), [c]);
    mark(&mut b, c, "stun", vec![Flag::StunnedNoAmplifyDamage]);
    assert_eq!(pick(&mut b, &s, &[c, a]), [a]);
    assert!(pick(&mut b, &s, &[c]).is_empty());
}

#[test]
fn w3_validators_check_live_units_and_their_root_tiles() {
    let (mut b, low, high) = edited_neighbours(|_| {});
    let id = enemy(&b);
    let root = validator("enemy/enemy_1309_mhboar", -8687035367429690083);
    assert!(takes(&mut b, &root, id, low));
    assert!(!takes(&mut b, &root, id, high));
    let character = validator("character/char_4212_nasti", -6811677381383179945);
    assert!(takes(&mut b, &character, low, high));
    assert!(!takes(&mut b, &character, low, low));
    let tags = validator("character/char_4009_irene", 1236067826693205315);
    assert!(!takes(&mut b, &tags, low, id));
    b.enemy_mut(id).tags = vec!["seamonster".into()].into();
    assert!(takes(&mut b, &tags, low, id));
    let way = validator("character/char_4212_nasti", 7178361417577509207);
    b.enemy_mut(id).way = 2;
    assert!(takes(&mut b, &way, low, id));
    b.enemy_mut(id).way = 0;
    assert!(!takes(&mut b, &way, low, id));
}

#[test]
fn w3_validator_entries_have_independent_side_and_inversion() {
    let (mut b, owner, target) = edited_neighbours(|_| {});
    let key = "enemy/enemy_10016_sggint";
    let path = 598058282926809880;
    let s = selector(&mut b, owner, key, path, &[]);
    assert!(b.validates(&s, target));
    b.exclude_target(&s, target);
    assert!(!b.validates(&s, target));
    b.clear_excluded(&s);
    mark(&mut b, target, "enemy_sggint[block]", vec![]);
    assert!(!b.validates(&s, target));
    let id = enemy(&b);
    for (matched, ignore, expected) in [(0, 0, true), (1, 0, false), (1, 1, true)] {
        let settings = json!([[[0, -5752542510155357416i64], matched, ignore]]);
        let s = selector(
            &mut b,
            owner,
            key,
            path,
            &[("_validatorFilterSettings", settings)],
        );
        assert_eq!(b.validates(&s, id), expected);
    }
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
