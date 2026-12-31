use super::combat::awakes;
use super::common::short;
use super::*;
use crate::engine::{
    RangeData, Search, SelectorClass, SelectorData, Shape, TriggerClass, TriggerData,
};
use crate::entity::{Frame, Material, Searches, SelectorId, TriggerId};
use crate::math::EPS;
use crate::parts::target::range::Colliders;
use crate::parts::{RANGES, SELECTORS, TRIGGERS, find};
use crate::read::Rule::Scope;

#[cfg(test)]
mod a1_tests;
#[cfg(test)]
mod r3_w3;
#[cfg(test)]
mod w3_tests;

/// A selector of a prefab with the range beside it.
#[derive(Clone)]
pub(in crate::stage) struct SelectorPrefab {
    path_id: i64,
    class: Arc<dyn SelectorClass>,
    range: Option<(i64, RangeData)>,
    my_tile: Option<(i64, RangeData)>,
    children: Vec<SelectorPrefab>,
}

/// A trigger of a prefab with its selector, or with the triggers of a group.
#[derive(Clone)]
pub(in crate::stage) struct TriggerPrefab {
    path_id: i64,
    class: Arc<dyn TriggerClass>,
    selector: Option<SelectorPrefab>,
    children: Vec<TriggerPrefab>,
}

impl SelectorPrefab {
    /// It in a projectile.
    pub fn search(self) -> Search {
        Search {
            class: self.class,
            range: self.range.map(|(_, range)| range),
            my_tile: self.my_tile.map(|(_, range)| range),
            children: self.children.into_iter().map(Self::search).collect(),
        }
    }
    /// It in a unit, which has each component once.
    pub fn set_up(&self, searches: &mut Searches) -> SelectorId {
        let range = self.range.clone().map(|range| searches.range(range));
        let my_tile = self.my_tile.clone().map(|range| searches.range(range));
        let class = self.class.clone();
        let children = self.children.iter().map(|v| v.set_up(searches)).collect();
        searches.selector(
            self.path_id,
            SelectorData {
                class,
                range,
                my_tile,
                children,
            },
        )
    }
}

impl TriggerPrefab {
    pub fn set_up(&self, searches: &mut Searches) -> TriggerId {
        let selector = self.selector.as_ref().map(|own| own.set_up(searches));
        let children = self.children.iter().map(|own| own.set_up(searches));
        let children = children.collect();
        let data = TriggerData {
            class: self.class.clone(),
            selector,
            children,
        };
        searches.trigger(self.path_id, data)
    }
}

pub(super) fn any_trigger(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    path_id: i64,
) -> Checked<TriggerPrefab> {
    let component = &h.components[&h.ids[&path_id]];
    let name = short(component.name);
    let read = find(TRIGGERS, name)
        .and_then(|row| row.1)
        .ok_or_else(|| f.reject(name, Scope("not registered")))?;
    // It searches on below the object of a mode that is off, once it has awoken.
    awakes(f, h, component.owner);
    let d = &component.data;
    let class = read(&mut Raw(f, d));
    let mut children = Vec::new();
    if d.declares("_triggers") {
        // Its own selector is that of the ability (2B45BA8), and only the single-point queries ask for more.
        d.ignore(
            Unused::Native,
            &["_isOverrideSelector", "_overrideSelector"],
        );
        let missing = || f.reject("_triggers", Data("require triggers of this prefab"));
        let list = d.get("_triggers").map_err(|_| missing())?;
        for slot in list.elements().map_err(|_| missing())? {
            let child = slot.trigger(h).ok().flatten().ok_or_else(missing)?;
            children.push(any_trigger(&f.below("_triggers."), h, child.path_id)?);
        }
    }
    d.close(f);
    let class = class?;
    // Awake 2B49758 takes that on its own object.
    let selector = if class.extends() || class.finds_tiles() {
        let mut beside = h.components.values().filter(|c| c.owner == component.owner);
        let own = beside.find(|c| modes::is_selector(c.name)).map(|c| c.id);
        Some(selector(
            &f.below("selector."),
            h,
            own,
            class.finds_tiles(),
        )?)
    } else {
        None
    };
    Ok(TriggerPrefab {
        path_id,
        class,
        selector,
        children,
    })
}

/// The selector `path_id`, of `tiles` or of units.
pub(super) fn selector(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    path_id: Option<i64>,
    tiles: bool,
) -> Checked<SelectorPrefab> {
    read_selector(f, h, path_id, tiles, &mut Vec::new())
}
fn read_selector(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    path_id: Option<i64>,
    tiles: bool,
    stack: &mut Vec<i64>,
) -> Checked<SelectorPrefab> {
    let component = path_id.and_then(|id| h.components.get(h.ids.get(&id)?));
    let component =
        component.ok_or_else(|| f.reject("class", Data("require a selector of this prefab")))?;
    let name = match component.name {
        "Torappu.Battle.Tiles.RootTileSelector" => "Tiles.RootTileSelector",
        other => short(other),
    };
    let read = find(SELECTORS, name).ok_or_else(|| f.reject(name, Scope("not registered")))?;
    awakes(f, h, component.owner);
    let d = &component.data;
    if d.declares("_maxTargetModifier")
        && ability::reference(f, h, d, "_maxTargetModifier")?.is_some()
    {
        return Err(f.reject(
            "_maxTargetModifier",
            Scope("require a chain without a target count modifier"),
        ));
    }
    let mut class = if name == "ChainedSelectorWithFilter" {
        crate::parts::target::selector::chain_with_validators(
            &mut Raw(f, d),
            ability::validator(f, h, d, "_freeJumpValidator", None)?,
            ability::validator(f, h, d, "_extraValidator", None)?,
        )?
    } else {
        read(&mut Raw(f, d))?
    };
    if d.declares("_validatorFilterSettings") {
        let field = "_validatorFilterSettings";
        let missing = |_| f.reject(field, Data("require a list of validator settings"));
        let list = d.get(field).map_err(missing)?;
        let mut settings = Vec::new();
        for (i, item) in list.elements().map_err(missing)?.enumerate() {
            let at = f.below(&format!("{field}[{i}]."));
            let component = ability::reference(&at, h, &item, "validator")?
                .and_then(|k| h.components.get(&k))
                .ok_or_else(|| at.reject("validator", Data("require a local validator")))?;
            let validator = ability::read_validator(
                &at.below("validator."),
                h,
                component,
                None,
                &mut Vec::new(),
            )?;
            let mut raw = Raw(&at, &item);
            settings.push((
                validator,
                raw.truth("isMatched")?,
                raw.truth("ignoreTargetSide")?,
            ));
        }
        class = Arc::new(crate::parts::target::selector::ValidatorFilter {
            base: class,
            settings,
            exclude_succeeded: name == "AdvancedSelectorWithExCludeWhenSucceeded",
        });
    }
    let mut children = Vec::new();
    if matches!(name, "TargetRootTileSelector" | "BobbTileSelector") {
        if h.components
            .values()
            .any(|c| c.owner == 0 && c.data.declares("_actionController"))
        {
            return Err(f.reject(
                name,
                Scope("require the selector transform on a unit, not a projectile"),
            ));
        }
        let child = ability::reference(f, h, d, "_selector")?
            .and_then(|k| h.components.get(&k))
            .ok_or_else(|| f.reject("_selector", Data("require a local selector")))?;
        if child.id == component.id || stack.contains(&child.id) {
            return Err(f.reject(
                "_selector",
                Data("require acyclic local selector references"),
            ));
        }
        stack.push(component.id);
        children.push(read_selector(
            &f.below("_selector."),
            h,
            Some(child.id),
            d.is("_selectorIsTile", 1),
            stack,
        )?);
        stack.pop();
    }
    let sequence = d.declares("_firstOrderSelector");
    for field in [
        "_rangeSelectorsList",
        "_selectorGroup",
        "_firstOrderSelector",
        "_appendOrderSelector",
    ]
    .into_iter()
    .filter(|&key| d.declares(key))
    {
        let missing = || f.reject(field, Data("require acyclic local selector references"));
        if stack.contains(&component.id) {
            return Err(missing());
        }
        stack.push(component.id);
        let list = d.get(field).map_err(|_| missing())?;
        let slots: Vec<_> = if sequence {
            vec![list]
        } else {
            list.elements().map_err(|_| missing())?.collect()
        };
        for slot in slots {
            let Some(k) = slot.target(&h.ids).map_err(|_| missing())? else {
                // 2B1C214: a sequence without its first selector throws, and none ships without its second.
                f.check(!sequence, field, Data("require a selector"));
                continue;
            };
            let child = h.components.get(&k).ok_or_else(missing)?;
            children.push(read_selector(f, h, Some(child.id), tiles, stack)?);
        }
        stack.pop();
        // The override supplies preview metadata only (2B0CF88).
        if d.declares("_overrideSelector") {
            d.get("_overrideSelector")
                .and_then(|s| s.target(&h.ids))
                .map_err(|_| missing())?;
        }
    }
    let my_tile = if d.declares("_myTileRange") && Raw(f, d).truth("_alwaysIncludeMyTile")? {
        ability::reference(f, h, d, "_myTileRange")?
            .map(|k| {
                let component = h
                    .components
                    .get(&k)
                    .filter(|c| modes::is_range(c.name))
                    .ok_or_else(|| f.reject("_myTileRange", Data("require a local range")))?;
                read_range(f, h, component)
            })
            .transpose()?
    } else {
        None
    };
    d.close(f);
    let rule = Data("require a selector of units, or of tiles for a trigger of tiles");
    f.check(
        if tiles {
            class.finds_tiles()
        } else {
            class.finds_units()
        },
        name,
        rule,
    );
    // Awake 2B18FF4: a RangeSelector owns its geometry independently of a serialized limit.
    let hides = matches!(
        name,
        "AdvancedProjectileSelector"
            | "InputTargetOnlySelector"
            | "EmptyRangeSelector"
            | "ChainedSelector"
            | "ChainedSelectorWithFilter"
            | "BlockedRandomSelector"
            | "RandomSelector"
            | "EmpgrdTalentSelector"
    );
    // 2B1520C resets it for a group too, whose boxes then lie beside those of its children.
    let group = d.declares("_selectorGroup") || d.declares("_rangeSelectorsList");
    let ranged = !sequence
        && (d.declares("_limitTargetNum") || hides)
        && (!group
            || h.components
                .values()
                .any(|c| c.owner == component.owner && modes::is_range(c.name)));
    let range = ranged.then(|| range(f, h, component.owner)).transpose()?;
    Ok(SelectorPrefab {
        path_id: component.id,
        class,
        range,
        my_tile,
        children,
    })
}

/// An aura takes the range beside it or the colliders below it (3071CE8–3071D58).
pub(super) fn touched(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    aura: &Component<'_>,
    selector: Option<&SelectorPrefab>,
) -> Checked<(i64, RangeData)> {
    let owner = aura.owner;
    let below = common::subtree(h, owner).filter(|c| enemy::is_solid(c));
    let mut solids = below.map(|c| (h.nodes[c.owner].layer, c));
    let solid = solids.next();
    if let Some((_, c)) = solid {
        let plain = common::material(f, &c.data)? == Material::default();
        f.check(plain, "m_Material", Scope("require the default material"));
    }
    let solid = solid.map(|(layer, _)| layer);
    let mut beside = h.components.values().filter(|c| c.owner == owner);
    if beside.any(|c| modes::is_range(c.name)) {
        let (id, own) = range(f, h, owner)?;
        return Ok((id, RangeData { solid, ..own }));
    }
    let own = colliders(f, h, owner, true, true)?;
    if let Some((path, data)) = selector.and_then(|s| s.range.as_ref()) {
        let child = &h.components[&h.ids[path]];
        let body = |n| {
            h.components.values().find_map(|c| match &c.kind {
                Kind::Rigidbody2D(body) if c.owner == n => Some((n, body.simulated)),
                _ => None,
            })
        };
        let same_body = short(aura.name) != "ProjectileAuraAbility"
            && h.chain(child.owner).find_map(body) == Some((owner, true));
        // InitCollidersIfNot 2A9BA08 gives the radius to the circle that is there, which the aura has too.
        if same_body && short(child.name) == "CircleRange" {
            let asked = colliders(f, h, child.owner, true, false)?.shapes;
            let met = colliders(f, h, child.owner, true, true)?.shapes;
            f.check(
                own.shapes.len() == 1 && asked.len() == 1 && asked == met,
                "Collider2D",
                Scope("require the centred circle of the child range as the only collider"),
            );
            return Ok((
                *path,
                RangeData {
                    solid,
                    ..data.clone()
                },
            ));
        }
        // DoSetData (306FEC8–FF98) collects before the selector creates boxes on Attach
        // (268AE94, 2B1520C). The aura's rigidbody still hears their contacts.
        if same_body
            && matches!(
                short(child.name),
                "AutoLoadBoxRange" | "ConstBoxRange" | "Act38sideCustomBoxRange"
            )
        {
            let another = common::subtree(h, owner).any(|c| {
                c.id != *path
                    && modes::is_range(c.name)
                    && h.chain(c.owner).all(|n| h.nodes[n].active)
                    && h.chain(c.owner).find_map(body) == Some((owner, true))
            });
            f.check(
                !another,
                "range",
                Scope("require a single child range on the aura body"),
            );
            f.check(
                own.shapes.is_empty(),
                "Collider2D",
                Scope("require no other colliders beside generated aura boxes"),
            );
        }
    }
    let (turns, frames) = placement(f, h, owner);
    let data = RangeData {
        path: aura.id.into(),
        class: crate::parts::target::range::bare(own),
        turns,
        frames,
        reads_board: false,
        solid,
    };
    Ok((aura.id, data))
}

/// The range on the object `owner`, which a selector (2B18FF4) or an aura (3071C40) takes there.
pub(super) fn range(f: &Faults<'_>, h: &Hierarchy<'_>, owner: usize) -> Checked<(i64, RangeData)> {
    let mut beside = h.components.values().filter(|c| c.owner == owner);
    let range = beside.find(|c| modes::is_range(c.name));
    let range = range.ok_or_else(|| f.reject("range", Data("require one on its object")))?;
    read_range(f, h, range)
}
fn read_range(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    range: &Component<'_>,
) -> Checked<(i64, RangeData)> {
    let owner = range.owner;
    let class = short(range.name);
    let own = &f.below(&format!("{class}."));
    let read = find(RANGES, class).ok_or_else(|| f.reject(class, Scope("not registered")))?;
    let d = &range.data;
    let reads_board = d.on(own, Scope, "_useBlackboardRangeId");
    // EntityLocateRange.FetchColliders 2AA6068 takes those of the object itself alone.
    let whole = class != "EntityLocateRange";
    let mut colliders = colliders(own, h, owner, whole, false)?;
    for (field, slot) in ["_targetValidator", "_extendValidator"]
        .into_iter()
        .zip(&mut colliders.validators)
    {
        if d.declares(field) {
            if let Some(k) = ability::reference(own, h, d, field)? {
                let component = h
                    .components
                    .get(&k)
                    .ok_or_else(|| own.reject(field, Data("require a local validator")))?;
                *slot = Some(ability::read_validator(
                    own,
                    h,
                    component,
                    None,
                    &mut Vec::new(),
                )?);
            }
        }
    }
    let (turns, frames) = placement(own, h, owner);
    let class = read(&mut Raw(own, d), colliders)?;
    d.close(own);
    Ok((
        range.id,
        RangeData {
            path: range.id.into(),
            class,
            turns,
            frames,
            reads_board: reads_board?,
            solid: None,
        },
    ))
}

type Frames = [(crate::entity::Frame, f32); 4];

pub(super) fn parallel(frame: &crate::entity::Frame) -> bool {
    let [(a, b), (c, d)] = frame.axes;
    (a.abs() <= EPS && d.abs() <= EPS) || (b.abs() <= EPS && c.abs() <= EPS)
}

fn check_axes(f: &Faults<'_>, frame: &crate::entity::Frame) {
    f.check(
        parallel(frame),
        "m_LocalRotation",
        Scope("require range axes parallel to the map axes after projection"),
    );
}

/// FaceTo2d replaces localRotation, not localPosition (27B6B48, 27B6C30, 2BFE904).
/// A skill turns as a whole (2B6C8F4); a mode without a body turns its own object (2BD0FEC).
fn placement(f: &Faults<'_>, h: &Hierarchy<'_>, node: usize) -> (bool, Option<Arc<Frames>>) {
    let placement = fixture_placement(h, node);
    if let Some(frames) = &placement.1 {
        for (frame, _) in frames.iter() {
            check_axes(f, frame);
        }
    }
    placement
}

pub(super) fn fixture_placement(h: &Hierarchy<'_>, node: usize) -> (bool, Option<Arc<Frames>>) {
    let mut pivots = Vec::new();
    let mut unit = false;
    for c in h.components.values() {
        for (field, own) in [
            ("_bodyTransform", Some(c.owner)),
            ("_directionTransform", None),
        ] {
            if !c.data.declares(field) {
                continue;
            }
            unit = true;
            let object = c
                .data
                .get(field)
                .and_then(|object| object.target(&h.ids))
                .ok()
                .flatten();
            let object = object
                .and_then(|object| Some(h.components.get(&object)?.owner))
                .or(own);
            if let Some(p) = object.filter(|&o| h.chain(node).any(|n| n == o)) {
                pivots.push(p);
            }
        }
    }
    let turns = !unit || !pivots.is_empty();
    let mut chain = h.chain(node).take_while(|&n| n != 0);
    if chain.all(|n| {
        animator::identity(&h.nodes[n]) && h.nodes[n].position.map(f32::from_bits) == [0.; 3]
    }) && pivots.len() < 2
    {
        return (turns, None);
    }
    let frames = [0, 1, 2, 3].map(|d| {
        let (mut frame, z) = h.frame(node, 0, |n| pivots.contains(&n).then_some(d));
        if !pivots.is_empty() && !pivots.contains(&0) {
            let unturn = |v| crate::engine::turned_up(v, d);
            frame.axes = frame.axes.map(unturn);
            frame.origin = unturn(frame.origin);
        }
        (frame, z)
    });
    (turns, Some(Arc::new(frames)))
}

#[test]
fn r4_b1_carnival_boxes_need_the_live_environment() {
    use crate::stage::{GameData, Stage};
    let data = GameData::open(Path::new("data")).unwrap();
    let p = &*shipped::LEVEL_INPUTS;
    let stage = Stage::load(&data, "act38side_01", p).unwrap();
    let env = stage
        .effects
        .env
        .iter()
        .find(|e| e.key == "env_020_act38side")
        .unwrap()
        .clone();
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let own = shipped::Shipped::sample("token/trap_186_cnvfwks", &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| short(c.name) == "Act38sideCustomBoxRange")
            .unwrap();
        Faults::read(|f| range(f, h, c.owner)).unwrap().1
    });
    let class = own.class.clone();
    let r = b.make_free_range(own);
    class.initialized(&mut b, &r, id);
    assert!(b.range_shapes(&r).is_empty());
    b.create_env(env, None);
    class.initialized(&mut b, &r, id);
    assert_eq!(b.range_shapes(&r).len(), 2);
    assert_eq!(b.find_tiles_in_range(&r, (4., 3.)).len(), 5);
}

#[test]
fn circle_collider_overlap_fixed_uses_the_offset() {
    let log = Log::default();
    let file = std::path::Path::new("prefab_data/schema.json");
    let raw = log.json(file).unwrap();
    let types = schema(&log, file, raw).unwrap();
    let file = std::path::Path::new("prefab_data/enemy/enemy_7028_xbscp.json");
    let mut record = log.json(file).unwrap();
    record[90][2][7] = serde_json::json!(["3f000000", "bf800000"]);
    let seen = Seen::default();
    let mut h = hierarchy(file, &record, &types, &seen).unwrap();
    let owner = h.components[&90].owner;
    let centre = |h: &Hierarchy<'_>| {
        let colliders = Faults::read(|f| colliders(f, h, owner, true, false)).unwrap();
        let Shape::Circle { center, .. } = colliders.shapes[0] else {
            panic!("expected a circle");
        };
        center
    };
    assert_eq!(centre(&h), (0., 0.));
    h.components.get_mut(&89).unwrap().name = "CircleColliderOverlapFixed";
    assert_eq!(centre(&h), (0.5, -1.));
}

/// 2AB1124, 2A9AAAC, 2A9AB30, 2A9AC10: catap2's five marked PhysicsRange circles apply m_Offset,
/// while its unmarked one stays at transform.position despite a non-zero m_Offset.
#[test]
fn catap2_physics_range_circles_respect_overlap_fixed_marker() {
    let log = Log::default();
    let file = std::path::Path::new("prefab_data/schema.json");
    let raw = log.json(file).unwrap();
    let types = schema(&log, file, raw).unwrap();
    let file = std::path::Path::new("prefab_data/character/char_1049_catap2.json");
    let record = log.json(file).unwrap();
    let seen = Seen::default();
    let h = hierarchy(file, &record, &types, &seen).unwrap();
    let mut marked = 0usize;
    let mut unmarked_zero = 0usize;
    for c in h
        .components
        .values()
        .filter(|c| c.name == "Torappu.Battle.PhysicsRange")
    {
        let got = Faults::read(|f| colliders(f, &h, c.owner, true, false)).unwrap();
        let Shape::Circle { center, .. } = got.shapes[0] else {
            panic!("expected circle");
        };
        let has_marker = h
            .components
            .values()
            .any(|o| o.owner == c.owner && o.name == "CircleColliderOverlapFixed");
        if has_marker {
            assert_ne!(center, (0., 0.));
            marked += 1;
        } else {
            assert_eq!(center, (0., 0.));
            unmarked_zero += 1;
        }
    }
    assert_eq!((marked, unmarked_zero), (5, 1));
}

/// Collider in the coordinates of the range or projectile that carries it.
pub(super) fn shape(c: &Component<'_>, use_offset: bool) -> Option<Shape> {
    let pair = |v: [u32; 2]| v.map(f32::from_bits).into();
    match c.kind {
        Kind::CircleCollider2D { radius, offset, .. } => Some(Shape::Circle {
            center: if use_offset { pair(offset) } else { (0., 0.) },
            radius: f32::from_bits(radius),
        }),
        Kind::BoxCollider2D { offset, size, .. } => Some(Shape::Box {
            center: pair(offset),
            size: pair(size),
        }),
        _ => None,
    }
}

/// 2A9AAAC.
fn overlap_fixed(h: &Hierarchy<'_>, owner: usize) -> bool {
    let mut own = h.components.values().filter(|c| c.owner == owner);
    own.any(|c| c.name == "CircleColliderOverlapFixed")
}

/// GetComponentsInChildren<CircleCollider2D>() of the root, each as a query looks for it (2A9A938) in its own object,
/// and where that object lies.
pub(super) fn circles(h: &Hierarchy<'_>) -> Vec<(Shape, Frame)> {
    let on = |c: &&Component<'_>| {
        let mut below = h.chain(c.owner).take_while(|&n| n != 0);
        matches!(c.kind, Kind::CircleCollider2D { .. }) && below.all(|n| h.nodes[n].active)
    };
    let circles = h.components.values().filter(on);
    circles
        .filter_map(|c| {
            let own = shape(c, overlap_fixed(h, c.owner))?;
            Some((own, h.frame(c.owner, 0, |_| None).0))
        })
        .collect()
}

/// What a range on the object `owner` takes from it and, with `whole`, from those below it
/// (PhysicsRange.FetchColliders 2AB1124), as it lies for a unit that faces up. In `physics` a circle lies where its
/// offset says, and not where a query looks for it.
pub(super) fn colliders(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    owner: usize,
    whole: bool,
    physics: bool,
) -> Checked<Colliders> {
    let near = |n: usize| {
        h.nodes[n].rotation.map(f32::from_bits)[..3]
            .iter()
            .all(|v| v.abs() <= EPS)
    };
    let unscaled = |n: usize| h.nodes[n].scale == [1f32.to_bits(); 3];
    let plain = h.chain(owner).all(|n| near(n) && unscaled(n));
    let mut shapes = Vec::new();
    let mut first = (0., 0.);
    for c in h.components.values() {
        let mut near_by = h.chain(c.owner).take(if whole { usize::MAX } else { 1 });
        if !c.name.ends_with("Collider2D") || !near_by.any(|n| n == owner) {
            continue;
        }
        let below = || h.chain(c.owner).take_while(|&n| n != owner);
        // GetComponentsInChildren passes over what is off.
        if !below().all(|n| h.nodes[n].active) {
            continue;
        }
        let (frame, _) = h.frame(c.owner, owner, |_| None);
        check_axes(f, &frame);
        // Its centre is the object, whatever its offset, but for one that this moves (2A99E38, 2A9AAAC).
        let fixed = overlap_fixed(h, c.owner);
        if let (true, Kind::CircleCollider2D { offset, .. }) = (shapes.is_empty(), &c.kind) {
            first = offset.map(f32::from_bits).into();
        }
        shapes.push(
            shape(c, fixed || physics)
                .ok_or_else(|| f.reject(c.name, Scope("require circles and boxes")))?
                .in_frame(frame),
        );
    }
    Ok(Colliders {
        validators: Default::default(),
        shapes,
        offset: first,
        plain,
    })
}
