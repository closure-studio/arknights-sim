use super::ability_component_tests::{animated, easy, spec};
use super::buff_tests::{buff, run_for, struck, stunning};
use super::node_tests::{
    Act, ability_name, always_next, area, atk_scale, clear_all, clear_sp, create, derive,
    finish_derived, if_mode, if_not, interrupt, new, rally, run, show_sp, strikes, switch_mode,
    trigger, with,
};
use super::push_tests::held;
use super::search_tests::validator;
use super::side_tests::advance_until;
use super::skill_tests::{alone, fill, only, run_to};
use super::talent_tests::{edited_neighbours, neighbours, passive, uids};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{Attribute, InstanceId, Operation as Op};
use crate::entity::{
    AbilityBuff, AbilitySpec, Animation, Character, ComponentKey, DamageType, Marker, Replaced,
    TargetSource, Timeline,
};
use crate::parts::ability::ranged::{Plain, Ranged};
use crate::parts::ability::{action, aura, buff as ability_buff, group};
use crate::parts::behaviour::buff::{AfterAffecting, Armed};
use crate::trace::Event;
use serde_json::json;

const CARDIGAN: &str = "char_209_ardign";
const CROISSANT: &str = "char_201_moeshd";
const IDLE: i32 = 1;
const FROM: u32 = 40;
pub(super) const ENDLESS: i64 = 773_094_113_280_000;
const TICK: i64 = 143_165_440;

pub(super) fn plain(key: &str) -> AbilityBuff {
    passive(key, BuffEvent::BuffStart, vec![])
}

fn after(mut spec: AbilitySpec, keys: &[&str]) -> AbilitySpec {
    if !keys.is_empty() {
        spec.behaviours.push(Arc::new(AfterAffecting {
            buffs: keys.iter().map(|k| plain(k).data).collect(),
            stop_only: false,
        }));
    }
    spec
}
pub(super) fn gives(key: &str) -> AbilitySpec {
    buffs(plain(key), &[])
}
pub(super) fn buffs(passive: AbilityBuff, keys: &[&str]) -> AbilitySpec {
    after(
        spec(ability_buff::ActiveBuff {
            base: easy(),
            buffs: vec![passive.data].into(),
            casting: false,
            update_on_spell: false,
            early: false,
            ignore_infinite: false,
            duration: false,
            pre: Fp::from(0),
            escape: Fp::from(0),
        }),
        keys,
    )
}
pub(super) fn acts(key: &str, event: Option<f32>, keys: &[&str]) -> AbilitySpec {
    let mut base = animated();
    base.base.event = event.is_some();
    base.clock = crate::engine::ability::Clock::Animation;
    base.period = 0.;
    base.cap = 1.;
    base.source = TargetSource::Owner;
    base.buffs = vec![plain(key).data].into();
    base.keys[0] = format!("fixture_{}", event.unwrap_or(f32::INFINITY)).into();
    after(
        spec(action::ToOwner {
            base,
            actions: crate::engine::action::ActionList::new(vec![]),
        }),
        keys,
    )
}
pub(super) fn fixture_clips(combat: &mut crate::entity::Combat) {
    for (i, spec) in combat.abilities.iter_mut().enumerate() {
        let Some(action) = spec.class.concrete().downcast_ref::<action::ToOwner>() else {
            continue;
        };
        let key = &action.base.keys[0];
        let Some(time) = key.strip_prefix("fixture_") else {
            continue;
        };
        // This fixture grants a per-target buff, so it actually needs a self selector.
        spec.selector = Some(Arc::make_mut(&mut combat.searches).selector(
            i64::MIN + i as i64,
            crate::engine::SelectorData {
                my_tile: None,
                class: super::search_tests::selector("SelfSelector", serde_json::json!({})),
                range: None,
                children: Vec::new(),
            },
        ));
        let t = Arc::new(Timeline {
            name: Default::default(),
            duration: if action.base.period > 0. {
                action.base.period
            } else {
                1.
            },
            markers: vec![(time.parse().unwrap(), Marker::Attack)].into(),
        });
        combat.clips.0.insert(
            key.clone(),
            Arc::new(Animation {
                faces: [Some(t.clone()), Some(t), None],
                mounts: Default::default(),
                speed: 1.,
                looping: false,
            }),
        );
    }
}
fn group(first: usize, children: &[AbilitySpec], always_next: bool) -> AbilitySpec {
    let mut spec = spec(group::Group {
        plan: Arc::new(group::Sequence {
            skip_repeated_data: false,
            stop_if_idle: false,
            longest: false,
            always_next,
            skip_failed: false,
            check: false,
            fire: false,
            stop: true,
            reset: true,
            interruptible: (0..children.len()).collect(),
            stop_on_death: false,
            at_point: false,
            loops: Vec::new(),
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: false,
        escape: false,
    });
    spec.children = (first..first + children.len())
        .map(|i| (ComponentKey(i), None))
        .collect();
    spec
}
fn remaining(b: &BattleController, id: InstanceId, key: ComponentKey) -> usize {
    let a = b.part(id, key.0);
    a.children.len() - a.own.get::<group::Jobs>().selected.unwrap()
}

pub(super) fn with_group(
    children: Vec<AbilitySpec>,
    always_next: bool,
    others: Vec<AbilitySpec>,
) -> (BattleController, InstanceId, usize) {
    let mut first = 0;
    let mut b = alone(CARDIGAN, &[], |run| {
        let combat = &mut run.squad[0].combat;
        first = combat.abilities.len();
        let group = group(first, &children, always_next);
        combat.abilities.extend(children);
        combat.abilities.push(group);
        combat.abilities.extend(others);
        fixture_clips(combat);
        combat.commons = (first..combat.abilities.len()).map(ComponentKey).collect();
        for (index, ability) in combat.abilities.iter_mut().enumerate() {
            Arc::make_mut(&mut ability.meta).name = ability_name(index).unwrap().into();
        }
    });
    run_to(&mut b, FROM);
    let id = only(&b);
    (b, id, first)
}

fn stand() -> Vec<AbilitySpec> {
    vec![
        gives("begin"),
        acts("heal", None, &[]),
        acts("damage", Some(0.28), &["end"]),
    ]
}

fn rows(b: &BattleController, own: u32, from: usize) -> Vec<(u32, String)> {
    let buffs = super::side_tests::buffs(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| {
        let row = match &r.event {
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if *uid == own => format!("on {}", buffs[buff].1),
            Event::BuffOff { uid, buff } if *uid == own => format!("off {}", buffs[buff].1),
            Event::Effect { uid, .. } if *uid == own => "effect".into(),
            Event::CastEnd {
                uid,
                reason,
                before,
                after,
                ..
            } if *uid == own => format!("end {reason} {before} {after}"),
            Event::UnitState { uid, from, to } if *uid == own => format!("{from} -> {to}"),
            Event::Modify {
                uid, applied: 0, ..
            } if *uid == own => "unchanged".into(),
            Event::Modify {
                uid,
                target_type: 0,
                real,
                ..
            } if *uid == own => format!("hp {real}"),
            Event::Cast { uid, target, .. } if *uid == own && *target == own => "to itself".into(),
            _ => return None,
        };
        Some((r.frame - FROM, row))
    });
    rows.collect()
}

fn rows_of(
    b: &mut BattleController,
    id: InstanceId,
    act: impl FnOnce(&mut BattleController),
) -> Vec<(u32, String)> {
    let (own, from) = (b.instance_uid(id), b.trace().unwrap().len());
    act(b);
    rows(b, own, from)
}

fn texts(rows: &[(u32, String)]) -> Vec<&str> {
    rows.iter().map(|(_, row)| &**row).collect()
}

fn grouped(key: &str, priority: i32, modifiers: &[(Attribute, Op, f32)]) -> AbilityBuff {
    let mut passive = plain(key).like(buff(key, modifiers));
    let data = passive.edit();
    (data.named, data.priority) = (Some("g".into()), Some(priority));
    passive
}
