//! Whom one cast reaches, and what its hits put on them. In 94-p56c battle 4 Popukar (UID 606) blocks
//! 596 and 608, and Meteor (580) casts S2 in F1440 on five of the six enemies in her range.
use super::ability_tests::captured_battle;
use super::buff_tests::{flagged, stunning};
use super::search_tests::{Finder, selector};
use super::side_tests::{DATA, start};
use super::*;
use crate::engine::{Attribute, Flag, InstanceId};
use crate::parts::sorts;
use crate::stage::SpSource;
use crate::trace::Trace;
use serde_json::json;

pub(super) const C4: &str = "stage wk_armor_2
run seed=78182649
member 2147483651 char_500_noirc 0 30 0 0 -1 0
member 2147483654 char_126_shotst 1 1 0 0 1 7
member 2147483700 char_281_popka 1 1 0 0 0 7
op 40fffff0 0 2147483651 5 3 3
op 418bfff7 0 2147483654 4 3 0
op 4216aaa1 0 2147483700 6 4 3
op 423ffff4 2 2147483654 4 3 0
op 429d554c 2 2147483700 6 4 0
op 42a2aaa0 2 2147483654 4 3 0
";
const METEOR: u32 = 580;
const POPUKAR: u32 = 606;
const SIX: [u32; 6] = [576, 578, 582, 596, 608, 613];

fn unit(b: &BattleController, uid: u32) -> InstanceId {
    let units = b.units().map(|(id, _)| id);
    units
        .into_iter()
        .find(|&id| b.instance_uid(id) == uid)
        .unwrap()
}

fn run_to(b: &mut BattleController, frame: u32) {
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
}

fn at(frame: u32) -> BattleController {
    let mut b = captured_battle(573, C4);
    run_to(&mut b, frame);
    b
}

fn story(b: &BattleController, source: u32, frame: u32) -> Vec<(u32, String)> {
    let buffs = side_tests::buffs(b);
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= frame);
    let word = |r: &Record| {
        Some(match &r.event {
            Event::Effect { uid, target, .. } if *uid == source => format!("effect {target}"),
            Event::Launch {
                source: of, key, ..
            } if *of == source => format!("launch {key}"),
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if buffs[buff].0 == source => format!("{} on {uid}", buffs[buff].1),
            Event::Modify {
                uid,
                source: of,
                target_type: 0,
                ..
            } if *of == source => format!("hit {uid}"),
            Event::Sp { uid, before, after } if *uid == source && after < before => {
                format!("pay {}", before >> 32)
            }
            Event::CastEnd { uid, reason, .. } if *uid == source => format!("end {reason}"),
            Event::Log {
                log_type: 3,
                source: of,
                extra,
                ..
            } if extra == "2" => format!("die {}", of.uid),
            _ => return None,
        })
    };
    records.filter_map(|r| Some((r.frame, word(r)?))).collect()
}

fn words<'a>(story: &'a [(u32, String)], start: &str) -> Vec<&'a str> {
    let words = story.iter().map(|(_, word)| &**word);
    words.filter(|word| word.starts_with(start)).collect()
}

fn sp(b: &BattleController, uid: u32) -> i64 {
    b.unit(unit(b, uid)).sp.value().raw_value()
}

fn hide(b: &mut BattleController, uids: &[u32]) {
    for &uid in uids {
        let id = unit(b, uid);
        b.add_buff(id, None, flagged("hidden", Flag::Invincible))
            .unwrap();
    }
}
