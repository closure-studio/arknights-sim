//! The animation resources of a unit: what its animators, spine records and bake record hold.
use super::*;
use crate::entity::{
    Animation, Body, Clips, Graphic, Marker, MountKind, MountTrack, Timeline, Track,
};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Three {
    fallback: bool,
    names: BTreeMap<String, [String; 3]>,
}
impl Three {
    pub(super) fn read(d: &mut dyn crate::read::Fields) -> Checked<Self> {
        let mut this = Self {
            fallback: d.truth("_enableAnimationFaceFallback")?,
            ..Default::default()
        };
        if d.truth("_enableFaceAnimNameReplace")? {
            d.each("_faceAnimNameReplaces", &mut |p| {
                let Some(name) = p.word("animName")? else {
                    return Ok(());
                };
                let names = [
                    name,
                    p.word("backAnimName")?.unwrap_or_default(),
                    p.word("downAnimName")?.unwrap_or_default(),
                ];
                for name in names.iter().filter(|n| !n.is_empty()) {
                    this.names.insert(name.clone(), names.clone());
                }
                Ok(())
            })?;
        } else {
            d.ignore(crate::read::Unused::Native, &["_faceAnimNameReplaces"]);
        }
        Ok(this)
    }
}
#[derive(Default)]
pub(super) struct Animations {
    pub(super) three: Option<Three>,
    /// What each animation key plays: the first row of `_animations` that has it.
    rows: BTreeMap<String, Row>,
    /// By animation name: those of the rows and of the bake and spine records.
    clips: BTreeMap<String, ClipData>,
    /// `_mixSettings`: the animations, one that runs and the next, between which native plays another
    /// or, for an illegal pair, after which it does not play the next (26BB964-26BB9B8). `None` is
    /// any.
    mixes: Vec<Mix>,
    pub(super) local_spine: bool,
    /// The faces whose events the bake record must hold; `None` without a record. Those of `animator` have none.
    pub(super) faces: Option<&'static [&'static str]>,
    /// By MountPointType: the point that no animation moves, of the front and then of the back.
    pub(super) fixed: [Option<[[f32; 3]; 2]>; Body::MOUNTS],
    /// The mount points that do not hang on the skeleton, as [`animator::Spine`] has them.
    pub(super) elsewhere: Vec<(MountKind, Option<Graphic>)>,
}
struct Row {
    /// The animation, and whether it runs without loop at speed 1. `None` if the row is malformed,
    /// which matters only to an ability that plays it.
    plays: Option<(String, bool)>,
    unique: bool,
    speed: f32,
    looping: bool,
}
/// The resources of one animation, judged only when an ability plays it.
#[derive(Default)]
pub(super) struct ClipData {
    invalid: Option<(&'static str, Rule)>,
    pub(super) duration: Option<f32>,
    pub(super) event: Option<f32>,
    times: Vec<Option<f32>>,
    events: BTreeMap<String, Vec<(f32, Marker)>>,
    /// The faces with events.
    faces: BTreeSet<String>,
    /// The faces that have it: each clip of a face has a hit mount point.
    shown: BTreeSet<String>,
    /// By MountPointType and face; `None` is a malformed track.
    mounts: BTreeMap<(u8, String), Option<Arc<Track>>>,
}

/// Each animation of a spine record with its duration, if that is valid.
fn clips<'a>(file: &'a Path, v: &'a Value) -> impl Iterator<Item = (&'a str, Option<f32>)> {
    let rows = v["animations"].as_array().into_iter().flatten();
    rows.filter_map(move |clip| {
        let time = plain(file, &clip[1]).bits().map(f32::from_bits);
        let time = time.ok().filter(|t| t.is_finite() && *t > 0.);
        Some((clip[0].as_str()?, time))
    })
}

/// The two pairs of one of the `_mixSettings`. A name that cannot be read stands for any.
struct Mix {
    pair: [Option<String>; 2],
    between: Option<String>,
}
fn pairs(entry: &Slot<'_, '_>) -> [Mix; 2] {
    let text = |name| Some(entry.value(name)?.as_str()?.to_owned());
    let named = entry.is("acceptAllSource", 0);
    [
        ["sourceAnimName", "targetAnimName"],
        ["illegalSourceAnimName", "illegalTargetAnimName"],
    ]
    .map(|[source, target]| Mix {
        pair: [text(source).filter(|_| named), text(target)],
        between: (source == "sourceAnimName")
            .then(|| text("mixAnimName"))
            .flatten(),
    })
}

impl ClipData {
    /// Whether only the front of an operator has it.
    pub(super) fn front(&self) -> bool {
        self.shown.iter().eq(["Front"])
    }
}

fn marker(label: &Value) -> Option<Marker> {
    Some(match label.as_str()? {
        "OnAttack" => Marker::Attack,
        "OnAttackFinished" => Marker::AttackFinished,
        "OnStart" => Marker::Start,
        "OnAbilityAnimEnd" => Marker::End,
        _ => return None,
    })
}

/// The keys that the states of a unit play.
pub(super) const STATES: [&str; 6] = ["Born", "Default", "Die", "Idle", "Move", "Stun"];

impl Animations {
    /// A unit that plays `keys` must have no pair of `_mixSettings` among them.
    pub(super) fn check_mixes<'a>(&self, f: &Faults<'_>, keys: impl Iterator<Item = &'a str>) {
        let name = |key| Some(&self.rows.get(key)?.plays.as_ref()?.0);
        let played: BTreeSet<_> = keys.filter_map(name).collect();
        let plays = |name: &Option<String>| name.as_ref().is_none_or(|n| played.contains(n));
        // 26BBA24/26BBAAC: a silent transition into another silent clip on a fixed body
        // changes neither a marker nor a mount. An illegal pair can still suppress the target.
        let silent = |key: &String| {
            self.clips
                .get(key)
                .is_some_and(|c| c.duration.is_some() && c.events.values().all(Vec::is_empty))
        };
        let mixed = self.mixes.iter().any(|mix| {
            mix.pair.iter().all(plays)
                && !(self.local_spine
                    && mix.between.as_ref().is_some_and(silent)
                    && mix.pair[1].as_ref().is_some_and(silent))
        });
        let rule = "require none between two animations that a unit which attacks plays in a run";
        f.check(!mixed, "_mixSettings", Abilities(rule));
    }
    /// Whether no clip of it has an event, nor can one be heard (`animator`).
    pub(super) fn still(&self) -> bool {
        self.faces.is_some_and(<[_]>::is_empty)
    }
    pub(super) fn has(&self, key: &str) -> bool {
        self.rows.contains_key(key)
    }
    /// The clip that the only row of `key` plays, if it is readable, and whether it does so without
    /// loop at speed 1.
    pub(super) fn plays(&self, key: &str) -> Option<(&ClipData, bool)> {
        let row = self.rows.get(key).filter(|row| row.unique)?;
        let (name, plain) = row.plays.as_ref()?;
        Some((&self.clips[name], *plain))
    }
    /// Whether one readable row answers to `key` and its clip exists without baked events.
    pub(super) fn eventless(&self, key: &str) -> bool {
        let plays = self.plays(key);
        plays.is_some_and(|(clip, _)| clip.duration.is_some() && clip.faces.is_empty())
    }
    /// An end animation must be able to play. A missing row or clip would leave the attack clip on
    /// (26B89E0), and an event would reach the listener of a cast that was cut.
    pub(super) fn check_end(&self, f: &Faults<'_>, field: &'static str, key: &str) {
        let rule = "require empty or one _animations row whose clip has no events";
        let able = key.is_empty() || self.still() || self.eventless(key);
        f.check(able, field, Abilities(rule));
    }
    /// What a new state plays instead of the attack clip must have no event, which would reach the
    /// listener of a cast that was cut:
    /// - Idle in IDLE and COMBAT (2B713A8, 2B94CA8);
    /// - Move in MOVE and at the exit, or Idle without that key (2B82258, 2B93F64-70);
    /// - Stun, without which an enemy stops (2B955AC-650) and an operator plays Die (2B74B28-54);
    /// - Die at death (2B930C4, 2B7209C).
    ///
    /// Each comes as what the mode `plays` for it.
    pub(super) fn check_replacements<'a>(
        &self,
        f: &Faults<'_>,
        operator: bool,
        plays: impl Fn(&'static str) -> &'a str,
    ) {
        if self.still() {
            return;
        }
        let optional: &[_] = if operator {
            &["Stun"]
        } else {
            &["Move", "Stun"]
        };
        let has = |key: &&&'static str| self.has(plays(key));
        let played = ["Idle", "Die"].iter().chain(optional.iter().filter(has));
        let rule = "require one _animations row whose clip has no events on a unit that attacks";
        for &key in played {
            f.check(self.eventless(plays(key)), key, Abilities(rule));
        }
        // STUN and DEAD turn an operator to the front, which happens only for such a clip.
        let rule = "require a clip that only the front of an operator has";
        for key in ["Die", "Stun"] {
            let shown = self.plays(plays(key));
            let front = shown.is_none_or(|(clip, _)| clip.front());
            f.check(!operator || self.local_spine || front, key, Abilities(rule));
        }
    }
    /// An ability without a clip waits for OnAttack while Idle runs (2B94CA8), which is `key` here and
    /// must not have it. The unit needs no such row.
    pub(super) fn check_idle(&self, f: &Faults<'_>, key: &str) {
        let idle = self.plays(key);
        let silent = idle.is_none_or(|(clip, _)| clip.faces.is_empty());
        let rule = "require no events in its clip on a unit that casts without one";
        f.check(silent, "Idle", Abilities(rule));
    }
    /// The mount point of each face, if the bake record has them all.
    pub(super) fn mounts(&self, clip: &ClipData, kind: MountKind) -> Option<Vec<Arc<Track>>> {
        let mut elsewhere = self.elsewhere.iter();
        if elsewhere.any(|(own, frame)| *own == kind && frame.is_none()) {
            return None;
        }
        let faces = self.faces?.iter();
        faces
            .map(|&face| clip.mounts.get(&(kind.0, face.to_owned()))?.clone())
            .collect()
    }

    /// Whether the record says where this mount point is while the clip plays. FOOT and GROUND are the unit.
    pub(super) fn places(&self, clip: &ClipData, kind: MountKind) -> bool {
        let fixed = self.fixed.get(usize::from(kind.0));
        [0, 7].contains(&kind.0)
            || self.mounts(clip, kind).is_some()
            || fixed.is_some_and(Option::is_some)
    }

    /// Stage admission checks consistency; a run also requires the resources it plays.
    /// A clip that passes has its event if there is a bake record.
    pub(super) fn check(&self, f: &Faults<'_>, key: &str) {
        let Some(row) = self.rows.get(key) else {
            return;
        };
        let Some((name, _)) = &row.plays else {
            let rule = Data("require animName, loop and speed as in the schema");
            f.reject(key, rule);
            return;
        };
        let clip = &self.clips[name];
        let f = &f.below(&format!("{key}."));
        if let Some((field, rule)) = clip.invalid {
            f.reject(field, rule);
        }
        let incomplete = self.faces.is_some_and(|faces| {
            let faces = if clip.front() { &["Front"] } else { faces };
            clip.faces.len() != faces.len() || !faces.iter().all(|&face| clip.faces.contains(face))
        });
        let rule = Abilities("require Default or both Front and Back OnAttack");
        f.check(!incomplete, "events", rule);
        let late = clip.event.zip(clip.duration).is_some_and(|(e, d)| e > d);
        let rule = Data("require OnAttack within the clip");
        f.check(!late, "events", rule);
    }

    pub(super) fn animator(&mut self, animator: &Slot<'_, '_>) -> Result<()> {
        let settings = animator.get("_mixSettings");
        match settings.as_ref().map(Slot::elements) {
            Ok(Ok(settings)) => self.mixes.extend(settings.flat_map(|entry| pairs(&entry))),
            _ => self.mixes.push(Mix {
                pair: [None, None],
                between: None,
            }),
        }
        for row in animator.get("_animations")?.elements()? {
            let text = |name| -> Result<String> {
                Ok(row.get(name)?.typed("string")?.string()?.to_owned())
            };
            let (name, looped, speed) = (text("animName"), row.flag("loop"), row.bits("speed"));
            // No ability can name a row whose key is malformed.
            let Ok(key) = text("animKey") else {
                continue;
            };
            let rate = speed.as_ref().map_or(0., |&x| f32::from_bits(x));
            let looping = looped.as_ref().is_ok_and(|&x| x != 0);
            let plays = || -> Result<_> {
                let (name, looped, speed) = (name?, looped?, f32::from_bits(speed?));
                let plain = looped == 0 && speed == 1.;
                // GetAnimName (26B041C).
                Ok((if name.is_empty() { key.clone() } else { name }, plain))
            };
            let plays = plays().ok();
            if let Some((name, _)) = &plays {
                self.clip_mut(name);
            }
            let known = self.rows.entry(key).and_modify(|row| row.unique = false);
            known.or_insert(Row {
                plays,
                unique: true,
                speed: rate,
                looping,
            });
        }
        Ok(())
    }

    fn face_clip(&self, name: &str, i: usize) -> &ClipData {
        let Some(row) = self.three.as_ref().and_then(|three| three.names.get(name)) else {
            return &self.clips[name];
        };
        self.clips
            .get(&row[i])
            .filter(|c| c.times.get(i).is_some_and(Option::is_some))
            .unwrap_or_else(|| self.clips.get(&row[0]).unwrap_or(&self.clips[name]))
    }
    pub(super) fn runtime(&self, skeleton: &Graphic) -> Clips {
        let mut table = Clips(BTreeMap::new(), self.three.as_ref().map(|v| v.fallback));
        for (key, row) in &self.rows {
            let Some((name, _)) = &row.plays else {
                continue;
            };
            let mut faces = [None, None, None];
            let labels = if self.three.is_some() {
                &["Front", "Back", "Down"][..]
            } else {
                self.faces.unwrap_or_default()
            };
            for (i, &face) in labels.iter().enumerate() {
                let clip = self.face_clip(name, i);
                let Some(&Some(duration)) = clip.times.get(i) else {
                    continue;
                };
                let events = clip.events.get(face).cloned().unwrap_or_default();
                faces[i] = Some(Arc::new(Timeline {
                    duration,
                    markers: events.into(),
                }));
            }
            if self.faces.is_some_and(|f| f.len() == 1) {
                faces[1] = faces[0].clone();
            }
            if faces.iter().all(Option::is_none) || row.speed <= 0. || !row.speed.is_finite() {
                continue;
            }
            let kinds = (0..Body::MOUNTS as u8).map(MountKind);
            let mounts = kinds
                .filter_map(|kind| {
                    let faces = if self.three.is_some() {
                        labels
                            .iter()
                            .enumerate()
                            .map(|(i, &face)| {
                                self.face_clip(name, i)
                                    .mounts
                                    .get(&(kind.0, face.to_owned()))?
                                    .clone()
                            })
                            .collect::<Option<Vec<_>>>()?
                    } else {
                        self.mounts(&self.clips[name], kind)?
                    };
                    let other = self.elsewhere.iter().find(|(own, _)| *own == kind);
                    let graphic = other.and_then(|(_, frame)| frame.as_ref());
                    let graphic = graphic.unwrap_or(skeleton).clone();
                    Some((kind, Arc::new(MountTrack { graphic, faces })))
                })
                .collect();
            table.0.insert(
                Arc::from(key.as_str()),
                Arc::new(Animation {
                    faces,
                    mounts,
                    speed: row.speed,
                    looping: row.looping,
                }),
            );
        }
        table
    }

    fn clip_mut(&mut self, name: &str) -> &mut ClipData {
        self.clips.entry(name.into()).or_default()
    }

    pub(super) fn spine(&mut self, face: usize, file: &Path, v: &Value) {
        if self.local_spine {
            for row in v["animations"].as_array().into_iter().flatten() {
                let Some(name) = row[0].as_str() else {
                    continue;
                };
                let clip = self.clip_mut(name);
                for event in row[2].as_array().into_iter().flatten() {
                    let Some(marker) = marker(&event[1]) else {
                        continue;
                    };
                    let time = plain(file, &event[0]).bits().map(f32::from_bits);
                    let Some(t) = time.ok().filter(|t| t.is_finite() && *t >= 0.) else {
                        clip.invalid =
                            Some(("events", Data("require finite nonnegative event times")));
                        continue;
                    };
                    let events = clip.events.entry("Default".into()).or_default();
                    if matches!(marker, Marker::Attack)
                        && (!clip.faces.insert("Default".into())
                            || t <= 0.
                            || clip.event.replace(t).is_some())
                    {
                        clip.invalid = Some((
                            "events",
                            Abilities("require one matching OnAttack per face"),
                        ));
                    }
                    events.push((t, marker));
                }
            }
        }
        let mut seen = BTreeSet::new();
        let three = self.three.is_some();
        for (name, time) in clips(file, v) {
            let clip = self.clip_mut(name);
            clip.times.resize(face + 1, None);
            clip.times[face] = time;
            if !seen.insert(name)
                || !time
                    .is_some_and(|t| clip.duration.replace(t).is_none_or(|old| three || old == t))
            {
                let rule = Data("require matching positive finite durations");
                clip.invalid.get_or_insert(("duration", rule));
            }
        }
    }

    pub(super) fn bake(&mut self, file: &Path, v: &Value) {
        let stem = file.file_stem().and_then(|n| n.to_str());
        let skin = stem.is_some_and(|s| s.ends_with("_defaultskin"));
        self.faces = Some(if skin {
            &["Front", "Back"]
        } else {
            &["Default"]
        });
        self.events(file, v);
        self.mount_points(file, v);
    }

    fn events(&mut self, file: &Path, v: &Value) {
        let three = self.three.is_some();
        for event in v["events"].as_array().into_iter().flatten() {
            let [face, name] = [0, 1].map(|i| event[i].as_str().unwrap_or_default());
            let clip = self.clip_mut(name);
            let values = clip.events.entry(face.into()).or_default();
            let times = event[2].as_array().into_iter().flatten();
            for (time, label) in times.zip(event[3].as_array().into_iter().flatten()) {
                let Some(marker) = marker(label) else {
                    continue;
                };
                if let Some(t) = plain(file, time)
                    .bits()
                    .ok()
                    .map(f32::from_bits)
                    .filter(|t| t.is_finite() && *t >= 0.)
                {
                    values.push((t, marker));
                } else {
                    clip.invalid = Some(("events", Data("require finite nonnegative event times")));
                }
            }
            values.sort_by(|x, y| x.0.total_cmp(&y.0));
            let names = event[3].as_array().filter(|names| !names.is_empty());
            if names.is_some_and(|names| names.iter().all(|name| name != "OnAttack")) {
                continue;
            }
            let t = plain(file, &event[2][0]).bits().map(f32::from_bits);
            let [face, name] = [0, 1].map(|i| event[i].as_str().unwrap_or_default());
            let clip = self.clip_mut(name);
            if !clip.faces.insert(face.into())
                || event[2].as_array().map(Vec::len) != Some(1)
                || event[3] != serde_json::json!(["OnAttack"])
                || !t.is_ok_and(|t| {
                    t.is_finite()
                        && t > 0.
                        && clip.event.replace(t).is_none_or(|old| three || old == t)
                })
            {
                let rule = Abilities("require one matching OnAttack per face");
                clip.invalid.get_or_insert(("events", rule));
            }
        }
    }

    fn mount_points(&mut self, file: &Path, v: &Value) {
        let rows = || v["mountPoints"].as_array().into_iter().flatten();
        for m in rows() {
            let Some(kind) = m[2].as_u64().filter(|&kind| kind < Body::MOUNTS as u64) else {
                continue;
            };
            let kind = kind as u8;
            let [face, name] = [0, 1].map(|i| m[i].as_str().unwrap_or_default());
            let clip = self.clip_mut(name);
            if MountKind(kind) == MountKind::HIT {
                clip.shown.insert(face.into());
            }
            let track =
                track(file, m).map(|(interval, samples)| Arc::new(Track::new(interval, samples)));
            clip.mounts.insert((kind, face.into()), track);
        }
        // Being hit must not depend on an animation: every track of a face holds the same single point.
        let still = |kind: u8, face: &str| {
            let mut points = self.clips.values().filter_map(|clip| {
                let track = clip.mounts.get(&(kind, face.to_owned()))?;
                Some(track.as_ref().and_then(|track| track.constant()))
            });
            let first = points.next()??;
            points.all(|point| point == Some(first)).then_some(first)
        };
        let fixed: [_; Body::MOUNTS] = std::array::from_fn(|kind| match self.faces {
            Some([front, back]) => still(kind as u8, front)
                .zip(still(kind as u8, back))
                .map(<[_; 2]>::from),
            Some([only]) => still(kind as u8, only).map(|point| [point; 2]),
            _ => None,
        });
        self.fixed = fixed;
    }
}

/// The step interval of a mount point and its baked positions (2706DD0-6C, 2706E70-CC): the last
/// index of the position, a flag for each axis, then x, y and z, each `frameCount` samples or, if its
/// flag is not 0, one that holds throughout.
fn track(file: &Path, m: &Value) -> Option<(i32, Vec<[f32; 3]>)> {
    let interval = i32::try_from(m[3].as_i64()?).ok().filter(|&v| v > 0)?;
    let frames = m[4].as_u64().filter(|&frames| frames > 0)? as usize;
    let read = |i: usize| {
        let value = plain(file, &m[5][i]).bits().map(f32::from_bits);
        value.ok().filter(|v| v.is_finite())
    };
    let varies = [read(1)? == 0., read(2)? == 0., read(3)? == 0.];
    let [x, y, z] = varies.map(|varies| if varies { frames } else { 1 });
    if read(0)? != (3 + x + y + z) as f32 {
        return None;
    }
    let sample = |i: usize| {
        let at = varies.map(|varies| if varies { i } else { 0 });
        let axes = [4 + at[0], 4 + x + at[1], 4 + x + y + at[2]];
        let [x, y, z] = axes.map(read);
        Some([x?, y?, z?])
    };
    let samples = (0..x.max(y).max(z)).map(sample);
    Some((interval, samples.collect::<Option<_>>()?))
}

/// Of the hit points and muzzles, only the hit points of Meteor and Toddifons have a z other than 0; no
/// record has a z that varies.
#[test]
fn a_face_alias_only_replaces_an_animation_present_on_that_skeleton() {
    let fields = serde_json::json!({"_enableAnimationFaceFallback":true,"_enableFaceAnimNameReplace":true,"_faceAnimNameReplaces":[{"animName":"Attack","backAnimName":"Fire","downAnimName":"Launch"}]});
    let three = Log::load(|log| {
        let mut fields = crate::read::Field::root(log, Path::new("test"), &fields).object()?;
        Three::read(&mut fields)
    })
    .unwrap();
    let mut data = Animations {
        three: Some(three),
        ..Default::default()
    };
    data.clip_mut("Attack").times = vec![Some(0.2), Some(0.2), None];
    data.clip_mut("Launch").times = vec![None, None, Some(0.3)];
    assert_eq!(data.face_clip("Launch", 0).times[0], Some(0.2));
    assert_eq!(data.face_clip("Attack", 1).times[1], Some(0.2));
    assert_eq!(data.face_clip("Attack", 2).times[2], Some(0.3));
}
#[test]
fn each_axis_of_a_mount_point_is_one_constant_or_a_sample_per_frame() {
    let read = |frames: u32, data: &[f32]| {
        let data: Vec<_> = data
            .iter()
            .map(|v| format!("{:08x}", v.to_bits()))
            .collect();
        let row = serde_json::json!(["Front", "Attack", 2, 1, frames, data]);
        track(Path::new("bake"), &row).map(|(_, samples)| samples)
    };
    let constant = [6., 1., 1., 1., 7., 8., 9.];
    assert_eq!(read(2, &constant), Some(vec![[7., 8., 9.]]));
    for (data, expected) in [
        (
            [7., 0., 1., 1., 1., 2., 8., 9.],
            [[1., 8., 9.], [2., 8., 9.]],
        ),
        (
            [7., 1., 0., 1., 7., 1., 2., 9.],
            [[7., 1., 9.], [7., 2., 9.]],
        ),
        (
            [7., 1., 1., 0., 7., 8., 1., 2.],
            [[7., 8., 1.], [7., 8., 2.]],
        ),
    ] {
        assert_eq!(read(2, &data), Some(expected.to_vec()));
        // The flags, the number of frames and the length must agree, and no sample be missing.
        // A rotation follows, which one frame too many would run into.
        assert_eq!(read(3, &[&data[..], &[1.; 9]].concat()), None);
        assert_eq!(read(2, &data[..7]), None);
        assert_eq!(read(0, &data), None);
    }
}
