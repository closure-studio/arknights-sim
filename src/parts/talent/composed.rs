//! ComposedRangeTalent: while it is attached, the composed ranges of the attack, of a listed skill and of the listed
//! abilities also take its own range.
use super::*;
use crate::engine::{CoroutineId, RangeOptions, RangeRef};
use crate::entity::PartPath;
use crate::parts::target::range::{is_composed, link};

#[derive(Clone, Debug)]
struct Composed {
    /// `_range`, a component of the same prefab.
    range: i64,
    of_skill: bool,
    skills: Vec<String>,
    abilities: Vec<String>,
}
#[derive(Clone, Default)]
struct Linked {
    /// m_isAttached.
    attached: bool,
    ranges: Vec<RangeRef>,
    waits: Option<CoroutineId>,
}

pub(in crate::parts) fn composed(d: &mut dyn Fields) -> Result<Class> {
    let mut range = 0;
    d.below("_range", &mut |own| {
        range = own.wide("m_PathID")?;
        Ok(())
    })?;
    Ok(Arc::new(Composed {
        range,
        of_skill: d.truth("_useSkillRangeId")?,
        skills: d.words("_attachedSkillIds")?,
        abilities: d.words("_attachedAbilityNames")?,
    }))
}

/// GetComponentsInChildren<ComposedRange> of an ability: its ranges lie on it or on the selectors of those below it.
fn below(b: &Battle, a: &AbilityRef, found: &mut Vec<RangeRef>) {
    let own = b.ability(a);
    let selected = own.selector.as_ref();
    let selected = selected.and_then(|s| b.selector(s).range.as_ref());
    for range in own.collider.iter().chain(selected) {
        if is_composed(b, range) && !found.contains(range) {
            found.push(range.clone());
        }
    }
    for (child, _) in &own.children {
        below(b, child, found);
    }
}

impl Composed {
    fn own(b: &mut Battle, id: Id, i: usize) -> &mut Linked {
        let own = &mut b.unit_mut(id).talents[i].own;
        if own.find::<Linked>().is_none() {
            own.add(Linked::default());
        }
        own.get_mut()
    }
    fn enabled(b: &Battle, id: Id, i: usize) -> bool {
        let board = &b.unit(id).talents[i].spec.data.board;
        board.truth("enable").unwrap_or(true)
    }
    /// _AttachRanges 2A79468.
    fn link(&self, b: &mut Battle, id: Id, i: usize) {
        Self::own(b, id, i).attached = true;
        // _PrepareLinkRange 2A79A38.
        let spec = &b.unit(id).talents[i].spec;
        let path = PartPath {
            id: self.range,
            ..spec.path
        };
        let options = RangeOptions {
            id: if !self.of_skill {
                spec.data.range.id.clone()
            } else if b.has_skill(id) {
                b.ability(&b.main_skill(id)).range.id.clone()
            } else {
                None
            },
            radius: -1.,
        };
        let mut ranges = b.unit(id).ranges.iter();
        let range = ranges.find(|range| b.grid_range(range).path() == path);
        let range = range.expect("loading adds it to those of its unit").clone();
        b.reset_range(&range, &options, &Blackboard::default());
        b.equip_talent(id, i, true);
        let mut found = Vec::new();
        let unit = b.unit(id);
        if let Some(attack) = unit.modes.get(unit.mode).and_then(|m| m.attack.as_ref()) {
            below(b, attack, &mut found);
        }
        if b.has_skill(id) {
            let skill = b.main_skill(id);
            // Its signal is the ID of the skill (26899B0).
            let named = b.ability(&skill).signal.as_deref().unwrap_or_default();
            if self.skills.iter().any(|key| key == named) {
                below(b, &skill, &mut found);
            }
        }
        for name in &self.abilities {
            if let Some(a) = b.named_ability(id, name) {
                below(b, &a, &mut found);
            }
        }
        for own in &found {
            link(b, own, vec![range.clone()]);
        }
        Self::own(b, id, i).ranges = found;
    }
}

impl TalentClass for Composed {
    /// 2A79338.
    fn attach(&self, b: &mut Battle, id: Id, i: usize) {
        if !Self::enabled(b, id, i) {
            b.equip_talent(id, i, true);
            return;
        }
        if b.unit(id).located {
            self.link(b, id, i);
            return;
        }
        // _AttachRangesCoroutine 2A7A534 waits once and asks no more.
        let owner = crate::engine::ObjectPtr::new(b, id);
        let host = b.talent_ability(id, i).map(|a| b.ability(&a).host);
        let class = self.clone();
        let waits = b.invoke_next_fixed_frame(host, move |b| {
            if let Some(id) = owner.lock(b) {
                class.link(b, id, i);
            }
        });
        Self::own(b, id, i).waits = Some(waits);
    }
    /// 2A79770.
    fn detach(&self, b: &mut Battle, id: Id, i: usize) {
        b.equip_talent(id, i, false);
        let own = std::mem::take(Self::own(b, id, i));
        for range in &own.ranges {
            link(b, range, Vec::new());
        }
        if let Some(waits) = own.waits {
            b.stop_battle_coroutine(waits);
        }
    }
    /// 2A792D0.
    fn attached(&self, b: &Battle, id: Id, i: usize) -> bool {
        let own = &b.unit(id).talents[i].own;
        own.find::<Linked>().is_some_and(|own| own.attached)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::projectile::{Launch, Origin};
    use crate::engine::{BlackboardValue, ObjectPtr};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::{LEVEL_INPUTS, Shipped};
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};

    /// She stands at (4, 5) of main_01-01 and looks to the left, with the level that enables her second talent.
    fn deployed(edit: impl FnOnce(&mut Run)) -> (Battle, Id) {
        let input = Input {
            squad: vec![Member {
                card: 1,
                character: "char_4182_oblvns".into(),
                phase: 1,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            }],
            operations: vec![Operation {
                stamp: 40_f32.to_bits(),
                op: 0,
                card: 1,
                tile: GridPosition { row: 4, col: 5 },
                direction: 3,
            }],
        };
        let data = GameData::open(std::path::Path::new("data")).unwrap();
        let mut run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
        edit(&mut run);
        let mut b = Battle::new(0);
        b.start_game(run.into());
        for _ in 0..1300 {
            b.on_tick(|_, _| {});
        }
        let id = b.operators().next().expect("deployed").0;
        (b, id)
    }
    fn range_of(b: &Battle, a: &AbilityRef) -> RangeRef {
        let selector = b.ability(a).selector.as_ref().unwrap();
        b.selector(selector).range.clone().unwrap()
    }

    /// 2A79338, 2A79468: the attack finds each tile in its own range and once more in that of the talent, which has
    /// the same ID, while `enable` is not zero. 2A79770 unlinks it.
    #[test]
    fn oblvns_attack_takes_the_range_of_her_second_talent() {
        for (enabled, times) in [(true, 2), (false, 1)] {
            let (mut b, id) = deployed(|run| {
                if !enabled {
                    for talent in &mut run.squad[0].talents {
                        let board = Arc::make_mut(&mut talent.data.board);
                        if board.has("enable") {
                            board.put("enable", BlackboardValue::Number(0.));
                        }
                    }
                }
            });
            let attack = b.unit(id).modes[0].attack.clone().unwrap();
            let range = range_of(&b, &attack);
            let at = b.grid(id).center();
            let own = b.grid_range(&range).tiles(&b, at).len();
            assert!(own > 1);
            assert_eq!(b.find_tiles_in_range(&range, at).len(), times * own);
            let i = (0..b.unit(id).talents.len())
                .find(|&i| b.unit(id).talents[i].own.find::<Linked>().is_some());
            assert_eq!(i.is_some(), enabled);
            if let Some(i) = i {
                let class = b.unit(id).talents[i].spec.class.clone();
                class.detach(&mut b, id, i);
                assert!(!class.attached(&b, id, i));
                assert_eq!(b.find_tiles_in_range(&range, at).len(), own);
            }
        }
    }

    /// 3141740, 3140B80: a note beyond her range goes after `delay`, which is a second: thirty truncated thirtieths are
    /// not more than that. It stays while its target lives, and coming back forgets the time.
    #[test]
    fn oblvns_note_goes_a_second_after_it_left_her_range() {
        #[derive(Clone, Copy, PartialEq)]
        enum Case {
            Leaves,
            Traces,
            Returns,
        }
        let (b, id) = deployed(|_| {});
        let shipped = Shipped::open();
        for (case, frames) in [
            (Case::Leaves, Some(31)),
            (Case::Traces, None),
            (Case::Returns, Some(31 + 20)),
        ] {
            let mut b = b.clone();
            let attack = b.unit(id).modes[0].attack.clone().unwrap();
            let data = shipped.projectile("projectile_chr_oblvns").unwrap();
            let target = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
            b.set_position(target, (0., 0.));
            let near = b.root_position(id);
            let aim = Aim::Fixed(near);
            let shot = b
                .launch(Launch {
                    data: &data,
                    from: Origin::Ability(attack),
                    start: aim,
                    target: aim,
                })
                .unwrap();
            let ptr = ObjectPtr::new(&b, shot);
            if case == Case::Traces {
                let mount = b.hit_mount(target);
                b.trace_target(shot, &mount);
            }
            let pin = |b: &mut Battle, at: [f32; 3]| {
                b.shot_mut(shot).position = at;
                b.on_tick(|_, _| {});
                ptr.lock(b).is_none()
            };
            assert!(!pin(&mut b, near));
            assert!(!pin(&mut b, near));
            let mut left = None;
            for frame in 0..90 {
                let back = case == Case::Returns && frame == 19;
                let at = if back { near } else { [30., 30., 0.] };
                if pin(&mut b, at) {
                    left = Some(frame);
                    break;
                }
            }
            assert_eq!(left, frames);
        }
    }
}
