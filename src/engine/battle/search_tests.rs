//! Selectors, triggers and ranges as the data give them, for the tests of a battle, and their own rules.
use super::buff_tests::{buff, flagged};
use super::node_tests::options;
use super::options_tests::asks;
use super::side_tests::{advance_until, four, mixed, start};
use super::talent_tests::neighbours;
use super::*;
use crate::engine::{
    Attribute, Blackboard, BlackboardValue, Buff, Flag, Given, InstanceId, ObjectPtr, Operation,
    OptionsData, RangeData, RangeOptions, SelectorClass, SelectorData, SelectorRef, Shape,
    TriggerData, TriggerRef, Validator,
};
use crate::entity::{AttributeModifier, BattleSide, Searches, SelectorId, Targeting, TriggerId};
use crate::math::Vec2;
use crate::parts::target::range::Colliders;
use crate::parts::{RANGES, SELECTORS, TRIGGERS, VALIDATORS, find};
use crate::read::{Field, Fields, Log, Result};
use crate::stage::schedule::Fragment;
use crate::stage::{GridPosition, Tile};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// What `read` makes of the fields of a table.
pub(super) fn part<T>(fields: &Value, read: impl FnOnce(&mut dyn Fields) -> Result<T>) -> T {
    let read = Log::load(|log| {
        let mut object = Field::root(log, Path::new("test"), fields).object()?;
        read(&mut object)
    });
    read.unwrap()
}

/// A selector of this `class`, which takes one enemy on the ground by its hatred but for what `changed` says.
pub(super) fn selector(class: &str, changed: Value) -> Arc<dyn SelectorClass> {
    let mut fields = json!({
        "_limitTargetNum": true,
        "_maxNum": 1,
        "_maxTargetKey": "max_target",
        "_maxTargetExtraKey": "",
        "_targetSide": "ENEMY",
        "_targetMotion": "WALK_ONLY",
        "_targetCategory": "DEFAULT",
        "_checkUnitType": false,
        "_unitTypeMask": "ALL",
        "_ignoreTargetFree": false,
        "_onlyIgnoreSomeOfTargetFreeCase": false,
        "_abnormalFlag": "E_NUM",
        "_abnormalCombo": "E_NUM",
        "_ignoreMotionMode": false,
        "_ignoreAllyTargetFree": false,
        "_ignoreHealFree": false,
        "_excludeSomeAbnormalFlags": false,
        "_excludeAbnormalFlag": "E_NUM",
        "_needProfessionMask": false,
        "_professionMask": "NONE",
        "_targetOptionHookedKeys": [],
        "_ignoreHitRange": false,
        "_forceIgnoreCamouflage": false,
        "_postFilter": 4,
        "_sortByTauntAtLast": false,
        "_excludeOwner": false,
        "_abilityInputTargetAsSortSource": false,
        "_limitedMaxTargetNumToBlockedCnt": false,
        "_allowZeroBlockCntLimit": false,
        "_secondaryFilter": 0,
        "_filterTag": "",
        "_buffKey": "",
        "_filterBuffSource": false,
        "_withoutThisBuff": false,
        "_excludeEnemyInRootTileAtFirst": "",
    });
    for (name, value) in changed.as_object().unwrap() {
        fields[name] = value.clone();
    }
    part(&fields, find(SELECTORS, class).unwrap())
}

/// A validator of this `class` for the allies, with these options changed.
pub(super) fn validator(class: &str, tags: &[&str], changed: Value) -> Validator {
    let mut options = options();
    options["targetSide"] = "ALLY".into();
    for (name, value) in changed.as_object().unwrap() {
        options[name] = value.clone();
    }
    let fields = json!({ "_tags": tags, "_targetOptions": options });
    part(&fields, find(VALIDATORS, class).unwrap())
}

/// A selector beside a range, and what an ability resets it with.
#[derive(Clone)]
pub(super) struct Finder {
    pub class: Arc<dyn SelectorClass>,
    /// The class of its range, by its colliders without one.
    pub range: Option<&'static str>,
    pub shapes: Vec<Shape>,
    pub scale: f32,
    pub offset: Vec2,
    /// The fields of the range that are not as usual.
    pub fields: Value,
    pub turns: bool,
    pub options: RangeOptions,
    pub purpose: u8,
    pub board: Blackboard,
}

impl Finder {
    pub fn new(class: Arc<dyn SelectorClass>, shapes: Vec<Shape>) -> Self {
        Self {
            class,
            range: None,
            shapes,
            scale: 1.,
            offset: (0., 0.),
            fields: json!({}),
            turns: true,
            options: RangeOptions {
                id: None,
                radius: -1.,
            },
            purpose: OptionsData::DAMAGE,
            board: Blackboard::default(),
        }
    }

    /// That of an enemy shooter, with these fields of its selector changed.
    pub fn circle(radius: f32, changed: Value) -> Self {
        let center = (0., 0.);
        let shapes = vec![Shape::Circle { center, radius }];
        Self::new(selector("AdvancedSelector", changed), shapes)
    }

    /// One for everyone in a range of this class.
    fn all(range: &'static str, fields: Value) -> Self {
        let changed = json!({ "_targetSide": "ALL", "_targetMotion": "ALL", "_postFilter": 0, "_limitTargetNum": false });
        Self {
            range: Some(range),
            fields,
            ..Self::new(selector("AdvancedSelector", changed), Vec::new())
        }
    }

    /// It below its unit, with new path IDs.
    pub fn add(&self, searches: &mut Searches) -> (SelectorId, Arc<Targeting>) {
        let circle = matches!(self.shapes.first(), Some(Shape::Circle { .. }));
        let class = if circle {
            "CircleRange"
        } else {
            "PhysicsRange"
        };
        let mut fields = json!({
            "_useTTree": false,
            "_scaleble": false,
            "_extendable": false,
            "_useBlackboardRangeId": false,
        });
        for (name, value) in self.fields.as_object().unwrap() {
            fields[name] = value.clone();
        }
        let colliders = Colliders {
            validators: Default::default(),
            shapes: self.shapes.clone(),
            offset: self.offset,
            plain: true,
        };
        let read = find(RANGES, self.range.unwrap_or(class)).unwrap();
        let data = RangeData {
            path: 0.into(),
            class: part(&fields, |f| read(f, colliders)),
            turns: self.turns,
            frames: Some(Arc::new(
                [(
                    crate::entity::Frame {
                        axes: [(self.scale, 0.), (0., self.scale)],
                        lossy: [self.scale; 2],
                        x_depth: 0.,
                        origin: (0., 0.),
                    },
                    0.,
                ); 4],
            )),
            reads_board: fields["_useBlackboardRangeId"] == true,
            solid: None,
        };
        let path = -1 - searches.selectors.len() as i64;
        let range = Some(searches.range((path, data)));
        let class = self.class.clone();
        let selector = searches.selector(
            path,
            SelectorData {
                class,
                my_tile: None,
                range,
                children: Vec::new(),
            },
        );
        let targeting = Targeting {
            ability: None,
            board: Arc::new(self.board.clone()),
            purpose: self.purpose,
            range: self.options.clone(),
        };
        (selector, Arc::new(targeting))
    }

    /// The same for the unit `id` in a battle, whose triggers begin anew.
    pub fn give(&self, battle: &mut BattleController, id: InstanceId) -> SelectorRef {
        let mut searches = Searches::clone(&battle.unit(id).searches);
        let (selector, targeting) = self.add(&mut searches);
        battle.unit_mut(id).searches = Arc::new(searches);
        battle.set_up_searches(id);
        let selector = battle.unit(id).selectors[selector.0].clone();
        battle.reset_selector(&selector, &targeting, None);
        selector
    }

    /// Whom it finds for the unit `id`, which leaves the battle as it is.
    pub fn found(&self, battle: &BattleController, id: InstanceId) -> Vec<InstanceId> {
        let mut battle = battle.clone();
        let selector = self.give(&mut battle, id);
        battle.find_targets(&selector).unwrap_or_default()
    }

    /// Whom its range gives the unit `id`, as they come and before any sort.
    fn candidates(&self, battle: &BattleController, id: InstanceId) -> Option<Vec<InstanceId>> {
        let mut battle = battle.clone();
        let selector = self.give(&mut battle, id);
        let [x, y, _] = battle.root_position(id);
        battle.search_range(&selector, (x, y))
    }

    /// The trigger of this `class` with its selector, as [`Self::add`].
    pub fn trigger(&self, searches: &mut Searches, class: &str, changed: Value) -> TriggerId {
        let (selector, targeting) = self.add(searches);
        let trigger = trigger(searches, class, changed, Some(selector), Vec::new());
        searches.resets.push((trigger, targeting));
        trigger
    }
}

/// A trigger of this `class`, a SelectorTrigger as nearly every one is but for what `changed` says.
pub(super) fn trigger(
    searches: &mut Searches,
    class: &str,
    changed: Value,
    selector: Option<SelectorId>,
    children: Vec<TriggerId>,
) -> TriggerId {
    let mut fields = json!({
        "_keepTarget": false,
        "_minTargetNum": 1,
        "_overrideSearchTargetTick": -1,
        "_checkType": "ALL",
        "_resetTriggers": true,
        "_useRealCheckTargetIn": false,
        "_minTileNum": 1,
    });
    for (name, value) in changed.as_object().unwrap() {
        fields[name] = value.clone();
    }
    let data = TriggerData {
        class: part(&fields, find(TRIGGERS, class).unwrap().1.unwrap()),
        selector,
        children,
    };
    let path = -1 - searches.triggers.len() as i64;
    searches.trigger(path, data)
}

/// The triggers that `add` gives the unit `id`.
pub(super) fn triggers(
    battle: &mut BattleController,
    id: InstanceId,
    add: impl FnOnce(&mut Searches) -> TriggerId,
) -> TriggerRef {
    let mut searches = Searches::clone(&battle.unit(id).searches);
    if let Some(a) = battle.channel(id, super::ability::Channel::Attack) {
        if let Some(t) = battle.unit(id).combat.modes[battle.unit(id).mode].trigger {
            searches.resets.push((t, Arc::new(battle.targeting(&a))));
        }
    }
    let trigger = add(&mut searches);
    battle.unit_mut(id).searches = Arc::new(searches);
    battle.set_up_searches(id);
    battle.unit(id).triggers[trigger.0].clone()
}

/// Both enemies, on the side of the enemies, at these places, and the operator at (5,3), which looks up.
fn field(places: [Vec2; 2]) -> (BattleController, InstanceId, [InstanceId; 2]) {
    let (mut b, [operator, _], enemies) = four();
    b.unit_mut(operator).direction = 0;
    for (id, at) in enemies.into_iter().zip(places) {
        b.unit_mut(id).update_side_and_layer(BattleSide::Enemy);
        place(&mut b, id, at);
    }
    assert_eq!(b.character(operator).tile.center(), (5., 3.));
    (b, operator, enemies)
}

fn place(b: &mut BattleController, id: InstanceId, at: Vec2) {
    b.set_position(id, at);
    b.update_current_tile(id, false);
}

fn tile(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}

/// The colliders of the range of `finder` after its reset for `id`, and after each of these extensions.
fn shapes(
    b: &BattleController,
    id: InstanceId,
    finder: &Finder,
    extends: &[f32],
) -> Vec<Vec<Shape>> {
    let mut b = b.clone();
    let own = finder.give(&mut b, id);
    let range = b.selector(&own).range.clone().unwrap();
    let mut found = vec![b.range_shapes(&range)];
    for &extend in extends {
        b.extend_range(&range, Fp::from_float(extend), false);
        found.push(b.range_shapes(&range));
    }
    found
}

fn square(center: Vec2, size: Vec2) -> Vec<Shape> {
    vec![Shape::Box { center, size }]
}

fn round(radius: f32) -> Vec<Shape> {
    let center = (0., 0.);
    vec![Shape::Circle { center, radius }]
}

/// Lets a unit through only when it is asked again, and writes down whom it is asked for.
#[derive(Debug, Default)]
struct Second(Mutex<Vec<InstanceId>>);

impl SelectorClass for Second {
    fn read_board(&self, _: &Blackboard) -> Given {
        Given {
            most: 128,
            options: Some(asks(2, (true, true))),
            ratios: (None, None),
        }
    }
    fn validates(&self, _: &mut BattleController, _: &SelectorRef, id: InstanceId) -> bool {
        let mut asked = self.0.lock().unwrap();
        asked.push(id);
        asked.iter().filter(|&&other| other == id).count() > 1
    }
}

/// Box2dPhysicsUtil.FindTargets_DISPOSE 2A99E38: collider by collider, each from the oldest. Whoever has been
/// taken is not asked again, whoever has not is (2A9A578-A594).
#[test]
fn a_query_asks_again_only_for_whom_it_has_not_taken() {
    let (b, operator, [first, second]) = field([(5., 3.), (5., 4.)]);
    let near = Shape::Box {
        center: (0., 0.),
        size: (0.5, 0.5),
    };
    let both = Shape::Box {
        center: (0., 0.5),
        size: (0.5, 2.),
    };
    let class = Arc::new(Second::default());
    let finder = Finder::new(class.clone(), vec![near, both, both, both]);
    assert_eq!(finder.found(&b, operator), [first, second]);
    let asked = class.0.lock().unwrap();
    assert_eq!(*asked, [first, first, second, second]);
}

#[test]
fn a_tile_queries_the_physical_range_without_a_selector_but_still_checks_the_side() {
    let (mut b, operator, [first, second]) = field([(5., 3.), (5., 4.)]);
    let shape = Shape::Box {
        center: (0., 0.5),
        size: (0.5, 2.),
    };
    let class = Arc::new(Second::default());
    let finder = Finder::new(class.clone(), vec![shape, shape]);
    let s = finder.give(&mut b, operator);
    let options = b.selector(&s).options.clone().unwrap();
    let data = b.unit(operator).searches.ranges.last().unwrap().clone();
    let range = b.make_free_range(data);
    b.reset_range(&range, &finder.options, &finder.board);
    let ask = crate::engine::Ask {
        options: &options,
        by: None,
    };
    assert_eq!(
        b.find_in_range(&range, (5., 3.), &ask).unwrap(),
        [first, second]
    );
    assert!(class.0.lock().unwrap().is_empty());
}

fn birth_effects(b: &BattleController, source: u32) -> Vec<(u32, u32)> {
    b.trace()
        .unwrap()
        .iter()
        .filter_map(|row| match row.event {
            Event::Effect { uid, target, .. } if uid == source => {
                assert_eq!(row.phase, Some(Phase::CoroutineSimulateTick));
                Some((row.frame, target))
            }
            _ => None,
        })
        .collect()
}

// R1 c1, seq 48606–48608: the fifth effect heals the caster for zero, not a frame later.
#[test]
fn physical_birth_heal_includes_the_caster_after_four_allies() {
    let mut b = super::ability_tests::captured_battle(
        110,
        "stage main_01-01
run seed=78182649
member 2147483813 char_102_texas 2 80 0 5 0 7
member 2147483814 char_129_bluep 2 80 0 5 0 7
member 2147483816 char_333_sidero 2 80 0 5 0 7
member 2147483817 char_363_toddi 2 80 0 5 0 7
member 2147483815 char_148_nearl 2 80 0 5 0 7
member 2147483818 char_1502_crosly 2 90 0 5 1 7
member 2147483819 char_285_medic2 0 30 0 5 -1 0
op 3ffffff0 0 2147483813 3 5 3
op 41c7fff4 0 2147483814 2 4 0
op 4247fff4 0 2147483815 3 3 3
op 4283fff8 0 2147483818 2 5 0
op 42bffff4 1 2147483818 2 5 0
op 42c1fff4 0 2147483816 2 5 0
op 42c3fff4 1 2147483814 2 4 0
op 42c5fff4 0 2147483817 2 4 0
op 42c9fff3 0 2147483819 4 5 2
",
    );
    super::skill_tests::run_to(&mut b, 3030);
    assert_eq!(
        birth_effects(&b, 173),
        [113, 141, 168, 172, 173].map(|id| (3030, id))
    );
    let mut rows = b.trace().unwrap().iter();
    assert!(matches!(
        rows.rfind(|row| row.phase.is_some() && !matches!(row.event, Event::Node { .. }))
            .unwrap()
            .event,
        Event::Modify {
            uid: 173,
            source: 173,
            target_type: 0,
            real: 0,
            ..
        }
    ));
}

#[test]
fn physical_birth_heal_can_be_interrupted_before_settlement() {
    use crate::engine::TickEvent;
    let run = super::ability_tests::load("main_01-01", &[("char_285_medic2", 1, (4, 5), 2)]);
    let mut b = start(run);
    let mut stopped = b.clone();
    b.on_tick(|_, _| {});
    let uid = b.instance_uid(b.bottom(tile(4, 5)).unwrap());
    assert_eq!(birth_effects(&b, uid), [(1, uid)]);
    stopped.on_tick(|b, e| {
        if e == TickEvent::Phase(Phase::PhysicsAndDialog) {
            let id = b.bottom(tile(4, 5)).unwrap();
            let a = b.talent_ability(id, 0).unwrap();
            assert!(b.ability(&a).cast.active);
            assert!(b.interrupt_ability(&a));
        }
    });
    assert!(birth_effects(&stopped, uid).is_empty());
}

// 27BFE20–48 before 2BCFA7C. A nested cast sees both bodies and neither table entry.
#[test]
fn physical_birth_nested_in_the_coroutine_poll_settles_next_frame() {
    use super::ability_tests::{SPOT, load};
    let mut run = load(
        "main_01-01",
        &[(SPOT, 60, (3, 5), 3), ("char_285_medic2", 90, (4, 5), 2)],
    );
    let spawn = super::modifier_tests::doing(BuffEvent::OwnerBorn, |b, s| {
        let id = s.buff.unwrap().target;
        let global = Finder::all("GlobalRange", json!({}));
        assert!(global.found(b, id).is_empty());
        let changed = json!({"_targetSide":"ALLY", "_postFilter":0, "_excludeOwner":true});
        let others = Finder::new(
            selector("AdvancedSelector", changed),
            square((0., 0.), (5., 5.)),
        );
        assert!(others.found(b, id).is_empty());
        let medic = b
            .create_runtime_instance(1, tile(4, 5), 2, PlayerSide::Default, Direct::default())
            .unwrap();
        assert_eq!(others.found(b, id), [medic]);
        assert_eq!(global.found(b, id), [medic]);
    });
    let spot = &mut run.squad[0];
    spot.talents
        .push(spot.combat.passive_talent(None, false, vec![spawn]));
    let mut b = start(run);
    b.invoke_next_fixed_frame(None, |b| {
        b.create_runtime_instance(0, tile(3, 5), 3, PlayerSide::Default, Direct::default())
            .unwrap();
    });
    super::skill_tests::run_to(&mut b, 1);
    let [outer, inner] = [tile(3, 5), tile(4, 5)].map(|at| b.instance_uid(b.bottom(at).unwrap()));
    assert!(birth_effects(&b, inner).is_empty());
    super::skill_tests::run_to(&mut b, 2);
    assert_eq!(birth_effects(&b, inner), [(2, outer), (2, inner)]);
}

// 27BAFD8, 2B9A9F4, 2B99E48: the layer changes before registration, the object after its fade.
#[test]
fn physical_projectile_overlap_tracks_the_layer_and_active_object() {
    use super::projectile_tests::{arrow, fire};
    use crate::engine::Listener;
    let shot = arrow("test", 0.1, 5.);
    let (mut b, a, [one, two, _]) = super::projectile_rule_tests::field(shot.clone());
    let id = fire(&mut b, &a, &shot, two);
    let sees = move |b: &mut BattleController| {
        let options = b.shot_options(id, asks(1, (true, true)));
        b.find_around(id, &round(100.), &options).contains(&one)
    };
    assert!(!sees(&mut b));
    let check: Listener = Arc::new(move |b, _| {
        assert!(!b.tables().all().contains(&one));
        assert!(sees(b));
    });
    b.events.listen(BattleEvent::UnitSwitchSide, true, &check);
    b.switch_side(one, BattleSide::Ally);
    b.set_disappeared(one, true);
    assert!(sees(&mut b));
    super::buff_tests::run_for(&mut b, 10);
    assert!(b.enemy(one).hidden && !sees(&mut b));
    b.set_disappeared(one, false);
    super::buff_tests::run_for(&mut b, 2);
    assert!(sees(&mut b));
    b.finish_me(one, Reason::HpZero);
    assert_ne!(b.instance_uid(one), 0);
    assert!(!sees(&mut b));
}

/// 2A9A938 and 2A9A664: 128 places for each collider, which those who do not pass take too, and 128 targets.
/// Ours alone is that the oldest have the places.
#[test]
fn a_query_ends_at_128() {
    let mut run = mixed(BattleSide::Enemy);
    let Fragment { actions, .. } = &mut run.stage.waves[0].fragments[0];
    actions.truncate(1);
    assert_eq!(actions[0].action_type, 0, "it spawns the decoys");
    actions[0].count = 130;
    actions[0].interval = 0.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() == 130);
    let operator = b.operators().next().unwrap().0;
    let enemies: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let all = json!({ "_postFilter": 0, "_limitTargetNum": false });
    let around = Finder::circle(100., all);
    assert_eq!(around.found(&b, operator), enemies[..128]);
    let mut dead = b.clone();
    dead.finish_me(enemies[0], Reason::HpZero);
    assert_eq!(around.found(&dead, operator), enemies[1..128]);
    dead.recycle_unit(enemies[0]);
    assert_eq!(around.found(&dead, operator), enemies[1..129]);
    let everywhere = Finder::all("GlobalRange", json!({}));
    let units = b.tables().all().to_vec();
    assert_eq!(everywhere.candidates(&b, operator).unwrap(), units[..128]);
    // One that does not pass takes a place of the collider, but none among all units of the battle.
    b.add_buff(enemies[3], None, flagged("free", Flag::TargetFree))
        .unwrap();
    let mut rest = enemies.clone();
    rest.remove(3);
    assert_eq!(around.found(&b, operator), rest[..127]);
    let enemies = json!({ "_postFilter": 0, "_limitTargetNum": false });
    let everywhere = Finder {
        class: selector("AdvancedSelector", enemies),
        ..everywhere
    };
    assert_eq!(everywhere.found(&b, operator), rest[..128]);
}

/// GlobalRange 2AA91CC gives the living in the order of their table and every tile (2AA94D0), EmptyRange nothing
/// at all, which is null (2AA5C48).
#[test]
fn a_range_can_be_everywhere_or_nowhere() {
    let (mut b, operator, [first, _]) = field([(0., 0.), (8., 5.)]);
    let global = Finder::all("GlobalRange", json!({}));
    let mut units = b.tables().all().to_vec();
    let given = |b: &BattleController| global.candidates(b, operator).unwrap();
    assert_eq!(given(&b), units);
    b.finish_me(first, Reason::HpZero);
    units.retain(|&id| id != first);
    assert_eq!(given(&b), units);
    let nowhere = |finder: Finder| Finder {
        range: Some("EmptyRange"),
        ..finder
    };
    assert_eq!(nowhere(global.clone()).candidates(&b, operator), None);
    let (every, none) = (
        tiles(json!({}), json!({})),
        nowhere(tiles(json!({}), json!({}))),
    );
    let found = [every, none].map(|finder| {
        let own = finder.give(&mut b, operator);
        b.find_tiles(&own)
    });
    let map = &b.game().unwrap().stage().map;
    assert_eq!(found.each_ref().map(Vec::len), [map.width * map.height, 0]);
    assert_eq!(found[0][..2], [tile(0, 0), tile(0, 1)]);
}

/// GridPositionRange 2AA25B4: tile by tile, whoever is registered there in the order of their coming, and the
/// operator behind them. It asks neither whether they live nor how many there are.
#[test]
fn a_tile_knows_its_units_as_they_came() {
    let (mut b, operator, [first, second]) = field([(5., 4.), (5., 4.)]);
    let positions = json!([
        { "row": 0, "col": 0 },
        { "row": 1, "col": 0 },
        { "row": -9, "col": 0 },
    ]);
    let finder = Finder::all("GridPositionRange", json!({ "_gridPositions": positions }));
    let other = b.units_on(tile(4, 5)).pop().unwrap();
    assert!(!b.is_enemy(other));
    assert_eq!(
        finder.candidates(&b, operator).unwrap(),
        [operator, first, second, other]
    );
    // Within its tile nothing changes, and another one puts it behind the others there (2B7ECF0).
    place(&mut b, first, (5.2, 4.));
    assert_eq!(
        finder.candidates(&b, operator).unwrap(),
        [operator, first, second, other]
    );
    place(&mut b, first, (5., 3.));
    place(&mut b, first, (5., 4.));
    assert_eq!(
        finder.candidates(&b, operator).unwrap(),
        [operator, second, first, other]
    );
    b.update_current_tile(second, true);
    assert_eq!(
        finder.candidates(&b, operator).unwrap(),
        [operator, first, second, other]
    );
    // Those outside the map are left out.
    let finder = Finder {
        class: tiles(json!({}), json!({})).class,
        ..finder
    };
    let own = finder.give(&mut b, operator);
    assert_eq!(b.find_tiles(&own), [tile(3, 5), tile(4, 5)]);
}

/// Enemy.OnFinish 2B8D084: the dead one is on its tile until it is taken off, and then no longer.
#[test]
fn a_tile_loses_an_enemy_as_it_leaves() {
    let (mut b, operator, [first, second]) = field([(5., 4.), (5., 4.)]);
    let positions = json!([{ "row": 1, "col": 0 }]);
    let changed = json!({ "_postFilter": 0, "_limitTargetNum": false, "_ignoreTargetFree": true });
    let finder = Finder {
        class: selector("AdvancedSelector", changed),
        ..Finder::all("GridPositionRange", json!({ "_gridPositions": positions }))
    };
    assert_eq!(b.units_on(tile(4, 5))[..2], [first, second]);
    let mut dead = b.clone();
    b.finish_me(first, Reason::HpZero);
    assert!(!b.units_on(tile(4, 5)).contains(&first));
    assert_eq!(finder.found(&b, operator), [second]);
    // Until then only the sort leaves out the dead.
    dead.unit_mut(first).hp = Fp::from(0);
    assert_eq!(dead.units_on(tile(4, 5))[..2], [first, second]);
}

/// LiteCircleRange 2AAAA44: the units in the order of their table, by the distance of the circle to the edge of
/// the body, which counts itself. It takes the offset of its collider (2AAAD14), and its tiles are in columns
/// (2AAA788).
#[test]
fn a_lite_circle_measures_the_distance_to_the_body() {
    let (mut b, operator, [first, second]) = field([(5., 4.5), (5., 4.5)]);
    let radius = b.unit(first).body.as_ref().unwrap().radius;
    let finder = Finder {
        shapes: round(1.501 - radius),
        class: selector(
            "AdvancedSelector",
            json!({ "_postFilter": 0, "_limitTargetNum": false }),
        ),
        ..Finder::all("LiteCircleRange", json!({}))
    };
    assert_eq!(finder.candidates(&b, operator).unwrap(), [first, second]);
    let up = Finder {
        offset: (0., 1.),
        shapes: round(0.501 - radius),
        ..finder.clone()
    };
    assert_eq!(up.candidates(&b, operator).unwrap(), [first, second]);
    let around = Finder {
        shapes: round(1.),
        class: tiles(json!({}), json!({})).class,
        ..up
    };
    let own = around.give(&mut b, operator);
    let cross = [(3, 4), (2, 5), (3, 5), (4, 5), (3, 6)];
    assert_eq!(b.find_tiles(&own), cross.map(|(row, col)| tile(row, col)));
    place(&mut b, first, (5., 4.51));
    assert_eq!(finder.candidates(&b, operator).unwrap(), [second]);
}

/// 2AB0130: each box grows and shrinks by whole tiles at its front end alone, down to nothing, and from its own
/// size each time.
#[test]
fn an_extension_moves_the_front_of_each_box() {
    let (b, operator, _) = field([(0., 0.); 2]);
    let own = square((0., 1.), (3., 3.));
    let finder = Finder {
        shapes: own.clone(),
        ..Finder::all("PhysicsRange", json!({ "_extendable": true }))
    };
    let found = shapes(&b, operator, &finder, &[1.5, 0.5, -1.5, -5.]);
    let expected = [
        ((0., 1.), 3.),
        ((0., 2.), 5.),
        ((0., 1.), 3.),
        ((0., 0.), 1.),
        ((0., -0.5), 0.),
    ];
    let expected = expected.map(|(center, height)| square(center, (3., height)));
    assert_eq!(found, expected);
    let fixed = Finder {
        fields: json!({}),
        ..finder
    };
    assert_eq!(shapes(&b, operator, &fixed, &[1.5]), [own.clone(), own]);
}

/// InitColliderIfNotByRangeId 2A93CE8, 2A942E8: the range of the table, or its own colliders without a known one.
/// Only `_useBlackboardRangeId` lets the board name it, and a ConstBoxRange names it itself.
#[test]
fn a_range_loads_the_boxes_that_its_ability_names() {
    let (mut b, operator, _) = field([(0., 0.); 2]);
    let own = square((0., 0.), (9., 9.));
    let named = |id: &str| {
        let row = b.game().unwrap().run.ranges.get(id).unwrap();
        row.boxes.to_vec()
    };
    let (one, two) = (named("0-1"), named("1-1"));
    let (x4, x5) = (named("x-4"), named("x-5"));
    assert_eq!((one.len(), two.len(), x4.len(), x5.len()), (1, 1, 1, 2));
    let ask = |id: Option<&str>, class, reads: bool| Finder {
        shapes: own.clone(),
        options: RangeOptions {
            id: id.map(Into::into),
            radius: -1.,
        },
        board: {
            let mut board = Blackboard::default();
            board.put("range_id", BlackboardValue::String("0-1".into()));
            board
        },
        ..Finder::all(
            class,
            json!({ "_rangeId": "x-5", "_useBlackboardRangeId": reads }),
        )
    };
    let auto = "AutoLoadBoxRange";
    for (finder, expected) in [
        (ask(Some("1-1"), auto, false), &two),
        (ask(Some("1-1"), auto, true), &one),
        (ask(None, auto, false), &own),
        (ask(Some("none"), auto, false), &own),
        (ask(Some("1-1"), "ConstBoxRange", false), &x5),
    ] {
        assert_eq!(shapes(&b, operator, &finder, &[])[0], *expected);
    }
    // Another reset without a name leaves those that it has.
    let own = ask(Some("x-4"), auto, false).give(&mut b, operator);
    let (_, targeting) = ask(None, auto, false).add(&mut Searches::default());
    b.reset_selector(&own, &targeting, None);
    let range = b.selector(&own).range.clone().unwrap();
    assert_eq!(b.ranges.get(&range).shapes, x4);
}

#[test]
fn stack_filter_resets_per_selector_not_on_board_assignment() {
    let (mut b, id, [one, two]) = field([(5., 4.), (5., 3.5)]);
    let class = crate::stage::prefab::shipped::stack_selector();
    let finder = Finder::new(class.clone(), round(2.));
    let select = finder.give(&mut b, id);
    let other = finder.give(&mut b, id);
    let key = "ubtower_warning_mask[target]";
    for (unit, new) in [(one, true), (two, true), (two, false), (two, false)] {
        assert_eq!(
            b.bring(unit, None, super::buff_service_tests::stacking(key))
                .is_some(),
            new
        );
    }
    let mut found = vec![one, two];
    class.post_filter(&mut b, &select, &mut found);
    assert_eq!(found, [two]);
    let mut fork = b.clone();
    let mut found = vec![two];
    class.post_filter(&mut fork, &select, &mut found);
    assert!(found.is_empty());
    let count = |b: &BattleController, s: &SelectorRef| {
        b.selector(s)
            .own
            .get::<crate::parts::target::selector::Count>()
            .0
    };
    assert_eq!(
        (count(&b, &select), count(&b, &other), count(&fork, &select)),
        (1, 0, 3)
    );
    fork.read_selector_board(&select, &Blackboard::default());
    assert_eq!(count(&fork, &select), 3);
    let (_, opts) = finder.add(&mut Searches::default());
    fork.reset_selector(&select, &opts, None);
    assert_eq!(count(&fork, &select), 0);
}
/// CheckBuffs 2B42C3C, first with the trigger of the second skill of enemy_1603_hlystp.
#[test]
fn b1_buff_trigger_asks_for_none_any_or_all_of_its_buffs() {
    let (mut b, id, _) = field([(5., 4.), (5., 3.5)]);
    let mark = |b: &mut BattleController, key: &str| {
        let buff = crate::engine::Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        };
        b.add_buff(id, None, buff).unwrap().unwrap()
    };
    let (path, key) = (5963825689503270465, "enemy_hlystp[s2_can_trigger]");
    let shipped = triggers(&mut b, id, |data| {
        crate::stage::prefab::shipped::shipped_trigger("enemy/enemy_1603_hlystp", path, data)
    });
    assert!(!b.search_trigger(&shipped, true));
    mark(&mut b, key);
    assert!(b.search_trigger(&shipped, false));
    assert!(b.trigger_contains(&shipped, (99., 99.)) && b.trigger_target(&shipped).is_none());
    let mut says = |check: &str, keys: &[&str]| {
        let raw = json!({"_checkType": check, "_buffKeys": keys});
        let own = triggers(&mut b, id, |data| {
            trigger(data, "BuffTrigger", raw, None, vec![])
        });
        b.search_trigger(&own, false)
    };
    let answers = |says: &mut dyn FnMut(&str, &[&str]) -> bool, keys: &[&str]| {
        ["No", "Any", "All"].map(|check| says(check, keys))
    };
    assert_eq!(answers(&mut says, &[]), [true, false, true]);
    assert_eq!(answers(&mut says, &[key]), [false, true, true]);
    assert_eq!(answers(&mut says, &[key, "absent"]), [false, true, false]);
    assert_eq!(answers(&mut says, &["absent"]), [true, false, false]);
}
#[test]
fn hp_ratio_locks_on_its_second_comparison_until_reset() {
    let (mut b, id, _) = field([(5., 4.), (5., 3.5)]);
    let t = triggers(&mut b, id, |data| {
        crate::stage::prefab::shipped::shipped_trigger(
            "enemy/enemy_1602_blksnk2",
            3190551401864503806,
            data,
        )
    });
    let opts = b.targeting(&b.channel(id, super::ability::Channel::Attack).unwrap());
    b.reset_trigger(&t, &opts);
    let max = b.unit(id).max_hp();
    b.unit_mut(id).hp = max * Fp::from_float(0.6);
    assert!(b.search_trigger(&t, false));
    assert!(b.trigger_contains(&t, (99., 99.)) && b.trigger_target(&t).is_none());
    assert!(b.trigger(&t).class.ready(&b, b.trigger(&t)));
    b.unit_mut(id).hp = max * Fp::from_float(0.4);
    assert!(!b.search_trigger(&t, true));
    assert!(!b.trigger(&t).class.ready(&b, b.trigger(&t)));
    b.unit_mut(id).hp = max * Fp::from_float(0.6);
    let mut fork = b.clone();
    fork.reset_trigger(&t, &opts);
    assert!(!b.search_trigger(&t, true));
    assert!(fork.search_trigger(&t, false));
}

#[test]
fn parallel_extends_children_before_its_own_range() {
    let (mut b, id, _) = field([(5., 4.), (5., 3.5)]);
    let mut searches = Searches::clone(&b.unit(id).searches);
    let key = crate::stage::prefab::shipped::shipped_selector(
        "enemy/enemy_10003_trwlpl",
        -1100245627121295810,
        &mut searches,
    );
    let (_, opts) = Finder::circle(2., json!({})).add(&mut searches);
    b.unit_mut(id).searches = Arc::new(searches);
    b.set_up_searches(id);
    let s = b.unit(id).selectors[key.0].clone();
    b.reset_selector(&s, &opts, None);
    assert_eq!(b.selector(&s).children.len(), 3);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let l: crate::engine::Listener = Arc::new(move |_, (who, _)| seen.lock().unwrap().push(who));
    b.events
        .listen(crate::engine::BattleEvent::RangeChanged, false, &l);
    let mut fork = b.clone();
    fork.extend_selector(&s, Fp::from(1));
    assert_eq!(*calls.lock().unwrap(), [Some(id); 4]);
    let class = tiles(json!({}), json!({"_ignoreHitRange":true})).class;
    let left = Finder::new(class.clone(), square((0., 0.5), (0.9, 1.9))).give(&mut b, id);
    let right = Finder::new(class, square((0., 2.), (0.9, 0.9))).give(&mut b, id);
    b.selector_mut(&s).children = vec![left, right];
    b.selector_mut(&s).range = None;
    b.selector_mut(&s).given.most = 3;
    assert_eq!(b.find_tiles(&s), [tile(3, 5), tile(4, 5), tile(5, 5)]);
    b.selector_mut(&s).given.most = 2;
    assert_eq!(b.find_tiles_at(&s, (4., 3.)), [tile(3, 4), tile(4, 4)]);
    b.selector_mut(&s).class = part(
        &json!({"_postFilter":0,"_excludedIds":[],"_limitTargetNum":false,"_maxNum":3,"_maxNumBlackboardKey":"","_fixParentReset":false,"_passOnlyIfSatisfyAll":true,"_onlyResizeWhenFilter":false,"_sortAsSelectorOrder":true,"_sortByTauntAtLast":false,"_excludedIdAtLast":false}),
        crate::parts::find(crate::parts::SELECTORS, "ParallelGroupSelector").unwrap(),
    );
    assert!(b.find_tiles(&s).is_empty());
}

#[test]
fn selector_excludes_until_the_explicit_clear() {
    use super::ability_component_tests::{basic, install, spec};
    use super::node_tests::{run, shipped_act};
    let (mut b, id, [one, two]) = field([(5., 4.), (5., 3.5)]);
    let mut searches = Searches::clone(&b.unit(id).searches);
    let (key, _) = Finder::circle(2., json!({"_maxNum":2})).add(&mut searches);
    b.unit_mut(id).searches = Arc::new(searches);
    b.set_up_searches(id);
    let mut data = spec(basic());
    data.selector = Some(key);
    let a = install(&mut b, id, data);
    let s = b.ability_selector(&a).unwrap();
    b.exclude_target(&s, one);
    b.exclude_target(&s, one);
    let mut fork = b.clone();
    assert_eq!(fork.find_targets(&s).unwrap(), [two]);
    let check = shipped_act(
        "halfIdle_lhgras_function",
        "HalfIdleCheckHasCertainTargetUseAbilitySelector",
    )
    .says("ability_name", "ability")
    .with("cnt", 2.);
    assert!(!run(&mut fork, id, 0, &[check]));
    assert_eq!(fork.find_targets(&s).unwrap().len(), 2);
    assert_eq!(b.find_targets(&s).unwrap(), [two]);
    b.reset_selector(&s, &b.targeting(&a), None);
    assert_eq!(b.find_targets(&s).unwrap().len(), 2);
}

#[test]
fn body_turns_announce_the_range_before_the_character_direction() {
    use crate::engine::BattleEvent::{CharacterDirectionChanged, RangeChanged};
    let (mut b, id, _) = field([(5., 4.), (5., 3.5)]);
    let events = Arc::new(Mutex::new(Vec::new()));
    for (event, n) in [(RangeChanged, 42), (CharacterDirectionChanged, 61)] {
        let seen = events.clone();
        let listen: crate::engine::Listener = Arc::new(move |_, (who, _)| {
            if who == Some(id) {
                seen.lock().unwrap().push(n);
            }
        });
        b.events.listen(event, false, &listen);
    }
    let dir = (b.unit(id).direction + 1) % 4;
    b.set_direction(id, dir);
    b.set_direction(id, dir);
    assert_eq!(*events.lock().unwrap(), [42, 61]);
    b.set_body_and_face_direction(id, crate::math::DIRECTIONS[dir as usize], true);
    assert_eq!(*events.lock().unwrap(), [42, 61, 42, 61]);
}

#[test]
fn direction_rebuilds_world_grids_only_for_the_owner() {
    let (mut b, id, [other, ..]) = field([(5., 4.), (5., 3.5)]);
    let mut finder = Finder::all("DminonS3Range", json!({"_includeAnchorItself":true}));
    finder.options.id = Some("0-1".into());
    let a = finder.give(&mut b, id);
    let r = b.selector(&a).range.clone().unwrap();
    let before = b.find_tiles_in_range(&r, (5., 3.));
    assert!(!before.is_empty());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let records = seen.clone();
    let l: crate::engine::Listener =
        Arc::new(move |b, (who, _)| records.lock().unwrap().push(b.unit(who.unwrap()).direction));
    b.events.listen(
        crate::engine::BattleEvent::CharacterDirectionChanged,
        false,
        &l,
    );
    b.set_direction(id, 1);
    b.set_direction(id, 1);
    b.set_direction(other, 1);
    b.face_to(id, (0., 1.), true, false);
    assert_eq!(b.find_tiles_in_range(&r, (5., 3.)), before);
    b.events
        .forget(crate::engine::BattleEvent::CharacterDirectionChanged, &l);
    b.set_direction(id, 2);
    assert_eq!(*seen.lock().unwrap(), [1]);
    assert!(b.grid_range(&r).listening);
    b.finish_me(id, Reason::Withdraw);
    assert!(!b.grid_range(&r).listening);
}

#[test]
fn option_refresh_and_grid_expansion_are_instance_local() {
    let (mut b, id, _) = field([(5., 4.), (5., 3.5)]);
    let finder = Finder::all("DminonS3Range", json!({"_includeAnchorItself":true}));
    let s = finder.give(&mut b, id);
    let r = b.selector(&s).range.clone().unwrap();
    let mut fork = b.clone();
    fork.range_mut(&r).origin = Some(round(1.));
    assert!(fork.add_range_pattern(&r, tile(3, 7), ""));
    assert!(fork.add_range_pattern(&r, tile(3, 7), ""));
    fork.update_range_options(&r, &finder.options);
    assert_eq!(fork.find_tiles_in_range(&r, (5., 3.)), [tile(3, 7)]);
    assert!(fork.point_in_range(&r, (7., 3.), true));
    assert!(b.find_tiles_in_range(&r, (5., 3.)).is_empty());
    let s = Finder::circle(1., json!({})).give(&mut b, id);
    let r = b.selector(&s).range.clone().unwrap();
    b.update_range_options(
        &r,
        &RangeOptions {
            id: None,
            radius: 2.,
        },
    );
    assert!(!b.point_in_range(&r, (6.5, 3.), true));
    assert!(b.point_in_range(&r, (6.5, 3.), false));
}

#[test]
fn group_passes_input_and_verifies_only_the_filtered_head() {
    let (mut b, owner, [first, second]) = field([(5., 4.), (5., 3.5)]);
    let mut searches = Searches::clone(&b.unit(owner).searches);
    let (key, targeting) =
        Finder::new(selector("InputTargetOnlySelector", json!({})), round(2.)).add(&mut searches);
    let group = selector(
        "GroupSelector",
        json!({"_maxNumBlackboardKey":"max_target","_selectable":false,"_distinctTargets":true}),
    );
    let index = searches.selector(
        -1000,
        SelectorData {
            class: group,
            my_tile: None,
            range: None,
            children: vec![key, key],
        },
    );
    b.unit_mut(owner).searches = Arc::new(searches);
    b.set_up_searches(owner);
    let s = b.unit(owner).selectors[index.0].clone();
    let child = b.unit(owner).selectors[key.0].clone();
    b.reset_selector(&s, &targeting, None);
    let at = b.ability_position(owner);
    assert_eq!(b.find_targets_at(&s, at, Some(second)).unwrap(), [second]);
    assert!(b.find_targets_at(&s, at, None).unwrap().is_empty());
    b.selector_mut(&child).input = Some(first);
    let mut list = vec![second, first];
    let class = b.selector(&child).class.clone();
    assert!(class.verify_target(&mut b, &child, &mut list));
    assert_eq!(list, [first]);
}

#[test]
fn linked_search_appends_own_geometry_and_checks_relationship_without_side_options() {
    let (mut b, owner, [held, near]) = field([(1., 1.), (5., 4.)]);
    let token = b
        .operators()
        .map(|(id, _)| id)
        .find(|&id| id != owner)
        .unwrap();
    let data = b.character(token).data;
    let uid = b.character(owner).card_uid;
    let entry = &mut Arc::make_mut(&mut b.running_game().run).squad[data];
    entry.linked = uid;
    entry.token = super::deck_tests::linked(crate::entity::card::Policy::Queued).squad[1]
        .token
        .clone();
    let link = part(
        &json!({"_isTargetEnemy":false,"_isOwnerEnemy":false,"_checkIsSameHost":false,"_targetOptions":options()}),
        find(VALIDATORS, "TokenOrHostTargetValidator").unwrap(),
    );
    let a = b.unit(owner).parts[0].clone();
    b.set_validator(&a, &link);
    assert!(b.validator_takes(&link, &a, token, false));
    assert!(!b.validator_takes(&link, &a, owner, false));
    let f = select(
        &Finder::circle(2., json!({})),
        "AdvancedSelectorWithHostOrTokenRange",
        json!({"_fetchHost":false,"_onlyBlockedTargets":true,"_withoutSecondaryFilter":true,"_showRangeInDisplay":true,"_onlyHostOrTokenRangeEffectIfExist":true,"_alwaysIncludeMyTile":true,"_maxNum":4,"_postFilter":0}),
    );
    b.hold(token, &[held]);
    let s = f.give(&mut b, owner);
    assert_eq!(b.find_targets(&s).unwrap(), [held]);
    b.selector_mut(&s).my_tile = b.selector(&s).range.clone();
    assert_eq!(b.find_targets(&s).unwrap(), [held, near]);
    assert!(b.selector_contains(&s, (5., 4.), false));
    let allies = select(
        &Finder::circle(10., json!({})),
        "AllyBlockedAdvancedSelector",
        json!({"_onlyForToken":true,"_targetSide":"ALLY","_targetMotion":"ALL","_postFilter":0}),
    );
    assert_eq!(allies.found(&b, owner), [held]);
    b.add_buff(held, None, flagged("flag", Flag::Invincible))
        .unwrap();
    assert!(allies.found(&b, owner).is_empty());
}

#[test]
fn frozen_and_turning_ranges_keep_their_own_origins() {
    let (mut b, owner, [e, _]) = field([(0., 0.); 2]);
    let here = b.character(owner).tile;
    let s=Finder::all("DemetrGridPositionRange",json!({"_gridPositions":[{"row":0,"col":0}],"_checkOptions":false,"_checkReachability":false,"_checkTileEmptyExceptOwnerAndToken":false,"_locatedRowBBKey":"r","_locatedColBBKey":"c"})).give(&mut b,owner);
    let r = b.selector(&s).range.clone().unwrap();
    b.shared_data(owner)
        .put("r", crate::engine::BlackboardValue::Number(1.));
    b.shared_data(owner)
        .put("c", crate::engine::BlackboardValue::Number(1.));
    assert_eq!(b.find_tiles_in_range(&r, here.center()), [here]);
    let s = Finder::all(
        "AphrisRange",
        json!({"_infinite":false,"_extendLengthEveryValidateChar":0,"_extendLengthBbKey":""}),
    )
    .give(&mut b, owner);
    let r = b.selector(&s).range.clone().unwrap();
    b.update_grids(&r, owner, vec![here, here]);
    assert!(b.find_tiles_in_range(&r, (1., 1.)).is_empty());
    assert_eq!(
        b.find_targets(&s)
            .unwrap()
            .iter()
            .filter(|&&id| id == owner)
            .count(),
        1
    );
    assert!(!b.selector_holds(&s, e));
    b.enemy_mut(e).sub_tiles.push(here);
    assert!(b.selector_holds(&s, e));
}

#[test]
fn a_path_range_is_built_again_for_a_character_that_stands_on_it() {
    use crate::engine::{Arg, BattleEvent};
    let (mut b, owner, [enemy, _]) = field([(0., 0.); 2]);
    let s = Finder::all(
        "AphrisRange",
        json!({"_infinite":true,"_extendLengthEveryValidateChar":0,"_extendLengthBbKey":""}),
    )
    .give(&mut b, owner);
    let r = b.selector(&s).range.clone().unwrap();
    let path = b.grid_range(&r).grids.clone();
    let off = b.all_tiles().find(|tile| !path.contains(tile)).unwrap();
    let other = b.operators().map(|(id, _)| id).find(|&id| id != owner);
    let other = other.unwrap();
    b.character_mut(other).tile = path[1];
    let told = Arc::new(Mutex::new(0));
    let count = told.clone();
    let listen: crate::engine::Listener = Arc::new(move |_, (who, _)| {
        *count.lock().unwrap() += i32::from(who == Some(owner));
    });
    b.events.listen(BattleEvent::RangeChanged, false, &listen);
    let changes = |b: &mut BattleController, event, who| {
        *told.lock().unwrap() = 0;
        b.update_grids(&r, owner, path[..2].to_vec());
        b.emit(event, who, Arg::Nothing);
        let built = b.grid_range(&r).grids == path;
        let told = *told.lock().unwrap();
        assert_eq!(built, told > 0);
        told
    };
    use BattleEvent::*;
    for event in [UnitBorn, UnitFinish, UnitReborn, CharacterDirectionChanged] {
        assert_eq!(changes(&mut b, event, other), 1);
    }
    assert_eq!(changes(&mut b, RallypointReborn, other), 0);
    assert_eq!(changes(&mut b, UnitBorn, enemy), 0);
    b.unit_mut(other).dummy = true;
    assert_eq!(changes(&mut b, UnitBorn, other), 0);
    b.unit_mut(other).dummy = false;
    b.character_mut(other).tile = off;
    assert_eq!(changes(&mut b, UnitBorn, other), 0);
}

#[test]
fn a_selector_keeps_its_own_position_when_queried_elsewhere() {
    let (mut b, owner, _) = field([(0., 0.); 2]);
    let mut searches = Searches::default();
    let (key, targeting) = Finder::circle(2., json!({})).add(&mut searches);
    for (frame, _) in Arc::make_mut(searches.ranges[0].frames.as_mut().unwrap()) {
        frame.origin = (0.25, -0.5);
    }
    b.unit_mut(owner).searches = searches.into();
    b.set_up_searches(owner);
    let s = b.unit(owner).selectors[key.0].clone();
    b.reset_selector(&s, &targeting, None);
    b.set_direction(owner, 0);
    b.find_targets_at(&s, (0., 0.), None);
    let [x, y, _] = b.root_position(owner);
    assert_eq!(b.selector_position(&s), Some((x + 0.25, y - 0.5)));
}

#[test]
fn borrowed_geometry_preserves_the_callers_options() {
    let (mut b, owner, [enemy, _]) = field([(5., 4.), (1., 1.)]);
    let mut finder = Finder::circle(2., json!({}));
    finder.class = selector(
        "LatestDeployedAllyAttackRangeSelector",
        json!({
            "_enableDualRangeBuffKey":"echo","_includeOwnerRange":true,"_includeLatestDeployedAllyRange":true,
            "_distinctTargets":true,"_sortLatestAllyRangeByAlly":true,"_excludeTokens":true
        }),
    );
    let s = finder.give(&mut b, owner);
    let own = b.mode_selector(owner).unwrap();
    b.selector_mut(&own).range = b.selector(&s).range.clone();
    let at = b.ability_position(owner);
    assert!(b.search_with_range(&s, &own, at).unwrap().contains(&enemy));
    b.put(owner, Some(owner), super::buff_service_tests::alone("echo"));
    assert!(b.find_targets(&s).unwrap().contains(&enemy));
    let first = b.attack_range_tiles(owner, true);
    assert!(!first.is_empty());
    assert_eq!(first, b.attack_range_tiles(owner, false));
    b.set_direction(owner, 1);
    // 29CD1CC reads both lists synchronously. A circle covers the same cells after a turn.
    let row = b
        .attack_ranges()
        .iter()
        .find(|row| row.id == owner)
        .unwrap();
    assert_eq!(row.current, first);
    assert_eq!(row.origin, first);
    assert_eq!(
        b.unit(owner).attack_tiles,
        [Some(first.clone()), Some(first)]
    );
}

#[test]
fn operator_talent_and_skill_scale_their_own_circle() {
    use super::ability_component_tests::{animated, assignment, spec};
    use crate::entity::Family;
    let (mut b, owner, _) = field([(0., 0.); 2]);
    let finder = Finder {
        fields: json!({"_scaleble":true}),
        scale: 2.,
        ..Finder::circle(0.5, json!({}))
    };
    let mut searches = Searches::clone(&b.unit(owner).searches);
    let (s, _) = finder.add(&mut searches);
    b.unit_mut(owner).searches = Arc::new(searches);
    b.set_up_searches(owner);
    for (family, radius, expected) in [(Family::Talent, -1., 1.), (Family::Skill, 3., 3.)] {
        let mut part = spec(animated());
        part.selector = Some(s);
        let a = b.make_abilities(owner, &[part]).pop().unwrap();
        let mut data = assignment();
        data.family = family;
        data.range.radius = radius;
        b.give_ability(&a, owner, &data);
        b.attach_ability(&a, owner, false);
        let range = b
            .selector(&b.unit(owner).selectors[s.0])
            .range
            .as_ref()
            .unwrap();
        assert_eq!(b.range_shapes(range), round(expected));
        b.detach_ability(&a);
    }
}

#[test]
fn validators_keep_per_assignment_cooldowns_and_delegate_before_options() {
    use super::ability_component_tests::{animated, assignment, spec};
    let (mut b, owner, [enemy, _]) = field([(5., 4.), (5., 3.)]);
    let a = b.make_abilities(owner, &[spec(animated())]).pop().unwrap();
    let mut data = assignment();
    Arc::make_mut(&mut data.board).put(
        "which",
        crate::engine::BlackboardValue::Number(b.unit(enemy).mode_index() as f32),
    );
    b.give_ability(&a, owner, &data);
    let read = |key: &str, mut fields: Value| {
        fields["_targetOptions"] = options();
        part(&fields, find(VALIDATORS, key).unwrap())
    };
    let cooldown = read("WithCooldownTargetValidator", json!({"_cooldown":2.0}));
    let mode = read(
        "FilterTargetUnitModeValidator",
        json!({"_targetModeIndex":99,"_loadCurModeBbKey":"which"}),
    );
    let mut v = read("MultiTargetValidator", json!({"_isAnd":true}));
    v.options = validator("TargetValidator", &[], json!({})).options;
    v.children = vec![(false, mode), (false, cooldown)];
    b.set_validator(&a, &v);
    assert!(b.validator_takes(&v, &a, enemy, false));
    b.tick_validators(&a, Fp::from(1));
    assert!(!b.validator_takes(&v, &a, enemy, false));
    b.give_ability(&a, owner, &data);
    b.set_validator(&a, &v);
    assert!(b.validator_takes(&v, &a, enemy, false));
}

/// CircleRange 2A9BA08: a negative radius leaves that of the collider, another one replaces it, or multiplies it
/// with `_scaleble`; then comes the scale of its object (2A99C00). An extension is not rounded (2A9B880).
#[test]
fn a_circle_takes_the_radius_of_its_ability() {
    let (b, operator, _) = field([(0., 0.); 2]);
    let circle = |own: f32, factor: bool, given: f32, scale: f32| Finder {
        shapes: round(own),
        scale,
        options: RangeOptions {
            id: None,
            radius: given,
        },
        ..Finder::all(
            "CircleRange",
            json!({ "_scaleble": factor, "_extendable": true }),
        )
    };
    for (finder, expected) in [
        // enemy_1011_wizard and enemy_10159_mntrjn.
        (circle(2.1, false, 1.8, 1.), 1.8),
        (circle(0.5, true, -1., 1.), 0.5),
        (circle(0.5, true, 3., 1.), 1.5),
        (circle(0.5, false, 0., 1.), 0.),
        (circle(0.5, true, 3., 2.), 3.),
    ] {
        assert_eq!(shapes(&b, operator, &finder, &[])[0], round(expected));
    }
    let found = shapes(&b, operator, &circle(1., true, 1.5, 1.), &[0.25]);
    assert_eq!(found, [round(1.5), round(1.75)]);
}

/// 2B66038: what lies below neither the body nor the `_directionTransform` stays as the prefab has it.
#[test]
fn a_range_beside_the_body_does_not_turn() {
    let (mut b, operator, [first, _]) = field([(5., 4.), (0., 0.)]);
    let mut finder = Finder::circle(0., json!({}));
    finder.shapes = square((0., 1.), (0.5, 0.5));
    let found = |b: &BattleController, turns| {
        let finder = Finder {
            turns,
            ..finder.clone()
        };
        finder.found(b, operator)
    };
    assert_eq!(
        [true, false].map(|turns| found(&b, turns)),
        [[first], [first]]
    );
    b.unit_mut(operator).direction = 1;
    assert_eq!(found(&b, true), []);
    assert_eq!(found(&b, false), [first]);
}

#[derive(Debug)]
struct HitRange(Option<Arc<str>>);
impl UnitClass for HitRange {
    fn hit_range_id(&self, _: &BattleController, _: InstanceId) -> Option<Arc<str>> {
        self.0.clone()
    }
}

/// RangeIdHitRangeProvider 2BD3A90, asked with the tile of whoever attacks: everyone registered must agree, and an
/// unknown or empty range lets everyone in. `_ignoreHitRange` does not ask.
#[test]
fn a_hit_range_lets_in_the_tiles_of_a_range_alone() {
    let (mut b, operator, [first, _]) = field([(5., 4.), (0., 0.)]);
    let set_range = |b: &mut BattleController, range: Option<&str>| {
        b.unit_mut(first).class = Arc::new(HitRange(range.map(Arc::from)));
    };
    let finder = Finder::circle(100., json!({ "_maxNum": 9 }));
    let near = |b: &BattleController| finder.found(b, operator).contains(&first);
    set_range(&mut b, Some("none"));
    assert!(near(&b));
    set_range(&mut b, Some(""));
    assert!(near(&b));
    // The four beside it and its own.
    set_range(&mut b, Some("x-5"));
    assert!(near(&b));
    place(&mut b, first, (6., 4.));
    assert!(!near(&b));
    let blind = Finder::circle(100., json!({ "_maxNum": 9, "_ignoreHitRange": true }));
    assert!(blind.found(&b, operator).contains(&first));
    place(&mut b, first, (5., 3.));
    assert!(near(&b));
    set_range(&mut b, None);
    place(&mut b, first, (8., 1.));
    assert!(near(&b));
}

fn board(entries: &[(&str, f32)]) -> Blackboard {
    let entries = entries.iter();
    let entry = |&(key, value): &(&str, f32)| (key.to_owned(), BlackboardValue::Number(value));
    entries.map(entry).collect()
}

/// The nearest enemies, of whom the oldest come first in one place, but no more than `most`. The sort 0 has no
/// limit of its own (2AFCD40).
fn oldest(most: i32) -> Finder {
    Finder::circle(100., json!({ "_postFilter": 11, "_maxNum": most }))
}

fn select(finder: &Finder, class: &str, changed: Value) -> Finder {
    Finder {
        class: selector(class, changed),
        ..finder.clone()
    }
}

/// SetData 2AB6C78: the board gives the limit and what comes on top, each rounded down (4352404), within 0 and
/// 128. Without `_limitTargetNum` it reads neither (2AB6D2C): the `max_target` of a skill was once refused then.
#[test]
fn the_board_limits_a_selector_only_with_its_switch() {
    let finds = |limited, entries: &[(&str, f32)]| {
        let changed =
            json!({ "_limitTargetNum": limited, "_maxTargetExtraKey": "extra", "_maxNum": 5 });
        let class = selector("AdvancedSelector", changed);
        class.read_board(&board(entries)).most
    };
    let both = |most, extra| [("max_target", most), ("extra", extra)];
    assert_eq!(finds(true, &[]), 5);
    assert_eq!(finds(true, &both(1.9, 0.9)), 1);
    assert_eq!(finds(true, &both(2.1, -0.1)), 1);
    assert_eq!(finds(true, &[("extra", 2.)]), 7);
    assert_eq!(finds(true, &both(-2., 0.)), 0);
    assert_eq!(finds(true, &both(128., 2.)), 128);
    assert_eq!(finds(false, &both(1., 1.)), 128);
    // The limit is that of the last reset.
    let (mut b, operator, [first, second]) = field([(5., 4.); 2]);
    let two = oldest(2);
    let own = two.give(&mut b, operator);
    assert_eq!(b.find_targets(&own).unwrap(), [first, second]);
    b.read_selector_board(&own, &board(&[("max_target", 1.)]));
    assert_eq!(b.find_targets(&own).unwrap(), [first]);
}

/// _UpdateTargetOptionsByBlackboard 2AB6E38: the board changes only the options that the data name.
#[test]
fn the_board_changes_the_options_that_the_data_hook() {
    let mut given = board(&[
        ("ignore_target_free", 1.),
        ("only_ignore_some_of_target_free_case", 1.),
    ]);
    let flag = |given: &mut Blackboard, flag: &str| {
        given.put("abnormal_flag", BlackboardValue::String(flag.into()));
    };
    flag(&mut given, "INVISIBLE");
    let keys = json!([
        "ignore_target_free",
        "only_ignore_some_of_target_free_case",
        "abnormal_flag"
    ]);
    let (mut b, operator, [first, second]) = field([(5., 4.); 2]);
    let invisible = flagged("invisible", Flag::Invisible);
    b.add_buff(first, None, invisible).unwrap();
    let hooked = |keys: &Value| Finder {
        board: given.clone(),
        ..select(
            &oldest(2),
            "AdvancedSelector",
            json!({ "_targetOptionHookedKeys": keys, "_postFilter": 11, "_maxNum": 2 }),
        )
    };
    assert_eq!(hooked(&json!([])).found(&b, operator), [second]);
    let own = hooked(&keys);
    assert_eq!(own.found(&b, operator), [first, second]);
    flag(&mut given, "TARGET_FREE");
    let other = Finder {
        board: given,
        ..own
    };
    assert_eq!(other.found(&b, operator), [second]);
}

/// SelectorTrigger.Search 2B47030: one that is not due leaves the target and its time, one that is forced before
/// its time leaves only that, and one that is due starts the next period whatever it finds.
#[test]
fn a_forced_search_takes_a_new_target_and_leaves_the_time() {
    let (mut b, operator, [first, second]) = field([(5., 4.); 2]);
    let free = |b: &mut BattleController, id| {
        b.add_buff(id, None, flagged("free", Flag::TargetFree))
            .unwrap();
    };
    let trigger = triggers(&mut b, operator, |s| {
        oldest(1).trigger(s, "SelectorTrigger", json!({}))
    });
    let from = b.fixed_frame_cnt();
    assert!(b.search_trigger(&trigger, false));
    let state =
        |b: &BattleController| (b.trigger_target(&trigger), b.trigger(&trigger).ticker.next);
    assert_eq!(state(&b), (Some(first), from + 3));
    free(&mut b, first);
    assert!(!b.search_trigger(&trigger, false));
    assert_eq!(state(&b), (Some(first), from + 3));
    assert!(b.search_trigger(&trigger, true));
    assert_eq!(state(&b), (Some(second), from + 3));
    for _ in 0..3 {
        b.on_tick(|_, _| {});
    }
    // His own attacks have their own trigger.
    let from = b.fixed_frame_cnt();
    free(&mut b, second);
    assert!(!b.search_trigger(&trigger, true));
    assert_eq!(state(&b), (None, from + 3));
}

/// 2B47190-290 and 2B48130: `_minTargetNum`, `_keepTarget` and `_overrideSearchTargetTick`.
#[test]
fn a_trigger_can_ask_for_more_keep_its_target_and_search_more_often() {
    let (b, operator, [first, second]) = field([(5., 4.); 2]);
    let with = |finder: &Finder, changed: Value| {
        let mut b = b.clone();
        let trigger = triggers(&mut b, operator, |s| {
            finder.trigger(s, "SelectorTrigger", changed)
        });
        (b, trigger)
    };
    let free = || flagged("free", Flag::TargetFree);
    // The number counts after the limit.
    for (most, expected) in [(1, None), (2, Some(first))] {
        let (mut b, trigger) = with(&oldest(most), json!({ "_minTargetNum": 2 }));
        assert_eq!(b.search_trigger(&trigger, true), expected.is_some());
        assert_eq!(b.trigger_target(&trigger), expected);
    }
    // One that asks for none says no all the same if there is none.
    let nowhere = Finder::circle(0., json!({}));
    let (mut b, trigger) = with(&nowhere, json!({ "_minTargetNum": 0 }));
    assert!(!b.search_trigger(&trigger, true));
    for (keeps, expected) in [(true, second), (false, first)] {
        let (mut b, trigger) = with(&oldest(2), json!({ "_keepTarget": keeps }));
        b.add_buff(first, None, free()).unwrap();
        assert!(b.search_trigger(&trigger, true));
        b.remove_buff_by_key(first, "free");
        assert!(b.search_trigger(&trigger, true));
        assert_eq!(b.trigger_target(&trigger), Some(expected));
    }
    for (tick, period) in [(-1, 3), (0, 0), (1, 1), (7, 7)] {
        let (mut b, trigger) = with(&oldest(1), json!({ "_overrideSearchTargetTick": tick }));
        assert!(b.search_trigger(&trigger, false));
        assert_eq!(
            b.trigger(&trigger).ticker.next,
            b.fixed_frame_cnt() + period
        );
        assert_eq!(b.search_trigger(&trigger, false), period == 0);
    }
    // SelectorOrAlwaysTrigger 2B49FD0 searches each time.
    let (mut b, _) = with(&oldest(1), json!({}));
    let trigger = triggers(&mut b, operator, |s| {
        oldest(1).trigger(s, "SelectorOrAlwaysTrigger", json!({}))
    });
    assert!(b.search_trigger(&trigger, false) && b.search_trigger(&trigger, false));
}

/// GroupTrigger 2B461CC: its target is that of the first child if all say yes, or of the first that does. Those
/// behind the one that decides do not search.
#[test]
fn a_group_of_triggers_asks_no_further_than_it_must() {
    let (b, operator, [first, _]) = field([(5., 4.), (5., 4.)]);
    let search = |kind: Value, children: [&str; 3]| {
        let mut b = b.clone();
        let mut own = Vec::new();
        let group = triggers(&mut b, operator, |searches| {
            for class in children {
                own.push(match class {
                    "SelectorTrigger" => oldest(1).trigger(searches, class, json!({})),
                    _ => trigger(searches, class, json!({}), None, Vec::new()),
                });
            }
            let group = trigger(
                searches,
                "GroupTrigger",
                json!({ "_checkType": kind }),
                None,
                own.clone(),
            );
            // Its reset is that of its children.
            let (_, targeting) = searches.resets.last().unwrap().clone();
            searches.resets = vec![(group, targeting)];
            group
        });
        assert!(b.trigger_target(&group).is_none());
        assert!(b.trigger(&group).class.ready(&b, b.trigger(&group)));
        let found = b.search_trigger(&group, false);
        let next = |own: &TriggerId| b.trigger(&b.unit(operator).triggers[own.0]).ticker.next > 0;
        (
            found,
            b.trigger_target(&group),
            [0, 1, 2].map(|i| next(&own[i])),
        )
    };
    let (yes, no, always) = ("SelectorTrigger", "NeverTrigger", "AlwaysTrigger");
    let target = Some(first);
    assert_eq!(
        search(json!("ALL"), [yes, yes, yes]),
        (true, target, [true; 3])
    );
    assert_eq!(
        search(json!("ALL"), [yes, always, no]),
        (false, None, [true, false, false])
    );
    assert_eq!(
        search(json!("ALL"), [no, yes, yes]),
        (false, None, [false; 3])
    );
    assert_eq!(
        search(json!("AT_LEAST_ONE"), [no, yes, yes]),
        (true, target, [false, true, false])
    );
    assert_eq!(
        search(json!("AT_LEAST_ONE"), [always, yes, yes]),
        (true, None, [false; 3])
    );
    assert_eq!(
        search(json!("AT_LEAST_ONE"), [no, no, no]),
        (false, None, [false; 3])
    );
    // The prefabs have the numbers of CheckType.
    assert!(search(json!(0), [no, yes, yes]).0);
    assert!(!search(json!(1), [no, yes, yes]).0);
}

/// 2ABA9E0 filters before the ordinary limit. Only the ranged trigger can waive its own hidden check.
#[test]
fn enemy_options_filter_before_the_limit_and_the_trigger_checks_visibility() {
    let (mut b, owner, [first, second]) = field([(5., 4.); 2]);
    b.enemy_mut(first).level_type = 1;
    b.enemy_mut(second).level_type = 0;
    b.add_buff(second, None, flagged("hidden", Flag::Hidden))
        .unwrap();
    let find = |class, ignore, mask| {
        let mut b = b.clone();
        let finder = select(
            &oldest(1),
            "AdvancedSelectorWithEnemyOptions",
            json!({
                "_ignoreTargetFree":ignore, "_postFilter":11,
                "_filterByEnemiesKey":false, "_checkReachableToOwner":false,
                "_checkOwnerCanBlockEnemy":false, "_filterUnbalance":false,
                "_filterNotInUnbalance":false, "_filterAbnormalImmune":false,
                "_abnormalFlagImmune":0,
                "_filterEnemyMassLevel":false, "_enemyLevelMask":mask, "_motionMask":3,
                "_applyWay":255, "_allowNoneApplyWay":true, "_filterByEnemiesMode":false,
                "_enemyMode":0, "_filterByEnemiesTag":false, "_enemyTag":"",
                "_filterBuff":false, "_buffKeyExcluded":false, "_excludeInCombat":false,
                "_excludeDisappeared":false
            }),
        );
        let t = triggers(&mut b, owner, |s| finder.trigger(s, class, json!({})));
        b.search_trigger(&t, true);
        b.trigger_target(&t)
    };
    assert_eq!(find("RangedSelectorTrigger", true, 3), Some(first));
    assert_eq!(find("RangedSelectorTrigger", true, 1), Some(second));
    assert_eq!(find("RangedSelectorTrigger", false, 1), None);
    assert_eq!(find("SelectorTrigger", true, 1), None);
}

/// RangeSelector.Reset 2B15048 replaces the check that a trigger adds. Two abilities can share a selector, whose
/// last reset decides.
#[test]
fn the_last_reset_decides_who_hidden_is_found() {
    let (mut b, operator, [first, second]) = field([(5., 4.); 2]);
    b.add_buff(first, None, flagged("hidden", Flag::Hidden))
        .unwrap();
    let finder = oldest(2);
    let trigger = triggers(&mut b, operator, |s| {
        finder.trigger(s, "SelectorTrigger", json!({}))
    });
    let (_, targeting) = finder.add(&mut Searches::default());
    let own = b.trigger(&trigger).selector.clone().unwrap();
    assert_eq!(b.find_targets(&own).unwrap(), [second]);
    b.reset_selector(&own, &targeting, None);
    assert_eq!(b.find_targets(&own).unwrap(), [first, second]);
    b.reset_trigger(&trigger, &targeting);
    assert_eq!(b.find_targets(&own).unwrap(), [second]);
}

/// Unit.isHidden 2BC4350: an enemy in close combat is hidden to no operator, while an ally is all the same, but
/// for the invincible one that sleeps (27B5858).
#[test]
fn close_combat_gives_a_hidden_enemy_away() {
    let (mut b, operator, [first, _]) = field([(5., 4.), (0., 0.)]);
    let finds = |b: &BattleController, side: &str, id| {
        let mut b = b.clone();
        let finder = select(
            &oldest(9),
            "AdvancedSelector",
            json!({
                "_targetSide": side,
                "_ignoreTargetFree": true,
                "_ignoreAllyTargetFree": true,
                "_postFilter": 0,
                "_limitTargetNum": false,
            }),
        );
        let trigger = triggers(&mut b, operator, |s| {
            finder.trigger(s, "SelectorTrigger", json!({}))
        });
        let own = b.trigger(&trigger).selector.clone().unwrap();
        b.find_targets(&own).unwrap().contains(&id)
    };
    for flag in [Flag::Hidden, Flag::Invincible] {
        let mut b = b.clone();
        for id in [operator, first] {
            b.add_buff(id, None, flagged("hidden", flag)).unwrap();
        }
        assert!(!finds(&b, "ENEMY", first) && !finds(&b, "ALLY", operator));
        b.enemy_mut(first).blocker = ObjectPtr::new(&b, operator);
        b.hold(operator, &[first]);
        assert!(finds(&b, "ENEMY", first) && !finds(&b, "ALLY", operator));
        b.add_buff(operator, None, flagged("doze", Flag::Doze))
            .unwrap();
        assert_eq!(finds(&b, "ALLY", operator), flag == Flag::Invincible);
    }
    b.add_buff(first, None, flagged("camouflage", Flag::Camouflage))
        .unwrap();
    assert!(!finds(&b, "ENEMY", first));
    // `_forceIgnoreCamouflage` opens the check of the selector (2B26230) and not that of the trigger (2B498F0).
    let finder = select(
        &oldest(9),
        "AdvancedSelector",
        json!({ "_forceIgnoreCamouflage": true }),
    );
    assert_eq!(finder.found(&b, operator)[..1], [first]);
    let trigger = triggers(&mut b, operator, |s| {
        finder.trigger(s, "SelectorTrigger", json!({}))
    });
    assert!(!b.search_trigger(&trigger, true) || b.trigger_target(&trigger) != Some(first));
}

/// BlockedOrAdvancedSelector 2AC5EC0: whom its unit blocks comes first, in their order, whether in the range or
/// not and whatever the conditions say, but for the invincible (2ABDE5C). The range gives only the rest.
#[test]
fn a_blocker_takes_whom_it_holds_before_the_most_hated() {
    let (mut b, operator, [held, hated]) = field([(0., 0.), (5., 4.)]);
    let near = Finder::circle(2., json!({}));
    let one = select(&near, "BlockedOrAdvancedSelector", json!({}));
    b.unit_mut(hated)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    assert_eq!(one.found(&b, operator), [hated]);
    b.hold(operator, &[held]);
    assert_eq!(one.found(&b, operator), [held]);
    let with = |flag| {
        let mut b = b.clone();
        b.add_buff(held, None, flagged("flag", flag)).unwrap();
        one.found(&b, operator)
    };
    assert_eq!(with(Flag::TargetFree), [held]);
    assert_eq!(with(Flag::Invincible), [hated]);
    // _limitedMaxTargetNumToBlockedCnt 2BF911C counts at least one, unless the data allow none.
    b.unit_mut(operator)
        .overwrite(Attribute::BlockCnt, Fp::from(0));
    for (zero, expected) in [(false, vec![held]), (true, vec![])] {
        let changed = json!({
            "_limitTargetNum": false,
            "_limitedMaxTargetNumToBlockedCnt": true,
            "_allowZeroBlockCntLimit": zero,
        });
        let own = select(&near, "BlockedOrAdvancedSelector", changed);
        assert_eq!(own.found(&b, operator), expected);
    }
}

/// SelfSelector takes its own unit without a range or a condition.
#[test]
fn a_unit_can_select_itself() {
    let (mut b, operator, _) = field([(5., 4.); 2]);
    b.add_buff(operator, None, flagged("hidden", Flag::Hidden))
        .unwrap();
    let own = select(&Finder::circle(0., json!({})), "SelfSelector", json!({}));
    assert_eq!(own.found(&b, operator), [operator]);
}

/// AdvancedSelectorWithinHpRatio 2ABE3B4 compares exactly, and the one with a board (2ABE970) within the
/// tolerance of Fp.
#[test]
fn a_share_of_the_hp_can_be_asked_for() {
    let (mut b, operator, [first, second]) = field([(5., 4.); 2]);
    let hp = |b: &mut BattleController, id, hp: i32| {
        b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(4));
        b.unit_mut(id).hp = Fp::from(hp);
    };
    hp(&mut b, first, 2);
    hp(&mut b, second, 1);
    let asks = |most: bool, open: bool, least: bool| {
        json!({
            "_postFilter": 0,
            "_limitTargetNum": false,
            "_filerMaxHp": most,
            "_maxHpRatio": 0.5,
            "_maxHpExcludeEqual": open,
            "_loadMaxHpRatioFromBb": true,
            "_maxHpBlackboardKey": "most",
            "_filterMinHp": least,
            "_minHpRatio": 0.5,
            "_minHpExcludeEqual": false,
            "_loadMinHpRatioFromBb": false,
            "_minHpBlackboardKey": "",
        })
    };
    let classes = [
        "AdvancedSelectorWithinHpRatio",
        "AdvancedSelectorWithinHpRatioInBb",
    ];
    let found = |b: &BattleController, class, changed: Value, entries: &[(&str, f32)]| {
        let own = Finder {
            board: board(entries),
            ..select(&oldest(9), class, changed)
        };
        own.found(b, operator)
    };
    for class in classes {
        assert_eq!(
            found(&b, class, asks(true, false, false), &[]),
            [first, second]
        );
        assert_eq!(found(&b, class, asks(true, true, false), &[]), [second]);
        assert_eq!(found(&b, class, asks(false, false, true), &[]), [first]);
    }
    let most = [("most", 0.25)];
    assert_eq!(
        found(&b, classes[0], asks(true, false, false), &most),
        [first, second]
    );
    assert_eq!(
        found(&b, classes[1], asks(true, false, false), &most),
        [second]
    );
    // One raw step over the half.
    b.unit_mut(first).hp = Fp::from_raw(Fp::from(2).raw_value() + 4);
    let within = |class| found(&b, class, asks(true, false, false), &[]).contains(&first);
    assert_eq!(classes.map(within), [false, true]);
}

/// The options of a TileSelector that lets every tile through but for what `changed` says.
fn tile_options(changed: Value) -> Value {
    let mut fields = json!({
        "buildableType": 0,
        "allowNoneBuildableType": true,
        "passableMask": 0,
        "allowNonePassableMask": true,
        "checkBuildableOrPassable": false,
        "allowAllAdvancedBuildableMask": true,
        "advancedBuildableMask": 0,
        "advancedBuildableMaskExcept": false,
        "checkHeightType": false,
        "heightType": 0,
        "checkTileTypes": false,
        "tileTypesMask": 0,
        "exceptTileTypes": false,
        "checkTileMode": false,
        "checkTileMoveCost": false,
        "checkExtraBuildableCheckers": false,
        "checkTileHidden": false,
        "allowedTileBlackboardKey": "",
        "excludeTileBlackboardKey": "",
    });
    for (name, value) in changed.as_object().unwrap() {
        fields[name] = value.clone();
    }
    fields
}

/// TileSelector over the whole map with these options and fields changed.
pub(super) fn tiles(options: Value, changed: Value) -> Finder {
    let mut fields = json!({
        "_options": tile_options(options),
        "_needProfessionMask": false,
        "_checkUnitType": false,
        "_unitTypeMask": "ALL",
        "_targetSide": 2,
        "_targetMotion": 3,
        "_targetCategory": 1,
        "_checkTileHitRange": false,
        "_limitTargetNum": false,
        "_maxNum": 1,
        "_filterType": 0,
        "_ignoreBlackList": false,
        "_excludeOwnerRootTile": false,
        "_alwaysRandomInTheEnd": false,
        "_ignoreHitRange": false,
        "_alwaysSort": false,
        "_extraFilterTypeList": [],
    });
    for (name, value) in changed.as_object().unwrap() {
        fields[name] = value.clone();
    }
    Finder {
        class: part(
            &fields,
            find(
                SELECTORS,
                if fields.get("_distToOwner").is_some() {
                    "FilterAttackRangeCoverTileSelector"
                } else {
                    "TileSelector"
                },
            )
            .unwrap(),
        ),
        ..Finder::all("GlobalRange", json!({}))
    }
}

// 2B32104, 2B34DAC: no hatred hits still means nearest first, with no random draw for that slot.
#[test]
fn filter_seven_refills_only_the_unclaimed_suffix() {
    let (mut b, op, _) = field([(5., 3.); 2]);
    let make = |k| {
        tiles(
            json!({}),
            json!({"_filterType":7,"_limitTargetNum":true,"_maxNum":k}),
        )
    };
    let filter = crate::parts::tile_filters(7).unwrap();
    let mut rng = b.random_imp().clone();
    let owner = make(2).give(&mut b, op);
    let mut cells = vec![tile(3, 2), tile(3, 5), tile(3, 4), tile(3, 3)];
    (filter.shorten)(&mut b, &owner, &mut cells);
    let j = rng.range_int(1, 3) as usize;
    assert_eq!(cells, [tile(3, 4), [tile(3, 4), tile(3, 2), tile(3, 3)][j]]);
    assert_eq!(b.random_imp().next(), rng.next());
    let mut cells = vec![tile(3, 4), tile(3, 6)];
    (filter.shorten)(&mut b, &owner, &mut cells);
    assert_eq!(cells, [tile(3, 4), tile(3, 6)]);
    assert_eq!(b.random_imp().next(), rng.next());
}

/// TileSelector 2B3BA80, 2B2D1E4 and 2B3B3A4: the conditions of a tile, `tileTypeDict` (2C07DB4), the four tiles on
/// which nothing appears, its own one, and the limit. Only one that has too many shuffles, and then all of them.
#[test]
fn coverage_rebuilds_after_range_changes_and_unsubscribes_on_finish() {
    use crate::engine::{Arg, BattleEvent, UnitEvent};
    let (mut b, owner, _) = field([(0., 0.); 2]);
    let finder = tiles(
        json!({}),
        json!({"_distToOwner":0.,"_distToOwnerCompareType":3}),
    );
    let s = finder.give(&mut b, owner);
    assert!(b.selector(&s).listening);
    assert!(!b.find_tiles(&s).is_empty());
    assert!(b.selector(&s).coverage.is_some());
    b.emit(BattleEvent::RangeChanged, owner, Arg::Nothing);
    assert!(b.selector(&s).coverage.is_none());
    b.emit(UnitEvent::Finish, owner, Arg::Nothing);
    assert!(!b.selector(&s).listening);
}

#[test]
fn a_selector_of_tiles_asks_the_map() {
    let (mut b, operator, _) = field([(5., 4.); 2]);
    let found = |b: &BattleController, finder: Finder| {
        let mut b = b.clone();
        let mut random = b.random_imp().clone();
        let own = finder.give(&mut b, operator);
        let tiles = b.find_tiles(&own);
        let next = b.random_imp().next();
        let draws = std::iter::from_fn(|| Some(random.next()));
        (tiles, draws.take_while(|&draw| draw != next).count())
    };
    let all = b.all_tiles().collect::<Vec<_>>();
    let those = |b: &BattleController, takes: &dyn Fn(&Tile) -> bool| {
        let tiles = all.iter().copied().filter(|&at| takes(b.tile(at)));
        tiles.collect::<Vec<_>>()
    };
    assert_eq!(found(&b, tiles(json!({}), json!({}))), (all.clone(), 0));
    let high = json!({ "checkHeightType": true, "heightType": 1 });
    let expected = those(&b, &|tile| tile.highland);
    assert!(!expected.is_empty() && expected.len() < all.len());
    assert_eq!(found(&b, tiles(high, json!({}))).0, expected);
    let melee = json!({ "buildableType": 1, "allowNoneBuildableType": false });
    let expected = those(&b, &|tile| tile.buildable & 1 != 0);
    assert!(expected.contains(&tile(3, 5)) && !expected.contains(&tile(4, 5)));
    assert_eq!(found(&b, tiles(melee, json!({}))).0, expected);
    // END 4 and START 8.
    let ends =
        |except| json!({ "checkTileTypes": true, "tileTypesMask": 12, "exceptTileTypes": except });
    let named = |tile: &Tile| ["tile_start", "tile_end"].contains(&&*tile.key);
    let expected = those(&b, &named);
    assert_eq!(found(&b, tiles(ends(false), json!({}))).0, expected);
    assert_eq!(
        found(&b, tiles(ends(true), json!({}))).0,
        those(&b, &|tile| !named(tile))
    );
    assert!(!expected.is_empty());
    let blacklist = found(&b, tiles(json!({}), json!({ "_ignoreBlackList": true }))).0;
    assert_eq!(blacklist, those(&b, &|tile| !named(tile)));
    let own = found(
        &b,
        tiles(json!({}), json!({ "_excludeOwnerRootTile": true })),
    )
    .0;
    assert!(own.len() == all.len() - 1 && !own.contains(&tile(3, 5)));

    let limited = |shuffles, most: i32| json!({ "_limitTargetNum": true, "_maxNum": most, "_alwaysRandomInTheEnd": shuffles });
    assert_eq!(
        found(&b, tiles(json!({}), limited(false, 2))),
        (all[..2].to_vec(), 0)
    );
    let (some, draws) = found(&b, tiles(json!({}), limited(true, 2)));
    assert_eq!((some.len(), draws), (2, all.len() - 1));
    assert_eq!(
        found(&b, tiles(json!({}), limited(true, 256))),
        (all.clone(), 0)
    );
    let given = Finder {
        board: board(&[("max_cnt", 3.9)]),
        ..tiles(json!({}), json!({}))
    };
    assert_eq!(found(&b, given).0, all[..3]);
    // 2B3BC58, 2BD3DA0: from where its own unit can be hit does not limit which tiles it chooses.
    b.unit_mut(operator).class = Arc::new(HitRange(Some("x-4".into())));
    assert_eq!(found(&b, tiles(json!({}), json!({}))).0, all);

    // TileTrigger 2B4B09C, every 5 frames, with its own unit as the target (2B4AEA8).
    for (least, enough) in [(all.len(), true), (all.len() + 1, false)] {
        let mut b = b.clone();
        let trigger = triggers(&mut b, operator, |searches| {
            tiles(json!({}), json!({})).trigger(
                searches,
                "TileTrigger",
                json!({ "_minTileNum": least }),
            )
        });
        assert_eq!(b.search_trigger(&trigger, false), enough);
        assert_eq!(b.trigger_target(&trigger), Some(operator));
        assert_eq!(b.trigger(&trigger).ticker.next, b.fixed_frame_cnt() + 5);
    }
}

/// OnAbilityRangeForwardExtend 2BD6140: a change of attribute 15 reaches the range of an attack through its
/// trigger (2B4A338) if the mode asks for that, and a range that two share is one.
#[test]
fn a_forward_extension_reaches_the_ranges_that_follow() {
    let (b, operator, _) = field([(5., 4.); 2]);
    let finder = Finder {
        shapes: square((0., 0.), (1., 1.)),
        range: Some("PhysicsRange"),
        fields: json!({ "_extendable": true }),
        ..oldest(1)
    };
    let more = Buff {
        modifiers: vec![AttributeModifier {
            attribute: Attribute::RangeForwardExtend,
            operation: Operation::Addition,
            value: Fp::from(2),
        }],
        ..buff("more", &[])
    };
    for (class, follows, height) in [
        ("SelectorTrigger", true, 3.),
        ("SelectorTrigger", false, 1.),
        ("TileTrigger", true, 1.),
    ] {
        let mut b = b.clone();
        let trigger = triggers(&mut b, operator, |searches| {
            let own = finder.trigger(searches, class, json!({}));
            if follows {
                searches.follows.push(own);
            }
            own
        });
        b.add_buff(operator, None, more.clone()).unwrap();
        let own = b.trigger(&trigger).selector.clone().unwrap();
        let range = b.selector(&own).range.clone().unwrap();
        let expected = square((0., (height - 1.) / 2.), (1., height));
        assert_eq!(b.ranges.get(&range).shapes, expected, "{class} {follows}");
        // One that is reset takes what its unit has by then.
        let (_, targeting) = finder.add(&mut Searches::default());
        b.reset_selector(&own, &targeting, None);
        assert_eq!(b.ranges.get(&range).shapes, square((0., 1.), (1., 3.)));
    }
    // A second selector on the object has the same range.
    let mut searches = Searches::default();
    let (own, _) = finder.add(&mut searches);
    let range = searches.selectors[own.0].range;
    let class = selector("SelfSelector", json!({}));
    let other = searches.selector(
        -9,
        SelectorData {
            class,
            my_tile: None,
            range,
            children: Vec::new(),
        },
    );
    let mut b = b.clone();
    let unit = b.unit_mut(operator);
    unit.searches = Arc::new(searches);
    for mode in &mut unit.modes {
        mode.attack = None;
        mode.trigger = None;
    }
    b.set_up_searches(operator);
    let own = b.unit(operator).selectors[own.0].clone();
    let (_, targeting) = finder.add(&mut Searches::default());
    b.reset_selector(&own, &targeting, None);
    b.add_buff(operator, None, more).unwrap();
    b.reset_selector(&own, &targeting, None);
    let other = b.unit(operator).selectors[other.0].clone();
    let range = b.selector(&other).range.clone().unwrap();
    assert_eq!(b.ranges.get(&range).shapes, square((0., 1.), (1., 3.)));
}

/// 2B66038: the aura of Croissant lies beside her body, and the range of her attack below it.
#[test]
fn only_what_lies_below_the_body_turns() {
    let (b, croissant, _) = neighbours();
    let unit = b.unit(croissant);
    let attack = unit.combat.modes[unit.mode].trigger.unwrap();
    let selector = unit.searches.triggers[attack.0].selector.unwrap();
    let attack = unit.searches.selectors[selector.0].range.unwrap();
    let game = b.game().unwrap();
    let talents = game.run.squad[b.character(croissant).data].talents.iter();
    let aura = talents
        .flat_map(|t| &t.ability)
        .find_map(|k| unit.combat.abilities[k.0].range);
    let turns = [attack, aura.unwrap()].map(|range| unit.searches.ranges[range.0].turns);
    assert_eq!(turns, [true, false]);
}

/// 2B021AC sorts 128 of them by `_postFilter` and then by taunt, before it takes `_maxNum`.
#[test]
fn the_taunt_can_decide_after_the_order() {
    let (mut b, operator, [near, far]) = field([(5., 4.), (6., 4.)]);
    b.unit_mut(far)
        .overwrite(Attribute::TauntLevel, Fp::from(1));
    let one = |last| {
        let changed = json!({ "_postFilter": 11, "_sortByTauntAtLast": last });
        Finder::circle(100., changed).found(&b, operator)
    };
    assert_eq!((one(false), one(true)), (vec![near], vec![far]));
}

/// OnPostFilter 2AB7124 leaves out the owner only among allies.
#[test]
fn a_unit_can_leave_itself_out() {
    let (b, operator, _) = field([(5., 4.); 2]);
    let found = |out| {
        let changed = json!({ "_targetSide": "ALLY", "_postFilter": 0, "_excludeOwner": out });
        Finder::circle(0.1, changed).found(&b, operator)
    };
    assert_eq!((found(false), found(true)), (vec![operator], vec![]));
}

/// _CheckSecondFilter 2B19B58, over the order by distance: the applyWay, a tag, and a buff that is there or not,
/// from anyone or from the owner alone.
#[test]
fn a_second_filter_goes_before_the_order() {
    let (mut b, operator, [near, far]) = field([(5., 4.), (6., 4.)]);
    b.add_buff(far, Some(near), buff("mark", &[])).unwrap();
    b.enemy_mut(near).way = 2;
    b.enemy_mut(far).way = 1;
    b.enemy_mut(far).tags = Arc::new(["tag".into()]);
    let first = |kind: u8, mut changed: Value| {
        changed["_postFilter"] = json!(11);
        changed["_secondaryFilter"] = json!(kind);
        let finder = Finder::circle(100., json!({}));
        select(&finder, "SecondaryFilterAdvancedSelector", changed).found(&b, operator)
    };
    assert_eq!(first(1, json!({})), [near]);
    assert_eq!(first(5, json!({})), [far]);
    assert_eq!(first(2, json!({ "_filterTag": "tag" })), [far]);
    assert_eq!(first(2, json!({ "_filterTag": "ta" })), [near]);
    let marked = |sourced, without| {
        first(
            3,
            json!({ "_buffKey": "mark", "_filterBuffSource": sourced, "_withoutThisBuff": without }),
        )
    };
    assert_eq!(marked(false, false), [far]);
    assert_eq!(marked(true, false), [near]);
    assert_eq!(marked(false, true), [near]);
}
