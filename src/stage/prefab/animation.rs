//! Animation rows resolve to one timeline and set of mount tracks per face.
use super::*;
use crate::entity::{
    Animation, Body, Clips, Graphic, Marker, MountKind, MountTrack, Timeline, Track,
};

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
    rows: BTreeMap<String, Option<Row>>,
    clips: BTreeMap<String, [Face; 3]>,
    mixes: Vec<Mix>,
    pub(super) zero_mix_faces: usize,
    pub(super) local_spine: bool,
    pub(super) faces: Option<&'static [&'static str]>,
    pub(super) fixed: [Option<[[f32; 3]; 2]>; Body::MOUNTS],
    pub(super) elsewhere: Vec<(MountKind, Option<Graphic>)>,
}
struct Row {
    name: String,
    speed: f32,
    looping: bool,
}
#[derive(Default)]
struct Face {
    duration: Option<f32>,
    events: Vec<(f32, Marker)>,
    mounts: BTreeMap<MountKind, Option<Arc<Track>>>,
    invalid: Option<(&'static str, Rule)>,
}
impl Face {
    fn event(&mut self, file: &Path, time: &Value, label: &Value) {
        let marker = match label.as_str() {
            Some("OnAttack") => Marker::Attack,
            Some("OnAttackFinished") => Marker::AttackFinished,
            Some("OnStart") => Marker::Start,
            Some("OnAbilityAnimEnd") => Marker::End,
            _ => return,
        };
        let t = plain(file, time).bits().ok().map(f32::from_bits);
        if let Some(t) = t.filter(|t| t.is_finite() && *t >= 0.) {
            self.events.push((t, marker));
        } else {
            self.invalid = Some(("events", Data("require finite nonnegative event times")));
        }
    }
    fn timeline(&self, name: &str) -> Option<Arc<Timeline>> {
        Some(Arc::new(Timeline {
            name: name.into(),
            duration: self.duration?,
            markers: self.events.clone().into(),
        }))
    }
}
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

pub(super) const STATES: [&str; 6] = ["Born", "Default", "Die", "Idle", "Move", "Stun"];

impl Animations {
    /// Queue the target after a silent one-shot (26BBA48–26BBAC8). AddAnimation subtracts the
    /// Spine crossfade from the delay (93FB380), so require zero on both skeletons.
    fn transition<'a>(&self, mix: &'a Mix) -> Option<[&'a str; 3]> {
        let [Some(from), Some(to)] = &mix.pair else {
            return None;
        };
        let via = mix.between.as_deref()?;
        if self.zero_mix_faces != 2 || self.face_count() != 2 || from.is_empty() {
            return None;
        }
        for (key, intro) in [(via, true), (to.as_str(), false)] {
            let row = self.rows.get(key)?.as_ref()?;
            if key.is_empty() || row.name != key || (intro && row.looping) {
                return None;
            }
            let faces = self.clips.get(key)?;
            for face in &faces[..2] {
                let duration = face.duration?;
                if face.invalid.is_some()
                    || face.events.iter().any(|&(t, marker)| {
                        intro || row.looping || marker != Marker::Attack || t > duration
                    })
                    || face.mounts.values().any(Option::is_none)
                {
                    return None;
                }
            }
            if !intro && !row.looping {
                // A turn may skip the intro, so both faces must supply the same mounts throughout.
                let mounts = &faces[0].mounts;
                for face in [&faces[1], &self.clips[via][0], &self.clips[via][1]] {
                    if !mounts.keys().eq(face.mounts.keys()) {
                        return None;
                    }
                }
            }
        }
        Some([from, to, via])
    }
    pub(super) fn check_mixes<'a>(&self, f: &Faults<'_>, keys: impl Iterator<Item = &'a str>) {
        let name = |key| {
            let row = self.rows.get(key)?;
            if row.is_none() {
                f.reject(
                    key,
                    Data("require animName, loop and speed as in the schema"),
                );
            }
            Some(&row.as_ref()?.name)
        };
        let played: BTreeSet<_> = keys.filter_map(name).collect();
        let plays = |name: &Option<String>| name.as_ref().is_none_or(|n| played.contains(n));
        // 26BBA24/26BBAAC: silent transitions on a fixed body affect neither markers nor mounts.
        let silent = |key: &String| {
            self.clips.get(key).is_some_and(|faces| {
                faces[0].duration.is_some() && faces.iter().all(|face| face.events.is_empty())
            })
        };
        let mixed = self.mixes.iter().any(|mix| {
            mix.pair.iter().all(plays)
                && self.transition(mix).is_none()
                && !(self.local_spine
                    && mix.between.as_ref().is_some_and(silent)
                    && mix.pair[1].as_ref().is_some_and(silent))
        });
        f.check(
            !mixed,
            "_mixSettings",
            Abilities(
                "require none between two animations that a unit which attacks plays in a run",
            ),
        );
    }
    pub(super) fn still(&self) -> bool {
        self.faces.is_some_and(<[_]>::is_empty)
    }
    fn face_count(&self) -> usize {
        if self.three.is_some() {
            3
        } else {
            self.faces.map_or(0, <[_]>::len)
        }
    }
    fn named_face(&self, name: &str, i: usize) -> Option<(&str, &Face)> {
        let (raw, faces) =
            if let Some(row) = self.three.as_ref().and_then(|three| three.names.get(name)) {
                self.clips
                    .get_key_value(&row[i])
                    .filter(|(_, c)| c[i].duration.is_some())
                    .or_else(|| self.clips.get_key_value(&row[0]))
                    .or_else(|| self.clips.get_key_value(name))?
            } else {
                self.clips.get_key_value(name)?
            };
        Some((raw, &faces[i]))
    }
    fn face(&self, name: &str, i: usize) -> Option<&Face> {
        Some(self.named_face(name, i)?.1)
    }
    #[cfg(test)]
    pub(super) fn duration(&self, key: &str) -> Option<f32> {
        let row = self.rows.get(key)?.as_ref()?;
        Some(self.face(&row.name, 0)?.duration? / row.speed)
    }
    #[cfg(test)]
    pub(super) fn attack(&self, key: &str) -> Option<f32> {
        let row = self.rows.get(key)?.as_ref()?;
        self.face(&row.name, 0)?
            .events
            .iter()
            .find_map(|&(t, m)| (m == Marker::Attack).then_some(t))
    }
    pub(super) fn has_hit(&self) -> bool {
        if self.fixed[usize::from(MountKind::HIT.0)].is_some() {
            return true;
        }
        self.face_count() > 0
            && (0..self.face_count()).all(|i| {
                let mut tracks = self
                    .clips
                    .values()
                    .filter_map(|faces| faces[i].mounts.get(&MountKind::HIT))
                    .peekable();
                tracks.peek().is_some() && tracks.all(Option::is_some)
            })
    }
    pub(super) fn check(&self, f: &Faults<'_>, key: &str, mounts: &[MountKind]) {
        let Some(row) = self.rows.get(key) else {
            f.reject(
                &format!("{key}.duration"),
                Data("require this clip in the skeleton"),
            );
            return;
        };
        let Some(row) = row else { return };
        let f = &f.below(&format!("{key}."));
        let mut found = false;
        for i in 0..self.face_count() {
            let Some(face) = self.face(&row.name, i) else {
                continue;
            };
            if let Some((field, rule)) = face.invalid {
                f.reject(field, rule);
            }
            let Some(duration) = face.duration else {
                continue;
            };
            found = true;
            f.check(
                face.events.iter().all(|(t, _)| *t <= duration),
                "events",
                Data("require OnAttack within the clip"),
            );
            for kind in mounts {
                let fixed = self
                    .fixed
                    .get(usize::from(kind.0))
                    .is_some_and(Option::is_some);
                let present = face.mounts.get(kind).map_or(fixed, Option::is_some);
                f.check(
                    [0, 7].contains(&kind.0) || present,
                    "mountPoints",
                    Data("require the mount point of its projectile per face in the bake record"),
                );
            }
        }
        f.check(found, "duration", Data("require this clip in the skeleton"));
    }
    pub(super) fn animator(&mut self, animator: &Slot<'_, '_>) -> Result<()> {
        match animator.get("_mixSettings").as_ref().map(Slot::elements) {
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
            let Ok(key) = text("animKey") else { continue };
            let name = text("animName");
            let looping = row.flag("loop");
            let speed = row.bits("speed");
            let read = || {
                let name = name.ok()?;
                let speed = f32::from_bits(speed.ok()?);
                // GetAnimName 26B041C uses the key for an empty name.
                (speed > 0. && speed.is_finite()).then_some(Row {
                    name: if name.is_empty() { key.clone() } else { name },
                    speed,
                    looping: looping.ok()? != 0,
                })
            };
            let row = read();
            self.rows.entry(key).or_insert(row);
        }
        Ok(())
    }
    pub(super) fn runtime(&self, skeleton: &Graphic) -> Clips {
        let mut table = Clips(
            BTreeMap::new(),
            self.three
                .as_ref()
                .map_or_else(Default::default, |v| crate::entity::Faces::Three {
                    fallback: v.fallback,
                }),
            self.mixes
                .iter()
                .filter_map(|m| self.transition(m))
                .map(|pair| pair.map(str::to_owned))
                .collect(),
        );
        for (key, row) in &self.rows {
            let Some(row) = row else { continue };
            let count = self.face_count();
            let mut faces = std::array::from_fn(|i| {
                let (name, face) = self.named_face(&row.name, i)?;
                face.timeline(name)
            });
            if count == 1 {
                faces[1] = faces[0].clone();
            }
            if faces.iter().all(Option::is_none) {
                continue;
            }
            let mounts = (0..Body::MOUNTS as u8)
                .map(MountKind)
                .filter_map(|kind| {
                    let other = self.elsewhere.iter().find(|(own, _)| *own == kind);
                    let graphic = match other {
                        Some((_, frame)) => frame.as_ref()?,
                        None => skeleton,
                    };
                    // 270501C–27050B8: resolve the mount on the playing face, not across skeletons.
                    let mut tracks = std::array::from_fn(|i| {
                        if i >= count || faces[i].is_none() {
                            return None;
                        }
                        self.face(&row.name, i)?.mounts.get(&kind)?.clone()
                    });
                    if count == 1 {
                        tracks[1] = tracks[0].clone();
                    }
                    if tracks.iter().all(Option::is_none) {
                        return None;
                    }
                    Some((
                        kind,
                        Arc::new(MountTrack {
                            graphic: graphic.clone(),
                            faces: tracks,
                        }),
                    ))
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
    pub(super) fn spine(&mut self, face: usize, file: &Path, v: &Value) {
        for row in v["animations"].as_array().into_iter().flatten() {
            let Some(name) = row[0].as_str() else {
                continue;
            };
            let Some(clip) = self.clips.entry(name.into()).or_default().get_mut(face) else {
                continue;
            };
            let time = plain(file, &row[1]).bits().ok().map(f32::from_bits);
            let time = time.filter(|t| t.is_finite() && *t > 0.);
            if clip.duration.is_some() || time.is_none() {
                clip.invalid = Some((
                    "duration",
                    Data("require a single positive finite duration per face"),
                ));
            }
            clip.duration = time;
            if self.local_spine {
                for event in row[2].as_array().into_iter().flatten() {
                    clip.event(file, &event[0], &event[1]);
                }
                clip.events.sort_by(|x, y| x.0.total_cmp(&y.0));
            }
        }
    }
    pub(super) fn bake(&mut self, file: &Path, v: &Value) {
        let stem = file.file_stem().and_then(|n| n.to_str());
        // ThreeFaceAnimator.GetFaceKey 26C3AF0 delegates Front and Back to 26A53A4.
        let three = v["faces"]
            .as_array()
            .is_some_and(|faces| faces.iter().any(|face| face["face"] == "Down"));
        let skin = three || stem.is_some_and(|s| s.ends_with("_defaultskin"));
        self.faces = Some(if three {
            &["Front", "Back", "Down"]
        } else if skin {
            &["Front", "Back"]
        } else {
            &["Default"]
        });
        let index = |v: &Value| match v.as_str()? {
            "Default" if !skin => Some(0),
            "Front" if skin => Some(0),
            "Back" => Some(1),
            "Down" => Some(2),
            _ => None,
        };
        let mut tracks = BTreeSet::new();
        for row in v["events"].as_array().into_iter().flatten() {
            let (Some(i), Some(name)) = (index(&row[0]), row[1].as_str()) else {
                continue;
            };
            let clip = &mut self.clips.entry(name.into()).or_default()[i];
            if !tracks.insert((i, name)) {
                clip.invalid = Some(("events", Data("require one event track per face and clip")));
            }
            let times = row[2].as_array().into_iter().flatten();
            if row[2].as_array().map_or(0, Vec::len) != row[3].as_array().map_or(0, Vec::len) {
                clip.invalid = Some(("events", Data("require a label for each time")));
            }
            for (time, label) in times.zip(row[3].as_array().into_iter().flatten()) {
                clip.event(file, time, label);
            }
            clip.events.sort_by(|x, y| x.0.total_cmp(&y.0));
        }
        for row in v["mountPoints"].as_array().into_iter().flatten() {
            let (Some(i), Some(name)) = (index(&row[0]), row[1].as_str()) else {
                continue;
            };
            let Some(kind) = row[2].as_u64().filter(|&kind| kind < Body::MOUNTS as u64) else {
                continue;
            };
            let track =
                track(file, row).map(|(interval, samples)| Arc::new(Track::new(interval, samples)));
            self.clips.entry(name.into()).or_default()[i]
                .mounts
                .insert(MountKind(kind as u8), track);
        }
        // Unit.GetMountPoint 2BC8BC4: only a point shared by all tracks is independent of playback.
        let still = |kind, i: usize| {
            let mut points = self.clips.values().filter_map(|faces| {
                let track = faces[i].mounts.get(&kind)?;
                Some(track.as_ref().and_then(|track| track.constant()))
            });
            let first = points.next()??;
            points.all(|point| point == Some(first)).then_some(first)
        };
        self.fixed = std::array::from_fn(|kind| {
            let kind = MountKind(kind as u8);
            let front = still(kind, 0)?;
            if three && still(kind, 2)? != front {
                return None;
            }
            Some([front, if skin { still(kind, 1)? } else { front }])
        });
    }
}

// 2706DD0: each axis is constant or has one sample per frame.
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

#[test]
fn mode_transition_requires_two_complete_faces_and_a_silent_intro() {
    let pair = Mix {
        pair: [Some("Idle".into()), Some("Attack".into())],
        between: Some("Begin".into()),
    };
    let mut data = Animations {
        faces: Some(&["Front", "Back"]),
        zero_mix_faces: 2,
        ..Default::default()
    };
    for key in ["Begin", "Attack"] {
        data.rows.insert(
            key.into(),
            Some(Row {
                name: key.into(),
                speed: 1.,
                looping: false,
            }),
        );
        let faces = data.clips.entry(key.into()).or_default();
        for face in &mut faces[..2] {
            face.duration = Some(1.);
        }
    }
    let admitted = |data: &Animations| data.transition(&pair).is_some();
    let faces = data.clips.get_mut("Attack").unwrap();
    faces[0].events.push((0., Marker::Attack));
    faces[1].events.push((0.5, Marker::Attack));
    assert!(admitted(&data));
    data.zero_mix_faces = 1;
    assert!(!admitted(&data));
    data.zero_mix_faces = 2;
    let set_loop = |data: &mut Animations, key: &str, value| {
        data.rows.get_mut(key).unwrap().as_mut().unwrap().looping = value;
    };
    for key in ["Attack", "Begin"] {
        set_loop(&mut data, key, true);
        assert!(!admitted(&data));
        set_loop(&mut data, key, false);
    }
    data.clips.get_mut("Attack").unwrap()[1].duration = None;
    assert!(!admitted(&data));
    data.clips.get_mut("Attack").unwrap()[1].duration = Some(1.);
    for (key, time, marker) in [
        ("Begin", 0., Marker::Attack),
        ("Attack", 0.5, Marker::End),
        ("Attack", 1.1, Marker::Attack),
    ] {
        data.clips.get_mut(key).unwrap()[1]
            .events
            .push((time, marker));
        assert!(!admitted(&data));
        data.clips.get_mut(key).unwrap()[1].events.pop();
    }
    assert!(admitted(&data));
    let track = Arc::new(Track::new(1, vec![[0.; 3]]));
    let attack = data.clips.get_mut("Attack").unwrap();
    attack[0].mounts.insert(MountKind::HIT, Some(track.clone()));
    assert!(!admitted(&data));
    data.clips.get_mut("Attack").unwrap()[1]
        .mounts
        .insert(MountKind::HIT, None);
    assert!(!admitted(&data));
    data.clips.get_mut("Attack").unwrap()[1]
        .mounts
        .insert(MountKind::HIT, Some(track.clone()));
    assert!(!admitted(&data)); // The intro cannot supply the target's moving mount.
    for face in &mut data.clips.get_mut("Begin").unwrap()[..2] {
        face.mounts.insert(MountKind::HIT, Some(track.clone()));
    }
    assert!(admitted(&data));
}

#[test]
fn a_face_alias_only_replaces_an_animation_present_on_that_skeleton() {
    let mut data = Animations::default();
    let names = ["Attack", "Fire", "Launch"].map(str::to_owned);
    let mut three = Three::default();
    for key in &names {
        three.names.insert(key.clone(), names.clone());
    }
    data.three = Some(three);
    let attack = data.clips.entry("Attack".into()).or_default();
    attack[0].duration = Some(0.2);
    attack[1].duration = Some(0.4);
    data.clips.entry("Launch".into()).or_default()[2].duration = Some(0.3);
    assert_eq!(data.face("Launch", 0).unwrap().duration, Some(0.2));
    assert_eq!(data.face("Attack", 1).unwrap().duration, Some(0.4));
    assert_eq!(data.face("Attack", 2).unwrap().duration, Some(0.3));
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
        assert_eq!(read(3, &[&data[..], &[1.; 9]].concat()), None);
        assert_eq!(read(2, &data[..7]), None);
        assert_eq!(read(0, &data), None);
    }
}
