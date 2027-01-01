//! What the readers of this module make of a shipped prefab, and of one with another number in it.
use super::super::animator::{Spine, spine};
use super::super::shipped::set_field;
use super::super::{PrefabData, Seen, hierarchy, search};
use super::*;
use crate::entity::{Graphic, MountKind, Pose};
use crate::math::round4;
use crate::read::{LoadError, Log};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::LazyLock;

static PREFABS: LazyLock<PrefabData> =
    LazyLock::new(|| PrefabData::open(Path::new("prefab_data")).unwrap());
const SABER: &str = "enemy_1002_nsabr";
/// Places in the record of it: the root, the Graphic, the FaceSwitcher, the skeleton, its HitPoint and the holder of
/// the capsule with that.
const ROOT: usize = 0;
const GRAPHIC: usize = 7;
const FACE: usize = 10;
const SKELETON: usize = 13;
const HIT: usize = 18;
const HOLDER: usize = 39;
const POSITION: usize = 2;
const SCALE: usize = 3;

fn record(key: &str) -> Vec<Value> {
    serde_json::from_str(PREFABS.enemy_record(key).unwrap()).unwrap()
}
fn bits(v: impl IntoIterator<Item = f32>) -> Value {
    let text = |v: f32| format!("{:08x}", v.to_bits());
    v.into_iter().map(text).collect()
}
/// What `read` makes of the record.
fn within<T>(
    record: Vec<Value>,
    read: impl FnOnce(&Faults<'_>, &Hierarchy<'_>) -> Checked<T>,
) -> std::result::Result<T, LoadError> {
    let (file, record, seen) = (Path::new("test"), Value::from(record), Seen::default());
    let h = hierarchy(file, &record, &PREFABS.schema, &seen).unwrap();
    Log::load(|log| Faults::read(|f| read(f, &h)).map_err(|why| log.broken(file, "test", &why)))
}
fn saber(edit: impl FnOnce(&mut Vec<Value>)) -> std::result::Result<EnemyPrefab, LoadError> {
    let mut record = record(SABER);
    edit(&mut record);
    within(record, read)
}
/// It with this value in the `field` of the component `class`.
fn with(class: &str, field: &str, value: Value) -> EnemyPrefab {
    saber(|r| set_field(&PREFABS.schema, r, Some(class), field, value)).unwrap()
}
fn near(a: Vec2, b: Vec2) -> bool {
    (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
}

/// 57A598, 56E330: any size and any place of its object give a shape of their own.
#[test]
fn a_capsule_of_any_size_is_read_with_the_place_of_its_object() {
    let sized = |width: f32, height: f32, edit: fn(&mut Vec<Value>)| {
        let own = saber(|r| {
            let size = bits([width, height]);
            set_field(
                &PREFABS.schema,
                r,
                Some("CapsuleCollider2D"),
                "m_Size",
                size,
            );
            edit(r);
        });
        own.unwrap().body.solid.unwrap()
    };
    let own = sized(0.24, 0.4, |_| {});
    assert!((own.radius - 0.12).abs() < 1e-6, "{own:?}");
    let [low, high] = own.ends;
    assert!(near((low.0, low.1.min(high.1)), (0., -0.18)), "{own:?}");
    assert!(near((high.0, low.1.max(high.1)), (0., -0.02)), "{own:?}");
    assert_eq!((own.round, own.layer), (false, 19));
    // Twice as wide in the world it is as wide as high, whose caps lie next to each other.
    let wide = sized(0.2, 0.4, |r| r[HOLDER][2][SCALE] = bits([2., 1., 1.]));
    assert!((wide.radius - 0.2).abs() < 1e-6, "{wide:?}");
    assert!((wide.ends[0].1 - wide.ends[1].1).abs() < 0.005, "{wide:?}");
    // A quarter turn, and half a tile to the right.
    let turned = sized(0.24, 0.4, |r| {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        r[HOLDER][2][1] = bits([0., 0., half, half]);
        r[HOLDER][2][POSITION] = bits([0.5, 0., 0.]);
    });
    assert!(
        turned.ends.iter().all(|end| end.1.abs() < 1e-6),
        "{turned:?}"
    );
    let [a, b] = turned.ends.map(|end| end.0);
    assert!(near((a.min(b), a.max(b)), (0.52, 0.68)), "{turned:?}");
    // An object that is off has no collider.
    let off = saber(|r| r[HOLDER - 1][2][4] = json!(false)).unwrap();
    assert!(off.body.solid.is_none());
}

#[test]
fn sphond_root_is_reset_but_child_colliders_keep_their_scale() {
    let mut rows = record("enemy_1122_sphond_2");
    let original = within(rows.clone(), read).unwrap();
    rows[1][2][1] = bits([0., 0., 0., 1.]);
    rows[1][2][SCALE] = bits([1., 1., 1.]);
    let reset = within(rows, read).unwrap();
    assert_eq!(original.holder, reset.holder);
    assert_eq!(
        original.body.solid.map(|s| s.ends),
        reset.body.solid.map(|s| s.ends)
    );
    let baseline = saber(|_| {}).unwrap().body.solid.unwrap();
    let scaled = saber(|r| r[HOLDER][2][SCALE] = bits([2., 2., 2.]))
        .unwrap()
        .body
        .solid
        .unwrap();
    assert_eq!(scaled.radius, baseline.radius * 2.);
}

/// 58F4B8, 2B8C910-9D8 and 2B8F368: how its body looks for contacts, and the radius of the first collider of its
/// root, which is none without one.
#[test]
fn a_body_has_the_mode_and_the_radius_of_its_prefab() {
    let mode = |mode: i32| {
        with("Rigidbody2D", "m_CollisionDetection", json!(mode))
            .body
            .continuous
    };
    assert_eq!([mode(0), mode(1)], [false, true]);
    let radius = |key: &str| PREFABS.fighter(key).radius;
    assert_eq!((radius("enemy_10072_mpprhd"), radius(SABER)), (0., 0.1));
}

/// Each of these fields is what its enemy gets.
#[test]
fn the_switches_of_an_enemy_are_those_of_its_prefab() {
    let on = |field| with("Enemy", field, json!(1));
    let plain = saber(|_| {}).unwrap();
    let truths = |own: &EnemyPrefab| {
        [
            own.specific_exit,
            own.spine.is_some(),
            own.only_on_start,
            own.idle_born,
            own.cannot_exit,
            own.always_check,
        ]
    };
    assert_eq!(truths(&plain), [false; 6]);
    let fields = [
        "_useSpecificReachExitAnim",
        "_useSpineLikeHeightUpdate",
        "_onlyDelayToBornOnTileStart",
        "_idleWhenBorn",
        "_canNotExit",
        "_alwaysCheckCurrentPoint",
    ];
    for (i, field) in fields.into_iter().enumerate() {
        assert_eq!(
            truths(&on(field)),
            [0, 1, 2, 3, 4, 5].map(|own| own == i),
            "{field}"
        );
    }
    let delay = with("Enemy", "_delayToBorn", bits([0.5])[0].clone());
    assert_eq!((plain.delay, delay.delay), (0., 0.5));
    let sides = [0, 1, 2].map(|side| with("Enemy", "_sideTypeIndex", json!(side)).side);
    assert_eq!(
        sides,
        [BattleSide::Ally, BattleSide::Enemy, BattleSide::Neutral]
    );
    assert_eq!(with("Enemy", "_specificBlockMask", json!(2)).blocks, 2);
    let words = |a: &str, b: &str| [a.to_owned(), b.to_owned()];
    let pairs = vec![
        words("buff_yin", "buff_yin"),
        words("buff_yang", "buff_yang"),
    ];
    for (value, expected) in [
        (json!([0, pairs, ["SANDBOX_FACTORY"]]), BlockCondition::None),
        (
            json!([1, pairs, []]),
            BlockCondition::AnyPair(pairs.clone()),
        ),
        (json!([1, [], []]), BlockCondition::AnyPair(Vec::new())),
        (
            json!([2, pairs, []]),
            BlockCondition::SamePairs(pairs.clone()),
        ),
        (
            json!([3, [], ["SANDBOX_FACTORY"]]),
            BlockCondition::Tag(vec!["SANDBOX_FACTORY".into()]),
        ),
    ] {
        assert_eq!(
            with("Enemy", "_specialBlockCondition", value).block,
            expected
        );
    }
}

/// 2BC8CAC, 26B45C0, 26B0A34, 26B0CA4: the points go by the links of the animator and through each node on their
/// way, with the scale of each axis.
#[test]
fn a_point_goes_through_the_nodes_of_its_animator() {
    let graphic = |edit: fn(&mut Vec<Value>)| {
        let mut record = record(SABER);
        edit(&mut record);
        let read = |f: &Faults<'_>, h: &Hierarchy<'_>| {
            let mut all = h.components.values();
            let own = all
                .find(|c| short(c.name) == "SingleSpineAnimator")
                .unwrap();
            spine(f, h, own, ([0.; 3], [0., 1.]), 0)
        };
        within(record, read).unwrap()
    };
    let facing = |left| Pose {
        holder: None,
        left,
        back: false,
        turn: None,
    };
    let at = |own: &Graphic, left, point| {
        let [x, ..] = own.point(point, facing(left));
        round4(x)
    };
    let sides = |own: &Spine| [false, true].map(|left| at(&own.graphic, left, [1., 0., 0.]));
    // Beside the points without a node, which take that of the animator.
    let apart = |own: Spine| {
        let named = own.elsewhere.into_iter();
        named
            .filter(|(kind, _)| !own.bare.contains(kind))
            .collect::<Vec<_>>()
    };
    let plain = graphic(|_| {});
    assert_eq!(sides(&plain), [0.24, -0.24]);
    assert_eq!(apart(graphic(|_| {})).len(), 0);
    // By its link and not by its name.
    let named = graphic(|r| r[SKELETON - 1][2][2] = json!("Front"));
    assert_eq!(sides(&named), [0.24, -0.24]);
    // As 1112_emppnt and 1196_msfyin have it: an axis of its own, and one that is turned over.
    let signed = graphic(|r| r[GRAPHIC][2][SCALE] = bits([-0.4, 0.2, 0.24]));
    assert_eq!(sides(&signed), [-0.4, 0.4]);
    let height = |own: &Spine| {
        let foot = own.graphic.point([0.; 3], facing(false))[1];
        own.graphic.point([0., 1., 0.], facing(false))[1] - foot
    };
    assert_eq!(round4(height(&signed) / height(&plain)), round4(0.2 / 0.24));
    // The FaceSwitcher goes to the other side with the face, and the skeleton only turns.
    let beside = graphic(|r| r[FACE][2][POSITION] = bits([0.5, 0., 0.]));
    assert_eq!(sides(&beside), [0.36, -0.36]);
    let inside = graphic(|r| r[SKELETON][2][POSITION] = bits([0.5, 0., 0.]));
    assert_eq!(sides(&inside), [0.36, -0.12]);
    // A point beside the skeleton does not turn with it.
    let beside = graphic(|r| {
        let id = r[HIT][0].clone();
        r[HIT][2][5] = json!([0, r[GRAPHIC][0]]);
        let left = r[SKELETON][2][4].as_array_mut().unwrap();
        left.retain(|own| own[1] != id);
        r[GRAPHIC][2][4]
            .as_array_mut()
            .unwrap()
            .push(json!([0, id]));
    });
    let beside = apart(beside);
    let [(kind, Some(own))] = &beside[..] else {
        panic!("{beside:?}");
    };
    assert_eq!(*kind, MountKind::HIT);
    assert_eq!(
        [false, true].map(|left| at(own, left, [1., 0., 0.])),
        [0.24; 2]
    );
}

/// 3071CE8-D58: an aura has the colliders below it, with or without a range beside it.
#[test]
fn an_aura_without_a_range_has_its_colliders() {
    let auras = within(record("enemy_1397_dhtsxt"), |f, h| {
        let mut found = Vec::new();
        for c in h
            .components
            .values()
            .filter(|c| short(c.name) == "AuraAbility")
        {
            let mut beside = own(h, c.owner);
            let bare = !beside.any(|c| modes::is_range(c.name));
            found.push((bare, c.id, search::touched(f, h, c, None)?));
        }
        Ok(found)
    });
    let auras = auras.unwrap();
    let (_, own, (id, range)) = auras.iter().find(|aura| aura.0).unwrap();
    assert_eq!((own, range.solid, range.reads_board), (id, None, false));
    let text = format!("{:?}", range.class);
    assert_eq!(text.matches("Circle {").count(), 1, "{text}");
}

#[test]
fn dufrbl_import_metadata_does_not_admit_an_unknown_script() {
    let mut rows = record("enemy_1177_dufrbl");
    within(rows.clone(), read).unwrap();
    let import = rows
        .iter_mut()
        .find(|r| r[1] == "Torappu.Fx.EffectImportData")
        .unwrap();
    let mut unknown = record("enemy_1579_nstmom")
        .into_iter()
        .find(|r| r[1] == "md4:00000000000000000000000000000000")
        .unwrap();
    unknown[1] = json!("Torappu.Battle.Act47SideBattleManager");
    unknown[0] = import[0].clone();
    unknown[2][0] = import[2][0].clone();
    *import = unknown;
    let error = within(rows, read).err().unwrap().to_string();
    assert!(
        error.contains("no part is registered for Torappu.Battle.Act47SideBattleManager"),
        "{error}"
    );
}

#[test]
fn tiles_r4_smtree_fixed_mount_snapshot_is_not_played_at_runtime() {
    let mut tree = record("enemy_2047_smtree");
    let original = within(tree.clone(), read).unwrap();
    set_field(
        &PREFABS.schema,
        &mut tree,
        Some("FixedMountPoint"),
        "_snapshotTime",
        json!("3f800000"),
    );
    let changed = within(tree, read).unwrap();
    assert_eq!(
        (original.holder, original.soles),
        (changed.holder, changed.soles)
    );
}

/// What nobody reads is refused wherever it is.
#[test]
fn what_no_table_has_is_refused_at_the_root_too() {
    let class = "Torappu.Battle.Act47SideBattleManager";
    let source = record("enemy_1579_nstmom");
    let script = source
        .into_iter()
        .find(|own| own[1] == "md4:00000000000000000000000000000000")
        .map(|mut own| {
            own[1] = json!(class);
            own
        })
        .unwrap();
    for node in [ROOT, HOLDER - 1] {
        let why = saber(|r| {
            let mut script = script.clone();
            script[2][0] = json!([0, r[node][0]]);
            let parts = r[node][2][0].as_array_mut().unwrap();
            parts.push(json!([[0, script[0]]]));
            r.push(script);
        });
        let why = why.err().unwrap().to_string();
        assert!(
            why.contains(&format!("no part is registered for {class}")),
            "{node}: {why}"
        );
    }
}

/// Unit.OnAwake 2BD030C-328: without a link it is the first animator below the root in their order there, also of an
/// object that is off. A link that leads nowhere is another thing.
#[test]
fn an_enemy_without_a_link_takes_the_first_animator_below_it() {
    let link = |r: &mut Vec<Value>, value| {
        set_field(&PREFABS.schema, r, Some("Enemy"), "_animator", value);
    };
    let place = |r: Vec<Value>| within(r, read).map(|own| (own.holder, own.soles));
    for key in ["enemy_1294_duchns", "enemy_1561_crzjdg_2"] {
        let own = record(key);
        let id = own.iter().find(|o| o[1] == "Torappu.Battle.EmptyAnimator");
        let id = id.unwrap()[0].clone();
        let mut linked = own.clone();
        link(&mut linked, json!([0, id]));
        assert_eq!(place(own).unwrap(), place(linked).unwrap(), "{key}");
    }
    let linked = place(record(SABER)).unwrap();
    let without = |edit: fn(&mut Vec<Value>)| {
        let mut own = record(SABER);
        link(&mut own, json!([0, 0]));
        edit(&mut own);
        place(own).unwrap()
    };
    assert_eq!(without(|_| {}), linked);
    let mut lost = record(SABER);
    link(&mut lost, json!([0, 7]));
    let why = place(lost).unwrap_err().to_string();
    assert!(why.contains("_animator"), "{why}");
}

#[test]
fn a_const_muzzle_of_an_enemy_stays_where_it_is() {
    for key in [
        "enemy_1590_muama",
        "enemy_1591_mutwin",
        "enemy_1591_mutwin_2",
    ] {
        let why = within(record(key), read).err().map(|e| e.to_string());
        assert!(!why.unwrap_or_default().contains("ConstMuzzle"), "{key}");
    }
}
