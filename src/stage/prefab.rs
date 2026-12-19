use super::{Digest, LoadError};
use std::collections::BTreeMap;

const FILE: &str = "<prefab table>";
const COLUMNS: [&str; 28] = [
    "prefabKey",
    "rootScripts",
    "rootComponents",
    "rootActive",
    "rootRotation",
    "rootScale",
    "delayToBorn",
    "onlyDelayToBornOnTileStart",
    "idleWhenBorn",
    "canNotExit",
    "useSpecificReachExitAnim",
    "useSpecificDeadAnim",
    "alwaysCheckCurrentPoint",
    "useSpineLikeHeightUpdate",
    "steeringFactor",
    "maxSteeringForce",
    "halfBodyWidth",
    "height",
    "blockVolume",
    "bodyType",
    "mass",
    "collider",
    "animator",
    "mount",
    "holder",
    "holderPosition",
    "belowHolder",
    "components",
];

// Signed zeros distinguish signatures, unlike the identity checks on transforms.
// steering, force, holder x/y, height, body type; shared fields are checked alongside.
const REPLAYED_SIGNATURES: [[u32; 6]; 4] = [
    [0x41000000, 0x41200000, 0, 0xbe4ccccd, 0, 0],
    [0x41000000, 0x41200000, 0, 0xbe4e6450, 0, 0],
    [0x41000000, 0x41200000, 0x3c23d70a, 0xbe4ccccd, 0, 0],
    [0x41a00000, 0x42c80000, 0, 0, 0x3f99999a, 1],
];
const REPLAYED_CLASSES: [&str; 23] = [
    "CapsuleCollider2D",
    "CircleCollider2D",
    "MeshFilter",
    "MeshRenderer",
    "Rigidbody2D",
    "Spine.Unity.BoneFollower",
    "Spine.Unity.SkeletonAnimation",
    "SpriteRenderer",
    "Torappu.Battle.Abilities.EmptyAnimatedAbility",
    "Torappu.Battle.Abilities.MeleeAttack",
    "Torappu.Battle.Abilities.NoPreOneshotAnimation",
    "Torappu.Battle.Abilities.RangedAttack",
    "Torappu.Battle.Abilities.UberEffectEmitter",
    "Torappu.Battle.AdvancedSelector",
    "Torappu.Battle.CircleRange",
    "Torappu.Battle.Enemy",
    "Torappu.Battle.FaceSwitcher",
    "Torappu.Battle.MoveController",
    "Torappu.Battle.SelectorTrigger",
    "Torappu.Battle.ShadowController",
    "Torappu.Battle.SingleSpineAnimator",
    "Torappu.Battle.UnitMode",
    "Transform",
];

const WITNESSED_TILES: [&str; 9] = [
    "tile_road",
    "tile_floor",
    "tile_wall",
    "tile_forbidden",
    "tile_start",
    "tile_end",
    "tile_flystart",
    "tile_fence",
    "tile_empty",
];

#[derive(Clone, Copy)]
pub(crate) struct Prefab {
    pub(crate) steering_factor: f32,
    pub(crate) max_steering_force: f32,
    pub(crate) half_body_width: f32,
    pub(crate) holder: (f32, f32),
}

struct Rejection {
    column: String,
    rule: &'static str,
}

pub struct PrefabTable {
    enemies: BTreeMap<String, Result<(Prefab, u64), Rejection>>,
    pub(super) tiles: BTreeMap<String, Result<(), &'static str>>,
}

impl PrefabTable {
    pub fn parse(text: &str) -> Result<Self, LoadError> {
        let mut table = Self {
            enemies: BTreeMap::new(),
            tiles: BTreeMap::new(),
        };
        let mut lines = text.split_inclusive('\n').enumerate();
        let headers = [
            "arknights-sim-prefab-table 1",
            "resource <version>",
            "columns enemy <28 enemy columns>",
            "columns tile prefab tileKey nodes components height locateHeightOffset",
        ];
        for (i, expected) in headers.into_iter().enumerate() {
            let line = lines
                .next()
                .and_then(|(_, s)| s.strip_suffix('\n'))
                .ok_or_else(|| shape(i, expected))?;
            let valid = match i {
                1 => line
                    .strip_prefix("resource ")
                    .is_some_and(|s| !s.is_empty() && !s.contains(char::is_whitespace)),
                2 => line
                    .strip_prefix("columns enemy ")
                    .is_some_and(|s| s.split(' ').eq(COLUMNS)),
                _ => line == expected,
            };
            if !valid {
                return Err(shape(i, expected));
            }
        }
        let mut last_enemy = "";
        let mut last_tile = "";
        for (i, line) in lines {
            let line = line
                .strip_suffix('\n')
                .ok_or_else(|| shape(i, "LF line ending"))?;
            let tokens: Vec<_> = line.split(' ').collect();
            match tokens.as_slice() {
                ["enemy", fields @ ..] if last_tile.is_empty() => {
                    let row: &[&str; 28] = fields
                        .try_into()
                        .map_err(|_| shape(i, "28 enemy columns"))?;
                    if row[0] <= last_enemy {
                        return Err(shape(i, "strictly increasing enemy key"));
                    }
                    check_enemy(row).map_err(|expected| shape(i, expected))?;
                    last_enemy = row[0];
                    let result = admit(row).map(|prefab| {
                        let digest = Digest::new();
                        digest.feed(line.as_bytes());
                        (prefab, digest.0.get())
                    });
                    table.enemies.insert(row[0].to_owned(), result);
                }
                ["tile", key, tile, nodes, classes, height, offset] => {
                    if *key <= last_tile {
                        return Err(shape(i, "strictly increasing tile key"));
                    }
                    last_tile = key;
                    let absent = (*tile, *height, *offset) == ("-", "-", "-");
                    if !name(key)
                        || !decimal(nodes)
                        || !components(classes)
                        || !(absent || name(tile) && bits(height) && bits(offset))
                    {
                        return Err(shape(
                            i,
                            "tile key, serialized key, node count, components and two binary32 values (missing tile fields: -)",
                        ));
                    }
                    let base = key == tile
                        && *nodes == "1"
                        && *classes == "Torappu.Battle.Tile,Transform"
                        && *height == "00000000"
                        && *offset == "00000000";
                    let result = if !base {
                        Err("require a single base Tile with matching key and zero heights")
                    } else if !WITNESSED_TILES.contains(key) {
                        Err("require a tile key witnessed at runtime")
                    } else {
                        Ok(())
                    };
                    table.tiles.insert((*key).to_owned(), result);
                }
                _ => {
                    return Err(shape(
                        i,
                        "enemy rows followed by tile rows, one space between columns",
                    ));
                }
            }
        }
        Ok(table)
    }

    pub fn enemy_keys(&self) -> impl Iterator<Item = &str> {
        self.enemies.keys().map(String::as_str)
    }

    pub fn admit_enemy(&self, prefab_key: &str) -> Result<(), LoadError> {
        self.enemy(prefab_key).map(|_| ())
    }

    pub(super) fn enemy(&self, key: &str) -> Result<(Prefab, u64), LoadError> {
        match self.enemies.get(key) {
            Some(Ok(row)) => Ok(*row),
            Some(Err(e)) => Err(LoadError::Unsupported {
                file: FILE.into(),
                path: format!("enemy {key} {}", e.column),
                rule: e.rule,
            }),
            None => Err(LoadError::Unsupported {
                file: FILE.into(),
                path: format!("enemy {key}"),
                rule: "SPAWN requires an enemy row",
            }),
        }
    }
}

fn shape(index: usize, expected: &'static str) -> LoadError {
    LoadError::Shape {
        file: FILE.into(),
        path: format!("line {}", index + 1),
        expected,
    }
}

fn name(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn decimal(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

fn hex(s: &str, size: usize) -> bool {
    s.len() == size && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn bits(s: &str) -> bool {
    hex(s, 8)
}
fn flag(s: &str) -> bool {
    matches!(s, "0" | "1")
}
fn zero(s: &str) -> bool {
    matches!(s, "00000000" | "80000000")
}

fn vector(s: &str, size: usize) -> bool {
    let mut parts = s.split(',');
    (0..size).all(|_| parts.next().is_some_and(bits)) && parts.next().is_none()
}

fn components(s: &str) -> bool {
    let mut last = "";
    for class in s.split(',') {
        if class <= last
            || !(class.split('.').all(name)
                || class.strip_prefix("md4:").is_some_and(|id| hex(id, 32)))
        {
            return false;
        }
        last = class;
    }
    true
}

fn collider(s: &str) -> bool {
    let mut parts = s.split(':');
    let (Some(kinds), Some(radius), Some(trigger), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if kinds != "none"
        && !kinds
            .split('+')
            .all(|k| name(k) && k.ends_with("Collider2D"))
    {
        return false;
    }
    if kinds.split('+').any(|k| k == "CircleCollider2D") {
        bits(radius) && flag(trigger)
    } else {
        radius == "-" && trigger == "-"
    }
}

fn link(s: &str) -> bool {
    let Some((key, transform)) = s.split_once('=') else {
        return false;
    };
    // The row, link and assignment splits already exclude space, ';' and '='.
    if key.is_empty() || key.contains([',', ':']) {
        return false;
    }
    let Some((pos, rest)) = transform.split_once(":R") else {
        return vector(transform, 3);
    };
    vector(pos, 3)
        && rest
            .split_once(":S")
            .is_some_and(|(r, s)| vector(r, 4) && vector(s, 3))
}

fn check_enemy(r: &[&str; 28]) -> Result<(), &'static str> {
    if !name(r[0]) || !components(r[1]) || !components(r[2]) || !components(r[27]) {
        return Err("prefab key and ASCII-sorted, comma-separated component names");
    }
    if !flag(r[3]) || !r[7..14].iter().all(|s| flag(s)) {
        return Err("flags 0 or 1");
    }
    if !vector(r[4], 4)
        || !vector(r[5], 3)
        || !bits(r[6])
        || !r[14..18].iter().all(|s| bits(s))
        || !bits(r[20])
        || !(r[25] == "-,-" || vector(r[25], 2))
    {
        return Err("binary32 scalars and vectors in eight lowercase hex digits per component");
    }
    if !decimal(r[18]) || !decimal(r[19]) {
        return Err("decimal blockVolume and bodyType");
    }
    if !collider(r[21]) {
        return Err("collider types:radius:trigger (-:- without a circle)");
    }
    if !(r[22] == "-" || name(r[22]))
        || !(r[23] == "-" || r[23].split('/').all(name))
        || !name(r[24])
    {
        return Err("animator, mount path and holder name");
    }
    if r[26] != "-" && !r[26].split(';').all(link) {
        return Err("belowHolder links name=x,y,z with optional :Rx,y,z,w:Sx,y,z, or -");
    }
    Ok(())
}

fn number(bits: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(bits, 16).expect("validated binary32"))
}

fn admit(r: &[&str; 28]) -> Result<Prefab, Rejection> {
    let rotation = r[4]
        .strip_suffix(",3f800000")
        .is_some_and(|xyz| xyz.split(',').all(zero));
    let identity = r[26].split(';').all(|s| {
        s.split_once('=')
            .is_some_and(|(_, p)| p.split(',').all(zero))
    });
    for (col, passes, rule) in [
        (
            1,
            r[1] == "Torappu.Battle.Enemy,Torappu.Battle.MoveController",
            "1: require Enemy and MoveController only",
        ),
        (
            2,
            r[2] == "CircleCollider2D,Rigidbody2D",
            "2: require CircleCollider2D and Rigidbody2D only",
        ),
        (3, r[3] == "1", "3: root must be active"),
        (4, rotation, "4: rotation must be (0,0,0,1)"),
        (
            5,
            r[5] == "3f800000,3f800000,3f800000",
            "5: scale must be (1,1,1)",
        ),
        (6, r[6] == "00000000", "6: birth delay must be +0"),
        (7, r[7] == "0", "7: require 0"),
        (8, r[8] == "0", "8: require 0"),
        (9, r[9] == "0", "9: require 0"),
        (10, r[10] == "0", "10: require 0"),
        (11, r[11] == "0", "11: require 0"),
        (12, r[12] == "0", "12: require 0"),
        (13, r[13] == "0", "13: require 0"),
        (
            22,
            r[22] == "SingleSpineAnimator",
            "14: require SingleSpineAnimator",
        ),
        (
            23,
            r[23] == "Graphic/FaceSwitcher/Spine",
            "15: require Graphic/FaceSwitcher/Spine",
        ),
        (24, r[24] == "Graphic", "16: require Graphic"),
        (
            26,
            identity,
            "17: require at least one link, all positions zero and no rotation or scale suffix",
        ),
    ] {
        if !passes {
            return Err(Rejection {
                column: COLUMNS[col].into(),
                rule,
            });
        }
    }
    let signature_error = || Rejection {
        column: "signature".into(),
        rule: "18: require a replayed constants signature",
    };
    if r[25] == "-,-" {
        return Err(signature_error());
    }
    let (x, y) = r[25].split_once(',').expect("validated position");
    let prefab = Prefab {
        steering_factor: number(r[14]),
        max_steering_force: number(r[15]),
        half_body_width: number(r[16]),
        holder: (number(x), number(y)),
    };
    let signature = [
        prefab.steering_factor.to_bits(),
        prefab.max_steering_force.to_bits(),
        prefab.holder.0.to_bits(),
        prefab.holder.1.to_bits(),
        number(r[17]).to_bits(),
        r[19].parse().map_err(|_| signature_error())?,
    ];
    if prefab.half_body_width.to_bits() != 0x3e4ccccd
        || r[18] != "1"
        || r[20] != "3f800000"
        || r[21] != "CircleCollider2D:3dcccccd:1"
        || !REPLAYED_SIGNATURES.contains(&signature)
    {
        return Err(signature_error());
    }
    if let Some(class) = r[27].split(',').find(|c| !REPLAYED_CLASSES.contains(c)) {
        return Err(Rejection {
            column: format!("components {class}"),
            rule: "19: require replayed component classes only",
        });
    }
    Ok(prefab)
}
