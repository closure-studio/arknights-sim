//! What a class changes in the common flow.
use super::enemy::EnemyClass;
use super::{UNITS, UnitKind, UnitReader};
use crate::engine::context::AttackInfo;
use crate::engine::{
    BattleController, Buff, CancelReason, Fp, InstanceId, Modifier, ObjectPtr, Reason, UnitClass,
    edited_neighbours,
};
use crate::entity::{DamageType, Element};
use crate::read::{Field, Log};
use crate::trace::Event;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

type Row = (&'static str, UnitKind, UnitReader);

/// A battle in which every enemy is of the class that `table` has under this name, with these `fields`, and
/// one of them.
fn battle(table: &[Row], name: &str, fields: &Value) -> (BattleController, InstanceId) {
    let (.., read) = table.iter().find(|(own, ..)| *own == name).unwrap();
    let class = Log::load(|log| {
        let mut object = Field::root(log, Path::new("test"), fields).object()?;
        let class = read(&mut object)?;
        object.close();
        Ok(class)
    });
    let class = class.unwrap();
    let (b, ..) = edited_neighbours(|run| {
        for enemy in &mut run.enemies {
            enemy.class = Arc::clone(&class);
        }
    });
    let id = b.enemies().next().unwrap().0;
    (b, id)
}

/// What the unit `id` with 5 HP makes of a damage of 3 of this type, or of a heal: whether it takes it, its HP
/// and the real delta.
fn hit(b: &mut BattleController, id: InstanceId, damage: DamageType) -> (bool, i32, i32) {
    b.unit_mut(id).hp = Fp::from(5);
    let (three, own) = (Fp::from(3), ObjectPtr::new(b, id));
    let mut modifier = match damage {
        DamageType::Heal => Modifier::heal(three, None, own),
        _ => {
            let info = AttackInfo::new(three, damage, Fp::from(1));
            Modifier::damage(three, &info, None, own)
        }
    };
    let taken = b.apply_modifier(id, &mut modifier, false);
    let hp = b.unit(id).hp;
    (taken, hp.as_int(), modifier.real_delta.as_int())
}

/// 2BB6AF8: each damage that it takes is one HP, and a heal nothing.
#[test]
fn a_thing_loses_one_hp_for_each_hit() {
    use DamageType::{Arts, Heal, Physical, Pure};
    const THING: &str = "Torappu.Battle.PropLikeEnemy";
    let fields = |accepts: bool, mode: Option<i32>, sp: bool| {
        json!({
            "_acceptSpecificDamageType": accepts,
            "_acceptDamageType": "MAGICAL",
            "_basicEffects": [],
            "_onlyAffectSpecificModeIndex": mode.is_some(),
            "_specificModeIndex": mode.unwrap_or(0),
            "_hasSp": sp,
        })
    };
    let (common, one, none) = ((true, 2, -3), (true, 4, -1), (false, 5, 0));
    for (name, fields, expected) in [
        ("Torappu.Battle.Enemy", json!({}), [common, common, common]),
        (THING, fields(false, None, false), [one; 3]),
        (THING, fields(true, None, false), [none, one, one]),
        (THING, fields(true, Some(0), false), [none, one, one]),
        (THING, fields(true, Some(1), false), [common; 3]),
    ] {
        let (mut b, id) = battle(UNITS, name, &fields);
        let class = &b.unit(id).class;
        assert_eq!(class.is_prop_like(0, false), name == THING);
        assert_eq!(class.is_prop_like(0, true), expected != [common; 3]);
        let hits = [Physical, Arts, Pure].map(|damage| hit(&mut b, id, damage));
        assert_eq!(hits, expected, "{fields}");
    }
    // A heal has a type too (2BB6C40).
    for (accepts, expected) in [(false, (true, 5, 0)), (true, none)] {
        let (mut b, id) = battle(UNITS, THING, &fields(accepts, None, false));
        assert_eq!(hit(&mut b, id, Heal), expected);
    }
    // 2BB6BD8, 2BB6D28: its elements are common, its SP too if it has any.
    for sp in [false, true] {
        let (mut b, id) = battle(UNITS, THING, &fields(false, None, sp));
        let own = ObjectPtr::new(&b, id);
        let left = b.unit(id).ep.left(Element::Fire);
        let mut burn = b.element_damage(Fp::from(3), Element::Fire, None, id);
        assert!(b.apply_modifier(id, &mut burn, false));
        assert_eq!(b.unit(id).ep.left(Element::Fire), left - Fp::from(3));
        let mut gain = Modifier::sp(Fp::from(1), None, own);
        assert_eq!(b.apply_modifier(id, &mut gain, false), sp);
    }
}

/// A class of no game. Nothing hurts it, and its shield counts its updates.
#[derive(Debug)]
struct Clock;

impl UnitClass for Clock {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    /// In the place of the common step.
    fn take_damage(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        modifier: &mut Modifier,
        _: bool,
    ) {
        modifier.cancel(CancelReason::None);
    }
    /// After the step of the enemy.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        EnemyClass.tick_unit(battle, id, dt);
        let unit = battle.unit_mut(id);
        unit.es = unit.es + Fp::from(1);
    }
}

/// A class of no game. It lives without HP until it leaves, which its shield counts, and stays for half a
/// second.
#[derive(Debug)]
struct Idol;

impl UnitClass for Idol {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn alive(&self, battle: &BattleController, id: InstanceId) -> bool {
        battle.unfinished(id)
    }
    fn finish_me(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        let unit = battle.unit_mut(id);
        unit.es = unit.es + Fp::from(1);
        EnemyClass.finish_me(battle, id, reason);
    }
    fn recycle_delay(&self, _: &BattleController, _: InstanceId) -> f32 {
        0.5
    }
}

/// 2BA25F8, 27BE374 and slot 68: the common flow asks the class whether a unit lives, brings it to its end once
/// and waits as long as the class says.
#[test]
fn a_class_decides_who_lives_and_how_it_leaves() {
    let table: &[Row] = &[("Idol", UnitKind::Enemy, |_| Ok(Arc::new(Idol)))];
    let run = |table, name| {
        let (mut b, id) = battle(table, name, &json!({}));
        let unit = b.unit_mut(id);
        (unit.hp, unit.es) = (Fp::from(0), Fp::from(0));
        let own = ObjectPtr::new(&b, id);
        let info = AttackInfo::new(Fp::from(3), DamageType::Pure, Fp::from(1));
        let mut modifier = Modifier::damage(Fp::from(3), &info, None, own);
        let hit = (b.alive(id), b.apply_modifier(id, &mut modifier, false));
        if !hit.1 {
            b.finish_me(id, Reason::HpZero);
        }
        let (left, from) = (b.unit(id).es.as_int(), b.fixed_frame_cnt());
        while b.instance_uid(id) != 0 {
            b.on_tick(|_, _| {});
        }
        (hit, left, b.fixed_frame_cnt() - from)
    };
    assert_eq!(run(table, "Idol"), ((true, true), 1, 15));
    let common = run(UNITS, "Torappu.Battle.Enemy");
    assert_eq!(common, ((false, false), 0, 30));
}

/// Another class is an implementation and a line of the table.
#[test]
fn a_class_replaces_a_step_and_extends_another() {
    let table: &[Row] = &[("Clock", UnitKind::Enemy, |_| Ok(Arc::new(Clock)))];
    let run = |table, name| {
        let (mut b, id) = battle(table, name, &json!({}));
        let hit = hit(&mut b, id, DamageType::Pure);
        b.unit_mut(id).es = Fp::from(0);
        // Its time passes in the common step.
        let short = Buff {
            key: "short".into(),
            flags: vec![],
            modifiers: vec![],
            lifetime: Some(Fp::from_float(0.2)),
        };
        b.add_buff(id, None, short).unwrap().unwrap();
        let (from, own) = (b.fixed_frame_cnt(), b.instance_uid(id));
        for _ in 0..10 {
            b.on_tick(|_, _| {});
        }
        let rows = b.trace().unwrap().iter();
        let ends = rows.filter(|r| matches!(r.event, Event::BuffOff { uid, .. } if uid == own));
        let ends = ends.map(|r| r.frame - from).collect::<Vec<_>>();
        (hit, ends, b.unit(id).es.as_int())
    };
    // 0.2 as a float is a little more than six updates.
    assert_eq!(run(table, "Clock"), ((false, 5, 0), vec![7], 10));
    let common = run(UNITS, "Torappu.Battle.Enemy");
    assert_eq!(common, ((true, 2, -3), vec![7], 0));
}
