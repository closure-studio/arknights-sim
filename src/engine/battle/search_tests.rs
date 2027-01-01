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

pub(super) fn part<T>(fields: &Value, read: impl FnOnce(&mut dyn Fields) -> Result<T>) -> T {
    let read = Log::load(|log| {
        let mut object = Field::root(log, Path::new("test"), fields).object()?;
        read(&mut object)
    });
    read.unwrap()
}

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

pub(super) fn validator(class: &str, tags: &[&str], changed: Value) -> Validator {
    let mut options = options();
    options["targetSide"] = "ALLY".into();
    for (name, value) in changed.as_object().unwrap() {
        options[name] = value.clone();
    }
    let fields = json!({ "_tags": tags, "_targetOptions": options });
    part(&fields, find(VALIDATORS, class).unwrap())
}

#[derive(Clone)]
pub(super) struct Finder {
    pub class: Arc<dyn SelectorClass>,
    pub range: Option<&'static str>,
    pub shapes: Vec<Shape>,
    pub scale: f32,
    pub offset: Vec2,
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

    pub fn circle(radius: f32, changed: Value) -> Self {
        let center = (0., 0.);
        let shapes = vec![Shape::Circle { center, radius }];
        Self::new(selector("AdvancedSelector", changed), shapes)
    }

    fn all(range: &'static str, fields: Value) -> Self {
        let changed = json!({ "_targetSide": "ALL", "_targetMotion": "ALL", "_postFilter": 0, "_limitTargetNum": false });
        Self {
            range: Some(range),
            fields,
            ..Self::new(selector("AdvancedSelector", changed), Vec::new())
        }
    }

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

    pub fn give(&self, battle: &mut BattleController, id: InstanceId) -> SelectorRef {
        let mut searches = Searches::clone(&battle.unit(id).searches);
        let (selector, targeting) = self.add(&mut searches);
        battle.unit_mut(id).searches = Arc::new(searches);
        battle.set_up_searches(id);
        let selector = battle.unit(id).selectors[selector.0].clone();
        battle.reset_selector(&selector, &targeting, None);
        selector
    }

    pub fn found(&self, battle: &BattleController, id: InstanceId) -> Vec<InstanceId> {
        let mut battle = battle.clone();
        let selector = self.give(&mut battle, id);
        battle.find_targets(&selector).unwrap_or_default()
    }

    fn candidates(&self, battle: &BattleController, id: InstanceId) -> Option<Vec<InstanceId>> {
        let mut battle = battle.clone();
        let selector = self.give(&mut battle, id);
        let [x, y, _] = battle.root_position(id);
        battle.search_range(&selector, (x, y))
    }

    pub fn trigger(&self, searches: &mut Searches, class: &str, changed: Value) -> TriggerId {
        let (selector, targeting) = self.add(searches);
        let trigger = trigger(searches, class, changed, Some(selector), Vec::new());
        searches.resets.push((trigger, targeting));
        trigger
    }
}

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

// 27BFE20–48 before 2BCFA7C. A nested cast sees both bodies and neither table entry.

// 27BAFD8, 2B9A9F4, 2B99E48: the layer changes before registration, the object after its fade.

#[derive(Debug)]
struct HitRange(Option<Arc<str>>);
impl UnitClass for HitRange {
    fn hit_range_id(&self, _: &BattleController, _: InstanceId) -> Option<Arc<str>> {
        self.0.clone()
    }
}

fn board(entries: &[(&str, f32)]) -> Blackboard {
    let entries = entries.iter();
    let entry = |&(key, value): &(&str, f32)| (key.to_owned(), BlackboardValue::Number(value));
    entries.map(entry).collect()
}

fn oldest(most: i32) -> Finder {
    Finder::circle(100., json!({ "_postFilter": 11, "_maxNum": most }))
}

fn select(finder: &Finder, class: &str, changed: Value) -> Finder {
    Finder {
        class: selector(class, changed),
        ..finder.clone()
    }
}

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
