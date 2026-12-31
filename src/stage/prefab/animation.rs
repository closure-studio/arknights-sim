//! Animation rows resolve to one timeline and set of mount tracks per face.
use super::*;
use crate::engine::Fp;
use crate::entity::{
    Animation, Body, Clips, Graphic, Marker, MountKind, MountTrack, Refusal, SpineMix, Timeline,
    Track,
};

pub(super) fn mixes(
    field: Field<'_>,
    resource: &str,
    records: &mut BTreeMap<Arc<str>, Record>,
) -> Checked<()> {
    fn duration(f: Field<'_>) -> Checked<f32> {
        let d = f32::from_bits(f.bits()?);
        f.require(
            d >= 0. && d < i32::MAX as f32 && Fp::from_float(d).as_float() == d,
            Data("require a finite nonnegative mix duration representable in FP"),
        )?;
        Ok(d)
    }
    let mut root = field.object()?;
    let version = root.get("resource")?;
    version.require(
        version.string()? == resource,
        Data("require the manifest resource"),
    )?;
    let mut absent = BTreeSet::new();
    for bundle in root.get("unavailable")?.indexed()? {
        let name = bundle.string()?;
        if !absent.insert(name) || !records.values().any(|r| r.bundle.as_deref() == Some(name)) {
            return Err(bundle.shape("a unique unavailable spine bundle"));
        }
    }
    let rows = root.get("spines")?;
    for row in rows.indexed()? {
        let mut row = row.object()?;
        let key = row.get("key")?;
        let Some(record) = records.get_mut(key.string()?) else {
            return Err(key.shape("a spine key in the manifest"));
        };
        if record.mix.is_some() || record.bundle.as_deref().is_none_or(|b| absent.contains(b)) {
            return Err(key.shape("a unique available skeleton"));
        }
        let digest = row.get("fnv1a64")?;
        if digest.string()? != record.digest.as_ref() {
            return Err(digest.shape("the digest of this skeleton in the manifest"));
        }
        let mut mix = SpineMix {
            default: duration(row.get("defaultMix")?)?,
            ..Default::default()
        };
        for pair in row.get("mixes")?.indexed()? {
            let mut pair = pair.object()?;
            let from = pair.string("from")?;
            let to = pair.string("to")?;
            let d = duration(pair.get("duration")?)?;
            let targets = mix.pairs.entry(from.to_owned()).or_default();
            if from.is_empty() || to.is_empty() || targets.insert(to.to_owned(), d).is_some() {
                return Err(pair.reject("to", Data("require a unique nonempty animation pair")));
            }
            pair.close();
        }
        if record.zero_mix
            && (mix.default != 0.
                || mix
                    .pairs
                    .values()
                    .flat_map(|p| p.values())
                    .any(|&v| v != 0.))
        {
            return Err(key.shape("no nonzero duration in a zeroMixBundles skeleton"));
        }
        row.close();
        record.mix = Some(Arc::new(mix));
    }
    if records
        .values()
        .any(|r| r.mix.is_none() && r.bundle.as_deref().is_none_or(|b| !absent.contains(b)))
    {
        return Err(rows.shape("one row per available skeleton"));
    }
    root.close();
    Ok(())
}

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
    pub(super) mesh: Option<Arc<crate::entity::Mesh>>,
    pub(super) skins: Option<Arc<crate::entity::SpineSkins>>,
    pub(super) three: Option<Three>,
    rows: BTreeMap<String, Option<Row>>,
    read_keys: bool,
    clips: BTreeMap<String, [Face; 3]>,
    skip_zero_frame: BTreeMap<Arc<str>, bool>,
    mixes: Vec<Mix>,
    mix_file: PathBuf,
    pub(super) zero_mix_faces: usize,
    pub(super) spine_mix: [Option<Arc<SpineMix>>; 3],
    loaded_spines: [bool; 3],
    pub(super) local_spine: bool,
    uniform_bake: bool,
    pub(super) faces: Option<usize>,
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
    down: Option<(i64, bool, Refusal)>,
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
        down: None,
        between: (source == "sourceAnimName")
            .then(|| text("mixAnimName"))
            .flatten(),
    })
}

pub(super) const STATES: [&str; 6] = ["Born", "Default", "Die", "Idle", "Move", "Stun"];

impl Animations {
    /// Check the unfiltered records too: Face::event deliberately drops audio and other markers.
    pub(super) fn down_mixes(
        &mut self,
        file: &Path,
        attacks: &BTreeMap<String, (i64, String, bool, Vec<MountKind>)>,
        spines: [&Value; 2],
        bake: &Value,
    ) {
        let sides = ["Front", "Back"];
        let Some([front, back]) = self.fixed[usize::from(MountKind::HIT.0)] else {
            return;
        };
        if front != back
            || self.skip_zero_frame.len() != 2
            || !sides
                .iter()
                .all(|&side| self.skip_zero_frame.get(side) == Some(&false))
        {
            return;
        }
        let admit = |mix: &Mix| {
            let [Some(from), Some(to)] = &mix.pair else {
                return None;
            };
            let via = mix.between.as_deref()?;
            let (path, base, targeted, shots) = attacks.get(to)?;
            let [target, absent, _] = self.clips.get(to)?;
            let [(time, Marker::Attack)] = target.events.as_slice() else {
                return None;
            };
            let duration = target.duration?;
            if from.is_empty()
                || via.is_empty()
                || base.is_empty()
                || base == via
                || *time > duration
                || !target.mounts.contains_key(&MountKind::HIT)
                || shots.iter().any(|k| !target.mounts.contains_key(k))
                || absent.duration.is_some()
                || absent.invalid.is_some()
                || !absent.events.is_empty()
                || !absent.mounts.is_empty()
                || spines[1]["animations"]
                    .as_array()?
                    .iter()
                    .any(|r| r[0] == *to)
            {
                return None;
            }
            let events = bake["events"].as_array()?;
            let mounts = bake["mountPoints"].as_array()?;
            if events
                .iter()
                .chain(mounts)
                .any(|r| r[0] == "Back" && r[1] == *to)
            {
                return None;
            }
            let intro = self.clips.get(via)?[0].duration?;
            // 306C320–306C5BC times the default key, not the directional one.
            for (key, i) in [(via, 0), (via, 1), (base.as_str(), 0), (base, 1), (to, 0)] {
                let row = self.rows.get(key)?.as_ref()?;
                let face = &self.clips.get(key)?[i];
                let raw = spines[i]["animations"]
                    .as_array()?
                    .iter()
                    .find(|r| r[0] == key)?;
                let labels = raw[2].as_array()?;
                let matches = |r: &&Value| r[0] == sides[i] && r[1] == key;
                let mut baked = events.iter().filter(matches);
                if row.name != key
                    || row.looping
                    || row.speed != 1.
                    || face.invalid.is_some()
                    || face.duration? == 0.
                    || !target.mounts.keys().eq(face.mounts.keys())
                    || face.mounts.values().any(Option::is_none)
                    || mounts.iter().filter(matches).count() != face.mounts.len()
                {
                    return None;
                }
                if key == via {
                    if face.duration? != intro || !labels.is_empty() || baked.next().is_some() {
                        return None;
                    }
                } else {
                    let [event] = labels.as_slice() else {
                        return None;
                    };
                    let track = baked.next()?;
                    if face.duration? != duration
                        || face.events != target.events
                        || event[1] != "OnAttack"
                        || track[2].as_array()?.len() != 1
                        || event[0] != track[2][0]
                        || baked.next().is_some()
                    {
                        return None;
                    }
                }
            }
            let edge = format!("_mixSettings {from} -> {via} -> {to}");
            let rule = Abilities(
                "require a verified down attack on the front, without a back turn or a second mix at handoff",
            );
            let error = Log::load::<()>(|log| Err(log.refuse(file, edge, rule))).err()?;
            Some((*path, *targeted, Refusal(Arc::new(error))))
        };
        for mix in &mut self.mixes {
            mix.down = admit(mix);
        }
    }

    /// 26BBA48–26BBAC8: queue a target after a one-shot. 93FB388 subtracts
    /// the pair's Spine crossfade from the delay, not necessarily the bundle default.
    fn transition<'a>(&self, mix: &'a Mix) -> Option<[&'a str; 3]> {
        let [Some(from), Some(to)] = &mix.pair else {
            return None;
        };
        let via = mix.between.as_deref()?;
        let count = self.face_count();
        // 26C3EF4, 26C4748: without a fallback or names of its own, a third face plays as the other two do.
        let third = self
            .three
            .as_ref()
            .is_some_and(|t| !t.fallback && t.names.is_empty());
        if !(1..=2).contains(&count) && !third || from.is_empty() || via.is_empty() || to.is_empty()
        {
            return None;
        }
        if mix.down.is_some() && self.zero_mix_faces == 2 {
            return Some([from, to, via]);
        }
        let absent = |face: &Face| {
            face.duration.is_none()
                && face.invalid.is_none()
                && face.events.is_empty()
                && face.mounts.is_empty()
        };
        let Some(intro) = self.clips.get(via) else {
            // 93FAE74 / 26B8E58: a raw intro absent from every exported skeleton throws before
            // mutating the track. A missing export is not proof that the clip is absent.
            return self.loaded_spines[..count]
                .iter()
                .all(|&loaded| loaded)
                .then_some([from, to, via]);
        };
        if intro[..count].iter().all(absent) {
            return self.loaded_spines[..count]
                .iter()
                .all(|&loaded| loaded)
                .then_some([from, to, via]);
        }
        let target = self.clips.get(to)?;
        // 26A62DC forces a front-only target forward. A front-only source also proves
        // which skeleton supplied AnimationName. Never infer that from the spelling.
        let front = count == 2
            && absent(&intro[1])
            && (absent(&target[1]) || absent(&self.clips.get(from)?[1]));
        let faces = if front { 1 } else { count };
        if self.zero_mix_faces != count {
            for (face, mix) in intro[..faces].iter().zip(&self.spine_mix) {
                let mix = mix.as_ref()?;
                let length = face.duration?;
                let delay = length - mix.duration(via, to);
                // The entry can start from an earlier applied track (93FAEB4). Do not
                // admit overlapping fades: handoff never initializes a second source.
                if delay < 0.
                    || delay == 0. && length != 0.
                    || mix.default > delay
                    || mix
                        .pairs
                        .values()
                        .any(|r| r.get(via).is_some_and(|&duration| duration > delay))
                {
                    return None;
                }
            }
        }
        let mut rows = self.rows.values().flatten().filter(|r| r.name == *to);
        // 26BBAAC: validate against the stricter looping case when keys share one target.
        let first = rows.next()?.looping;
        let mixed = rows.any(|r| r.looping != first);
        let looping = first || mixed;
        if self
            .rows
            .get(via)
            .is_some_and(|r| r.as_ref().is_none_or(|r| r.looping))
        {
            return None;
        }
        // 27044BC–4508 checks only OnAttack on the baked one-shot, including its last tick.
        let valid = |face: &Face, silent: bool| {
            face.invalid.is_none()
                && face.mounts.values().all(Option::is_some)
                && face.duration.is_some_and(|duration| {
                    face.events
                        .iter()
                        .all(|&(t, marker)| !silent && marker == Marker::Attack && t <= duration)
                })
        };
        for face in &intro[..faces] {
            // 93FB29C-93FB2A4, 27057E4: a zero-length intro just started queues its target without a delay, and
            // 27045F4 hands over in the first update.
            let pose = face.duration? == 0.;
            if !valid(face, pose || self.local_spine) || pose && (count != 1 || self.local_spine) {
                return None;
            }
        }
        let targets = if front && absent(&target[1]) {
            1
        } else {
            count
        };
        let opens = self.opens(to);
        for face in &target[..targets] {
            // 93FB29C/368: the previous clip times the handoff, not the queued pose. 2704100 leaves the clock of
            // a zero-length loop alone.
            if !valid(face, looping && !opens)
                || (face.duration? == 0. && (count != 1 || !face.events.is_empty()))
            {
                return None;
            }
        }
        // A turn may skip the intro. A guarded front must still have every mount of the target's front.
        let shown = if front { 1 } else { targets };
        let keys = |face: &Face| face.mounts.keys().copied().collect::<Vec<_>>();
        let differ = if third {
            // 26C41C0-4220: a turn shows another skeleton, whose mounts differ in every clip.
            intro.iter().zip(target).any(|(a, b)| keys(a) != keys(b))
        } else {
            (!looping || mixed || front || count == 1)
                && intro[..faces]
                    .iter()
                    .chain(&target[..shown])
                    .any(|f| keys(f) != keys(&target[0]))
        };
        if differ {
            return None;
        }
        Some([from, to, via])
    }
    /// 27054A8: a queued clip starts with no marker passed, so that one at zero goes off in its first update
    /// (27044BC), and a loop clears it at each turn (2704168). A turn of the unit finds the same marker.
    fn opens(&self, name: &str) -> bool {
        let count = self.face_count();
        self.clips.get(name).is_some_and(|faces| {
            faces[..count]
                .iter()
                .all(|face| face.events == [(0., Marker::Attack)])
        })
    }
    // 26BBA48–AC8, 93FB388: a silent handoff between identical fixed poses needs no
    // guessed delay. Neither intermediate name may itself select a following mix.
    fn fixed_mix(&self, mix: &Mix) -> bool {
        let ([Some(from), Some(to)], Some(via)) = (&mix.pair, &mix.between) else {
            return false;
        };
        self.uniform_bake
            && [from, via, to].iter().all(|key| {
                self.clips.get(*key).is_some_and(|faces| {
                    let f = &faces[0];
                    f.duration.is_some_and(|t| t > 0.)
                        && f.invalid.is_none()
                        && !f.mounts.is_empty()
                        && f.mounts.values().all(Option::is_some)
                })
            })
            && self.clips[via][0].events.is_empty()
            && self.clips[to][0].events.is_empty()
            && self
                .mixes
                .iter()
                .all(|next| next.pair[0].as_ref().is_some_and(|s| s != via && s != to))
    }

    #[cfg(test)]
    fn check_mixes<'a>(&self, f: &Faults<'_>, keys: impl Iterator<Item = &'a str>) {
        self.check_timed_mixes(f, keys, &BTreeSet::new());
    }
    /// `timed` are the keys that an ability waits for: how it times a queued loop is not verified.
    pub(super) fn check_timed_mixes<'a>(
        &self,
        f: &Faults<'_>,
        keys: impl Iterator<Item = &'a str>,
        timed: &BTreeSet<&str>,
    ) {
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
        let loops = |key: &str| {
            let row = self.rows.get(key)?.as_ref()?;
            (row.looping && self.opens(&row.name)).then_some(&row.name)
        };
        let timed: BTreeSet<_> = timed.iter().filter_map(|key| loops(key)).collect();
        // 26BBA24/26BBAAC: silent transitions on a fixed body affect neither markers nor mounts.
        let silent = |key: &String| {
            self.clips.get(key).is_some_and(|faces| {
                faces[0].duration.is_some() && faces.iter().all(|face| face.events.is_empty())
            })
        };
        let mixed = self.mixes.iter().any(|mix| {
            mix.pair.iter().all(plays)
                && (self.transition(mix).is_none()
                    || mix.pair[1].as_ref().is_some_and(|to| timed.contains(to)))
                && !self.fixed_mix(mix)
                && !(self.local_spine
                    && mix.between.as_ref().is_some_and(silent)
                    && mix.pair[1].as_ref().is_some_and(silent))
        });
        f.check(
            !mixed,
            "_mixSettings",
            Abilities(
                "require none between two playable clips unless faces, mounts and nonoverlapping Spine delays are verified, with only in-range OnAttack events on baked intros and non-looping targets",
            ),
        );
    }
    pub(super) fn still(&self) -> bool {
        self.faces == Some(0)
    }
    fn face_count(&self) -> usize {
        if self.three.is_some() {
            3
        } else {
            self.faces.unwrap_or(0)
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
    pub(super) fn check_timing(
        &self,
        f: &Faults<'_>,
        key: &str,
        mounts: &[MountKind],
        required: bool,
        allow_pose: bool,
    ) {
        // 26B26D8 / 26B9040 / 26B89E0: an absent Spine key has zero time and leaves the track alone.
        if required || !self.read_keys || self.mesh.is_some() || self.rows.contains_key(key) {
            self.check_clip(f, key, mounts, allow_pose);
        }
    }
    pub(super) fn check(&self, f: &Faults<'_>, key: &str, mounts: &[MountKind]) {
        self.check_clip(f, key, mounts, false);
    }
    fn check_clip(&self, f: &Faults<'_>, key: &str, mounts: &[MountKind], allow_pose: bool) {
        if let Some(mesh) = &self.mesh {
            f.check(
                mesh.timing(key).is_some(),
                &format!("{key}.duration"),
                Data("require the legacy clip for timing"),
            );
            return;
        }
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
            // 26B250C/2510, 26B8C7C: a silent fixed pose plays and returns zero time.
            let pose = allow_pose
                && self.face_count() == 1
                && !row.looping
                && face.events.is_empty()
                && !face.mounts.is_empty()
                && face
                    .mounts
                    .values()
                    .all(|track| track.as_ref().and_then(|t| t.constant()).is_some());
            f.check(
                duration > 0. || pose,
                "duration",
                Data("require a single positive finite duration per face"),
            );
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
                down: None,
            }),
        }
        if !self.mixes.is_empty() {
            self.mix_file = animator.field.file.into();
        }
        self.rows(animator, "_animations")
    }
    // 26B05F4: use the active skeleton's own key table.
    pub(super) fn rows(&mut self, animator: &Slot<'_, '_>, field: &'static str) -> Result<()> {
        for row in animator.get(field)?.elements()? {
            let text = |name| -> Result<String> {
                Ok(row.get(name)?.typed("string")?.string()?.to_owned())
            };
            let key = text("animKey")?;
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
        self.read_keys = true;
        Ok(())
    }
    /// 26B0268: a row whose animation the loaded skeleton lacks is not valid, and counts as an absent key from then
    /// on (26B05FC, 26B1BB4, 26B89E8).
    pub(super) fn drop_invalid(&mut self) {
        let mut rows = std::mem::take(&mut self.rows);
        rows.retain(|_, row| {
            let faces = |row: &Row| {
                let mut faces = (0..self.face_count()).filter_map(|i| self.face(&row.name, i));
                faces.any(|face| face.duration.is_some())
            };
            row.as_ref().is_none_or(faces)
        });
        self.rows = rows;
    }
    pub(super) fn runtime(&self, skeleton: &Graphic) -> Clips {
        let build = |name: &str, speed: f32, looping: bool| {
            let count = self.face_count();
            let mut faces = std::array::from_fn(|i| {
                let (name, face) = self.named_face(name, i)?;
                face.timeline(name)
            });
            if count == 1 {
                faces[1] = faces[0].clone();
            }
            if faces.iter().all(Option::is_none) {
                return None;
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
                        self.face(name, i)?.mounts.get(&kind)?.clone()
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
            Some(Arc::new(Animation {
                faces,
                mounts,
                speed,
                looping,
            }))
        };
        let rows = self
            .rows
            .iter()
            .filter_map(|(key, row)| {
                let row = row.as_ref()?;
                Some((
                    Arc::from(key.as_str()),
                    build(&row.name, row.speed, row.looping)?,
                ))
            })
            .collect();
        let transitions = self
            .mixes
            .iter()
            .filter_map(|m| {
                let [from, to, via] = self.transition(m)?;
                let intro = build(via, 1., false);
                let front = if let Some((_, _, cause)) = &m.down {
                    Some(cause.clone())
                } else if intro.as_ref().is_some_and(|intro| intro.faces[1].is_none()) {
                    let edge = format!("_mixSettings {from} -> {via} -> {to}");
                    let rule =
                        Abilities("require the front while the transition lacks a back track");
                    let error = Log::load::<()>(|log| Err(log.refuse(&self.mix_file, edge, rule)))
                        .unwrap_err();
                    Some(Refusal(Arc::new(error)))
                } else {
                    None
                };
                Some(crate::entity::Transition {
                    from: from.into(),
                    to: to.into(),
                    intro,
                    front,
                    attack: m
                        .down
                        .as_ref()
                        .map(|(path, targeted, _)| (*path, *targeted)),
                })
            })
            .collect();
        let mut table = Clips(
            rows,
            self.three
                .as_ref()
                .map_or_else(Default::default, |v| crate::entity::Faces::Three {
                    fallback: v.fallback,
                }),
            transitions,
            self.skip_zero_frame.clone(),
            self.spine_mix.clone(),
            None,
            self.skins.clone(),
        );
        if self.face_count() == 1 {
            table.4[1] = table.4[0].clone();
        }
        table
    }
    pub(super) fn spine(&mut self, face: usize, file: &Path, v: &Value) {
        if v["animations"].is_array() {
            if let Some(loaded) = self.loaded_spines.get_mut(face) {
                *loaded = true;
            }
        }
        for row in v["animations"].as_array().into_iter().flatten() {
            let Some(name) = row[0].as_str() else {
                continue;
            };
            let Some(clip) = self.clips.entry(name.into()).or_default().get_mut(face) else {
                continue;
            };
            let time = plain(file, &row[1]).bits().ok().map(f32::from_bits);
            let time = time.filter(|t| t.is_finite() && *t >= 0.);
            if clip.duration.is_some() || time.is_none() {
                clip.invalid = Some((
                    "duration",
                    Data("require a single finite nonnegative duration per face"),
                ));
            }
            // 26B24FC–2510: FindAnimation makes even a zero-length pose playable, not a timer.
            clip.duration = time;
            if self.local_spine {
                for event in row[2].as_array().into_iter().flatten() {
                    clip.event(file, &event[0], &event[1]);
                }
                clip.events.sort_by(|x, y| x.0.total_cmp(&y.0));
            }
        }
    }
    pub(super) fn bake(&mut self, record: Field<'_>) -> Checked<()> {
        self.bake_selected(record, None)
    }
    pub(super) fn bake_selected(
        &mut self,
        record: Field<'_>,
        multi: Option<(usize, usize)>,
    ) -> Checked<()> {
        let (file, v) = (record.file, record.value);
        for row in record.clone().object()?.get("faces")?.indexed()? {
            let mut face = row.object()?;
            let key = face.get("face")?;
            let skip = face.bool("skipZeroFrameUpdate")?;
            let previous = self.skip_zero_frame.insert(key.string()?.into(), skip);
            if previous.is_some() {
                return Err(key.reject(Data("require a unique bake face")));
            }
        }
        // GetFaceKey of the SingleSpineAnimator 26B3DC4, the CharacterAnimator 26A53A4 and the ThreeFaceAnimator
        // 26C3AF0.
        const FACES: [&[&str]; 3] = [&["Default"], &["Front", "Back"], &["Front", "Back", "Down"]];
        let known = |own: &&&[&str]| {
            own.len() == self.skip_zero_frame.len()
                && own
                    .iter()
                    .all(|key| self.skip_zero_frame.contains_key(*key))
        };
        // MultiSpineAnimator.GetFaceKey 26ADEA0/26AF1F0: decimal index, not transform order.
        let selected;
        let single;
        let faces = if let Some((index, count)) = multi {
            if index >= count
                || count != self.skip_zero_frame.len()
                || !(0..count).all(|i| self.skip_zero_frame.contains_key(i.to_string().as_str()))
            {
                return Err(record.reject(Data("require one decimal bake face per skeleton")));
            }
            selected = index.to_string();
            single = [selected.as_str()];
            &single[..]
        } else if let Some(&faces) = FACES.iter().find(known) {
            faces
        } else {
            return Ok(());
        };
        self.faces = Some(faces.len());
        let index = |v: &Value| faces.iter().position(|key| v.as_str() == Some(key));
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
                // 27044DC checks only OnAttack; Spine (26BD074–2BC) has no OnStart callback either.
                if label != "OnStart" {
                    clip.event(file, time, label);
                }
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
            let track = track(file, row).map(Arc::new);
            self.clips.entry(name.into()).or_default()[i]
                .mounts
                .insert(MountKind(kind as u8), track);
        }
        // Compare all baked channels, including rotation and scale, not just Track::constant.
        let mut sockets = BTreeMap::new();
        self.uniform_bake = faces.len() == 1
            && v["mountPoints"].as_array().is_some_and(|rows| {
                rows.iter().all(|row| {
                    let Some(kind) = row[2].as_u64() else {
                        return false;
                    };
                    row[0] == faces[0]
                        && row[4] == 1
                        && sockets
                            .insert(kind, &row[5])
                            .is_none_or(|old| old == &row[5])
                }) && self
                    .clips
                    .values()
                    .all(|faces| faces[0].mounts.len() == sockets.len())
            });
        self.fixed_points(faces.len());
        Ok(())
    }

    // SkinBattleLogicConfig.TryCompose 27A7E3C–7FCC: keep the skin's tracks, add the source muzzle and events.
    pub(super) fn inherit(
        &mut self,
        f: &Faults<'_>,
        config: &mut dyn Fields,
        source: &Self,
    ) -> Checked<()> {
        let muzzle = config.whole("logicalMuzzlePoint")?;
        if muzzle != 0 && (!(5..=29).contains(&muzzle) || muzzle == 7) {
            return Err(config.reject(
                "logicalMuzzlePoint",
                Data("require FOOT or a special mount"),
            ));
        }
        let mut ignored = BTreeMap::new();
        config.each("ignoredAttackAnimations", &mut |row| {
            let face = row.word("faceKey")?.unwrap_or_default();
            let name = row.word("animationName")?.unwrap_or_default();
            ignored.insert((face, name), row.truth("missingAnimation")?);
            Ok(())
        })?;
        let count = self.faces.unwrap_or_default();
        if count == 0 || self.faces != source.faces {
            return Err(f.reject("faces", Data("require matching inherited bake faces")));
        }
        for (name, clips) in &mut self.clips {
            for (index, clip) in clips.iter_mut().take(count).enumerate() {
                if clip.mounts.is_empty() {
                    continue;
                }
                let face = if count == 1 {
                    "Default"
                } else {
                    ["Front", "Back", "Down"][index]
                };
                let ignore = ignored.get(&(face.to_owned(), name.clone()));
                if ignore == Some(&true) {
                    *clip = Face::default();
                    continue;
                }
                let original = source
                    .clips
                    .get(name)
                    .map(|row| &row[index])
                    .filter(|c| !c.mounts.is_empty())
                    .ok_or_else(|| f.reject(name, Data("require the inherited animation")))?;
                if muzzle != 0 {
                    let track = original
                        .mounts
                        .get(&MountKind(2))
                        .and_then(Option::as_ref)
                        .ok_or_else(|| f.reject(name, Data("require an inherited MUZZLE track")))?;
                    clip.mounts
                        .insert(MountKind(muzzle as u8), Some(track.clone()));
                }
                clip.events.clear();
                if ignore.is_none() {
                    clip.events.clone_from(&original.events);
                    clip.invalid = clip.invalid.or(original.invalid);
                }
            }
        }
        self.fixed_points(count);
        Ok(())
    }

    fn fixed_points(&mut self, count: usize) {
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
            if count == 3 && still(kind, 2)? != front {
                return None;
            }
            Some([front, if count > 1 { still(kind, 1)? } else { front }])
        });
    }
}

// 2706DD0/2707C34/2707D80: each block starts with its length and one constant flag per axis.
fn channels<const N: usize>(data: &mut &[f32], frames: usize) -> Option<Vec<[f32; N]>> {
    let (&size, rest) = data.split_first()?;
    if frames == 0 || size < N as f32 || size > rest.len() as f32 {
        return None;
    }
    let (block, tail) = rest.split_at_checked(size as usize)?;
    let (flags, mut values) = block.split_at_checked(N)?;
    let mut channels = [&[][..]; N];
    let mut count = 1;
    for (axis, &constant) in channels.iter_mut().zip(flags) {
        let len = if constant == 0. { frames } else { 1 };
        (*axis, values) = values.split_at_checked(len)?;
        count = count.max(len);
    }
    if !values.is_empty() || size != block.len() as f32 {
        return None;
    }
    *data = tail;
    Some(
        (0..count)
            .map(|i| channels.map(|axis| axis[i.min(axis.len() - 1)]))
            .collect(),
    )
}
fn track(file: &Path, m: &Value) -> Option<Track> {
    let interval = i32::try_from(m[3].as_i64()?).ok().filter(|&v| v > 0)?;
    let frames = usize::try_from(m[4].as_u64()?).ok()?;
    let values = m[5]
        .as_array()?
        .iter()
        .map(|v| {
            plain(file, v)
                .bits()
                .ok()
                .map(f32::from_bits)
                .filter(|v| v.is_finite())
        })
        .collect::<Option<Vec<_>>>()?;
    let mut data = values.as_slice();
    let pos = channels(&mut data, frames)?;
    let rotation = channels(&mut data, frames)?;
    let scale = channels(&mut data, frames)?;
    data.is_empty()
        .then(|| Track::baked(interval, pos, rotation, scale))
}

#[test]
fn r4_b1_indexed_bake_uses_just_the_selected_marker_and_socket() {
    let p = &*shipped::LEVEL_INPUTS;
    let key = "trap_186_cnvfwks";
    let unit = p.fighter(key);
    assert_eq!(unit.animations.faces, Some(1));
    assert_eq!(
        unit.animations.attack("Attack_1").unwrap().to_bits(),
        0x3f111111
    );
    assert!(unit.animations.has_hit());
    let name = "trap_186_cnvfwks_default";
    let file = &p.entry(AssetKind::Bake, name).unwrap().file;
    let mut raw = p
        .value(&Log::default(), AssetKind::Bake, name)
        .unwrap()
        .unwrap()
        .clone();
    raw["events"][0][2][0] = serde_json::json!("3e800000");
    let marker = |i| {
        let mut data = Animations::default();
        Log::load(|log| data.bake_selected(Field::root(log, file, &raw), Some((i, 4)))).unwrap();
        data.clips["Attack_1"][0].events[0].0.to_bits()
    };
    assert_eq!(marker(0), 0x3e800000);
    assert_eq!(marker(1), 0x3f111111);
}

#[test]
fn b3_baked_start_is_not_an_attack_marker() {
    let file = Path::new("prefab_data/bake/enemy_10211_murad.json");
    let mut raw: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let markers = |raw: &Value| {
        let mut data = Animations::default();
        Log::load(|log| data.bake(Field::root(log, file, raw))).unwrap();
        data.clips["Start"][0].events.clone()
    };
    assert!(markers(&raw).is_empty());
    assert_eq!(raw["events"][0][3][0], "OnStart");
    raw["events"][0][3][0] = "OnAttack".into();
    assert!(matches!(markers(&raw).as_slice(), [(_, Marker::Attack)]));
}

#[test]
fn uashld_can_queue_a_silent_pose_and_start_from_one() {
    let a = &shipped::LEVEL_INPUTS
        .fighter("enemy_10124_uashld")
        .animations;
    Faults::read(|f| {
        a.check_mixes(f, a.rows.keys().map(String::as_str));
        Ok(())
    })
    .unwrap();
    let mut edge = Mix {
        pair: [Some("Move_Loop".into()), Some("Default".into())],
        between: Some("Move_End".into()),
        down: None,
    };
    assert_eq!(a.face("Default", 0).unwrap().duration, Some(0.));
    assert!(a.transition(&edge).is_some());
    edge.pair[1] = Some("Idle".into());
    assert!(a.transition(&edge).is_some());
    edge.between = Some("Default".into());
    assert!(a.transition(&edge).is_some());
}

#[test]
fn jesca2_ends_her_third_skill_with_a_down_attack_of_the_front_alone() {
    let a = &shipped::LEVEL_INPUTS.fighter("char_1034_jesca2").animations;
    let mut edges = a.mixes.iter().filter(|mix| {
        mix.pair[1].as_deref() == Some("Attack_Down")
            && mix.between.as_deref() == Some("Skill_3_End")
    });
    assert!(
        a.face("Attack_Down", 1)
            .is_none_or(|f| f.duration.is_none())
    );
    assert!(edges.clone().count() == 2 && edges.all(|mix| a.transition(mix).is_some()));
}

#[test]
fn a_pose_with_a_marker_or_a_fade_times_no_handoff() {
    let shipped = &shipped::LEVEL_INPUTS
        .fighter("enemy_7072_xbfrog")
        .animations;
    let edge = Mix {
        pair: [Some("Attack".into()), Some("Move".into())],
        between: Some("Default".into()),
        down: None,
    };
    assert_eq!(shipped.face("Default", 0).unwrap().duration, Some(0.));
    assert!(shipped.transition(&edge).is_some());
    let load = || {
        let mut a = Animations {
            faces: Some(1),
            ..Default::default()
        };
        for (key, duration, looping) in [("Default", 0., false), ("Move", 1., true)] {
            let name = key.to_owned();
            a.rows.insert(
                key.into(),
                Some(Row {
                    name,
                    speed: 1.,
                    looping,
                }),
            );
            a.clips.entry(key.into()).or_default()[0].duration = Some(duration);
        }
        a
    };
    let mut a = load();
    a.spine_mix[0] = Some(Default::default());
    assert!(a.transition(&edge).is_some());
    let fade = SpineMix {
        default: 0.1,
        ..Default::default()
    };
    a.spine_mix[0] = Some(Arc::new(fade));
    assert!(a.transition(&edge).is_none());
    let mut a = load();
    a.zero_mix_faces = 1;
    assert!(a.transition(&edge).is_some());
    a.clips.get_mut("Default").unwrap()[0].events = vec![(0., Marker::Attack)];
    assert!(a.transition(&edge).is_none());
}

#[test]
fn a_zero_length_baked_pose_cannot_time_an_ability() {
    let unit = shipped::LEVEL_INPUTS.fighter("token_10036_lasher_mcbird");
    let bad = Faults::read(|f| {
        unit.animations.check(f, "Default", &[]);
        Ok(())
    })
    .unwrap_err();
    assert!(bad.iter().any(|(path, _)| path == "Default.duration"));
}

#[test]
fn spine_mix_checks_the_skeleton_digest_pairs_and_fp_durations() {
    use serde_json::json;
    let data = &*shipped::LEVEL_INPUTS;
    let (key, record) = data.records[&AssetKind::Spine].first_key_value().unwrap();
    let file = Path::new("spine_mix.json");
    let pair = json!({"from":"Idle", "to":"Attack", "duration":"00000000"});
    let mut row = json!({"key": &**key, "fnv1a64": &*record.digest,
                         "defaultMix":"00000000", "mixes":[pair, pair]});
    let error = |row: &Value| {
        let value = json!({"resource": data.resource(), "unavailable":[], "spines":[row]});
        let mut own = record.unread();
        own.mix = None;
        let mut records = BTreeMap::from([(key.clone(), own)]);
        Log::load(|log| {
            mixes(
                Field::root(log, file, &value),
                data.resource(),
                &mut records,
            )
        })
        .unwrap_err()
        .to_string()
    };
    assert!(error(&row).contains("mixes[1].to"));
    row["mixes"] = json!([]);
    for bits in ["bf800000", "7fc00000", "00000001", "7f7fffff"] {
        row["defaultMix"] = json!(bits);
        assert!(error(&row).contains("spine_mix.json: spines[0].defaultMix"));
    }
    row["fnv1a64"] = json!("stale");
    assert!(error(&row).contains("spines[0].fnv1a64"));
}

#[test]
fn spine_mix_resolves_raw_names_and_zero_overrides_on_one_face_only() {
    let clips = shipped::Shipped::clips("enemy_1010_demon");
    let name = &clips.0["Move"].faces[0].as_ref().unwrap().name;
    let mix = clips.4[0].as_ref().unwrap();
    assert_eq!(mix.duration("Attack", name).to_bits(), 0x3e4c_cccd);
    assert_eq!(mix.duration("Idle", name), 0.);
    let clips = shipped::Shipped::clips("char_010_chen");
    let duration = |i: usize| {
        clips.4[i]
            .as_ref()
            .unwrap()
            .duration("Skill_3", "Skill_End_3")
    };
    assert_eq!(duration(0), 0.);
    assert_eq!(duration(1).to_bits(), 0x3dcc_cccd);
}

#[test]
fn a_two_face_intro_to_a_front_attack_requires_a_verified_cast_path() {
    let p = &*shipped::LEVEL_INPUTS;
    for key in [
        "char_1034_jesca2",
        "char_2012_typhon",
        "char_225_haak",
        "char_265_sophia",
        "char_356_broca",
        "char_4055_bgsnow",
        "char_422_aurora",
        "char_430_fartth",
        "char_493_firwhl",
        "char_497_ctable",
        "char_4051_akkord",
    ] {
        let a = &p.fighter(key).animations;
        let edges = a.mixes.iter().filter_map(|m| a.transition(m));
        let down: Vec<_> = edges
            .filter(|[_, to, via]| {
                a.clips[*to][1].duration.is_none() && a.clips[*via][1].duration.is_some()
            })
            .collect();
        if key == "char_4055_bgsnow" {
            assert_eq!(down, [["Idle", "Attack_Loop_Down", "Attack_Begin"]]);
            continue;
        }
        if key == "char_493_firwhl" {
            // 306C7D8 uses the selected child's target direction, not deployment.
            assert_eq!(
                down,
                [
                    ["Skill_2_Idle", "Attack_Down", "Skill_2_End"],
                    ["Skill_2_Loop", "Attack_Down", "Skill_2_End"],
                ]
            );
            continue;
        }
        if key == "char_1034_jesca2" {
            // The same check of the direction for a ranged attack without a group.
            assert_eq!(
                down,
                [
                    ["Skill_3_Loop", "Attack_Down", "Skill_3_End"],
                    ["Skill_3_Skill", "Attack_Down", "Skill_3_End"],
                ]
            );
            continue;
        }
        if key != "char_4051_akkord" {
            assert!(down.is_empty(), "{key}: {down:?}");
            continue;
        }
        assert_eq!(
            down,
            [
                ["Idle", "Skill_Down_2_Loop", "Skill_2_Begin"],
                ["Attack", "Skill_Down_2_Loop", "Skill_2_Begin"],
                ["Attack_Down", "Skill_Down_2_Loop", "Skill_2_Begin"],
                ["Skill_2_Idle", "Attack_Down", "Skill_2_End"],
                ["Skill_2_Loop", "Attack_Down", "Skill_2_End"],
                ["Skill_Down_2_Loop", "Attack_Down", "Skill_2_End"],
            ]
        );
    }
}

#[test]
fn direct_oneshot_down_mix_reads_component_face_to_target_and_equal_lengths() {
    use AssetKind::{Character, Spine};
    use serde_json::json;
    let p = &*shipped::LEVEL_INPUTS;
    let clips = shipped::Shipped::clips("char_4055_bgsnow");
    let edge = clips
        .2
        .iter()
        .find(|t| t.from == "Idle" && t.to == "Attack_Loop_Down")
        .unwrap();
    assert_eq!(edge.attack, Some((-3_312_320_129_935_180_997, true)));
    let a = &p.fighter("char_4055_bgsnow").animations;
    Faults::read(|f| {
        a.check_mixes(f, ["Idle", "Attack_Begin", "Attack_Loop_Down"].into_iter());
        Ok(())
    })
    .unwrap();

    // Counterexample 1 (3116A40): ThreePartOneshotAnimation._faceToTarget=0 beside
    // RangedAttack._faceToTarget=1 and shots (as on shipped char_456_ash) must stay untargeted.
    let mut owned = PrefabData::open(Path::new("prefab_data")).unwrap();
    let log = Log::default();
    let face_idx = owned.schema["Torappu.Battle.Abilities.ThreePartOneshotAnimation"].tree[3]
        .as_array()
        .unwrap()
        .iter()
        .position(|f| f[1] == "_faceToTarget")
        .unwrap();
    let ash = owned
        .value(&log, Character, "char_456_ash")
        .unwrap()
        .unwrap();
    let ash_tpo = ash
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o[0] == -5_742_954_336_043_213_965i64)
        .unwrap();
    assert_eq!(ash_tpo[2][face_idx], 0);
    let mut bgsnow = owned
        .value(&log, Character, "char_4055_bgsnow")
        .unwrap()
        .unwrap()
        .clone();
    let tpo = bgsnow
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|o| o[1] == "Torappu.Battle.Abilities.ThreePartOneshotAnimation")
        .unwrap();
    tpo[2][face_idx] = json!(0);
    let record = owned.entry(Character, "char_4055_bgsnow").unwrap();
    let (Part::Unit(untargeted), _) = owned
        .decode(&log, Character, "char_4055_bgsnow", record, &bgsnow, None)
        .unwrap()
    else {
        unreachable!()
    };
    let u_edge = untargeted
        .animations
        .mixes
        .iter()
        .find(|m| m.pair[1].as_deref() == Some("Attack_Loop_Down"))
        .unwrap();
    assert_eq!(
        u_edge.down.as_ref().map(|(p, t, _)| (*p, *t)),
        Some((-3_312_320_129_935_180_997, false))
    );

    // Counterexample 2 (3116640/311675C): unequal oneshot and down clip lengths are refused.
    let front = "CAB-4bc251405b80816f66900cd9a6efdcea_-1937534424583282866";
    owned.load(&log, Spine, front).unwrap().unwrap();
    {
        let spine = &mut owned
            .records
            .get_mut(&Spine)
            .unwrap()
            .get_mut(front)
            .unwrap()
            .loaded
            .get_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .value;
        let rows = spine["animations"].as_array_mut().unwrap();
        rows.iter_mut()
            .find(|r| r[0] == "Attack_Loop_Down")
            .unwrap()[1] = json!("40000000");
    }
    let bgsnow = owned
        .value(&log, Character, "char_4055_bgsnow")
        .unwrap()
        .unwrap()
        .clone();
    let record = owned.entry(Character, "char_4055_bgsnow").unwrap();
    let (Part::Unit(bad), _) = owned
        .decode(&log, Character, "char_4055_bgsnow", record, &bgsnow, None)
        .unwrap()
    else {
        unreachable!()
    };
    let err = Faults::read(|f| {
        bad.animations
            .check_mixes(f, ["Idle", "Attack_Begin", "Attack_Loop_Down"].into_iter());
        Ok(())
    })
    .unwrap_err();
    assert!(err.iter().any(|(path, _)| path == "_mixSettings"));
}

#[test]
fn down_melee_requires_an_absent_back_and_matching_raw_tracks() {
    use AssetKind::{Bake, Character, Spine};
    use serde_json::json;
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let key = "char_4051_akkord";
    let skin = "char_4051_akkord_defaultskin";
    let front = "CAB-18927cb2e5710f054e757f4577aa032f_-1306007708105463229";
    let back = "CAB-18927cb2e5710f054e757f4577aa032f_4083508831568830495";
    let log = Log::default();
    let character = p.value(&log, Character, key).unwrap().unwrap().clone();
    let admitted = |p: &PrefabData, character: &Value| {
        let record = p.entry(Character, key).unwrap();
        let (Part::Unit(unit), _) = p
            .decode(&log, Character, key, record, character, None)
            .unwrap()
        else {
            unreachable!()
        };
        let a = &unit.animations;
        a.mixes.iter().any(|m| {
            matches!(
                a.transition(m),
                Some(["Skill_2_Idle", "Attack_Down", "Skill_2_End"])
            )
        })
    };
    assert!(admitted(&p, &character));
    let mut reject = |kind, name: &str, change: fn(&mut Value)| {
        p.load(&log, kind, name).unwrap().unwrap();
        let record = p.records.get_mut(&kind).unwrap().get_mut(name).unwrap();
        change(&mut record.loaded.get_mut().unwrap().as_mut().unwrap().value);
        assert!(!admitted(&p, &character), "{name}");
        p.records
            .get_mut(&kind)
            .unwrap()
            .get_mut(name)
            .unwrap()
            .loaded
            .take();
    };
    reject(Spine, back, |v| {
        v["animations"]
            .as_array_mut()
            .unwrap()
            .push(json!(["Attack_Down", "00000000", []]))
    });
    reject(Spine, back, |v| {
        v["animations"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r[0] != "Skill_2_End");
    });
    reject(Spine, back, |v| {
        let rows = v["animations"].as_array_mut().unwrap();
        rows.iter_mut().find(|r| r[0] == "Skill_2_End").unwrap()[2] =
            json!([["00000000", "OnPlayAudio"]]);
    });
    reject(Spine, front, |v| {
        let rows = v["animations"].as_array_mut().unwrap();
        rows.iter_mut().find(|r| r[0] == "Attack").unwrap()[1] = json!("40399999");
    });
    reject(Spine, front, |v| {
        let row = v["animations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r[0] == "Attack_Down")
            .unwrap();
        row[2]
            .as_array_mut()
            .unwrap()
            .push(json!(["00000000", "OnPlayAudio"]));
    });
    reject(Bake, skin, |v| {
        let row = v["events"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|r| r[1] == "Attack_Down")
            .unwrap();
        row[2].as_array_mut().unwrap().push(json!("00000000"));
        row[3].as_array_mut().unwrap().push(json!("OnPlayAudio"));
    });
    reject(Bake, skin, |v| {
        v["events"]
            .as_array_mut()
            .unwrap()
            .push(json!(["Back", "Attack_Down", [], []]));
    });
    reject(Bake, skin, |v| {
        let rows = v["events"].as_array_mut().unwrap();
        rows.iter_mut().find(|r| r[1] == "Attack_Down").unwrap()[2][0] = json!("3f2aaaaa");
    });
    reject(Bake, skin, |v| {
        v["mountPoints"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r[2] != 1);
    });
    reject(Bake, skin, |v| {
        let rows = v["mountPoints"].as_array_mut().unwrap();
        let mut row = rows.iter().find(|r| r[1] == "Attack_Down").unwrap().clone();
        row[0] = json!("Back");
        rows.push(row);
    });
    reject(Bake, skin, |v| {
        v["mountPoints"]
            .as_array_mut()
            .unwrap()
            .retain(|r| r[1] != "Attack_Down" || r[2] != 2)
    });
    p.records
        .get_mut(&Spine)
        .unwrap()
        .get_mut(back)
        .unwrap()
        .zero_mix = false;
    assert!(!admitted(&p, &character));
    p.records
        .get_mut(&Spine)
        .unwrap()
        .get_mut(back)
        .unwrap()
        .zero_mix = true;
    assert!(admitted(&p, &character));
    for (field, value) in [
        ("_animKey", json!("Skill_2_End")),
        ("_faceToTarget", json!(1)),
        ("_faceToDefault", json!(1)),
        ("_faceToFront", json!(1)),
        ("_faceToFirstCastTarget", json!(1)),
        ("_forceFaceToDirection", json!(1)),
    ] {
        let mut changed = character.clone();
        shipped::set_field(
            &p.schema,
            changed.as_array_mut().unwrap(),
            Some("MeleeAttack"),
            field,
            value,
        );
        assert!(!admitted(&p, &changed), "{field}");
    }
}

#[test]
fn a5_hypnos_queued_attack_requires_its_exported_spine_delay() {
    let key = "token_10021_blkngt_hypnos";
    let check = |p: &PrefabData| {
        let a = &p.fighter(key).animations;
        assert_eq!(a.attack("Attack"), Some(0.5));
        Faults::read(|f| {
            a.check_mixes(f, ["Skill_Loop", "Attack"].into_iter());
            Ok(())
        })
    };
    check(&shipped::LEVEL_INPUTS).unwrap();
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let name = "CAB-f68700761ef4b9b267b0af89309727d6_8100737125789517660";
    let spines = p.records.get_mut(&AssetKind::Spine).unwrap();
    let row = spines.get_mut(name).unwrap();
    assert_eq!(row.mix.take().unwrap().duration("Skill_End", "Attack"), 0.);
    let bad = check(&p).unwrap_err();
    assert!(bad.iter().any(|(path, _)| path == "_mixSettings"));
}

#[test]
fn a_missing_raw_intro_keeps_the_old_marker_and_returns_the_requested_duration() {
    let key = "char_322_lmlee";
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    b.unit_mut(id).clips = shipped::Shipped::clips(key);
    b.play_at_speed(id, "Skill_3_Loop", 1.).unwrap();
    b.tick_animation(id, 0.01);
    let old = b.unit(id).playback.clone().unwrap();
    let idle = b.clip_time(id, "Idle").unwrap().0;
    assert_eq!(b.play_at_speed(id, "Idle", 2.), Some(idle / 2.));
    let u = b.unit(id);
    let p = u.playback.as_ref().unwrap();
    assert!(Arc::ptr_eq(&p.face, &old.face));
    assert_eq!((p.elapsed, p.next, p.speed), (old.elapsed, old.next, 2.));
    assert!(p.queued.is_none() && !p.clip.looping);
    assert_eq!(u.animator_state, Some((Arc::from("Idle"), 2.)));
    assert_eq!(u.mount_sample.as_ref().unwrap().time, old.elapsed);
    b.tick_animation(id, old.face.markers[0].0);
    assert_eq!(b.unit(id).playback.as_ref().unwrap().next, 1);
    assert!(b.play_animation(id, "Attack", true));
    let p = b.unit(id).playback.as_ref().unwrap();
    assert_eq!((p.spine_name(), p.next), ("Skill_3_Loop", 1));

    let p = &*shipped::LEVEL_INPUTS;
    let log = Log::default();
    let record = p.entry(AssetKind::Character, key).unwrap();
    let value = p.value(&log, AssetKind::Character, key).unwrap().unwrap();
    let (Part::Unit(mut unit), _) = p
        .decode(&log, AssetKind::Character, key, record, value, None)
        .unwrap()
    else {
        unreachable!()
    };
    let a = &mut unit.animations;
    let check = |a: &Animations| {
        Faults::read(|f| {
            a.check_mixes(f, ["Skill_3_Loop", "Idle", "Attack"].into_iter());
            Ok(())
        })
    };
    check(a).unwrap();
    // A missing skeleton export is not proof that the raw intro is absent.
    a.loaded_spines[1] = false;
    assert!(check(a).is_err());
    a.loaded_spines[1] = true;
    for m in &mut a.mixes {
        if m.between.as_deref() == Some("Skill_End") {
            m.between = Some("Skill_3_End".into());
        }
    }
    check(a).unwrap();
    b.unit_mut(id).clips = Arc::new(a.runtime(&Graphic::upright([1.; 3])));
    assert!(b.play_animation(id, "Attack", true));
    let p = b.unit(id).playback.as_ref().unwrap();
    assert_eq!(p.spine_name(), "Skill_3_End");
    assert!(p.queued.is_some());
    a.clips.get_mut("Skill_3_End").unwrap()[1].duration = None;
    assert!(check(a).is_err());

    // char_4133_logos also has a raw intro absent from both exported skeletons.
    let logos = &shipped::LEVEL_INPUTS.fighter("char_4133_logos").animations;
    Faults::read(|f| {
        logos.check_mixes(f, ["Skill_1_Idle", "Skill_1_Attack", "Idle"].into_iter());
        Ok(())
    })
    .unwrap();
}

#[test]
fn b2_front_intro_needs_the_front_idles_mounts_even_when_the_back_has_fewer() {
    let key = "char_416_zumama";
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    b.unit_mut(id).clips = shipped::Shipped::clips(key);
    assert!(b.play_animation(id, "Skill_2_Idle", true));
    assert!(b.play_animation(id, "Idle", true));
    let playing = |b: &crate::engine::BattleController| {
        b.unit(id).playback.as_ref().unwrap().face.name.clone()
    };
    assert_eq!(&*playing(&b), "Skill_2_End");
    b.tick_animation(id, 0.7);
    assert_eq!(&*playing(&b), "Idle");

    let p = &*shipped::LEVEL_INPUTS;
    let log = Log::default();
    let record = p.entry(AssetKind::Character, key).unwrap();
    let value = p.value(&log, AssetKind::Character, key).unwrap().unwrap();
    let (Part::Unit(mut unit), _) = p
        .decode(&log, AssetKind::Character, key, record, value, None)
        .unwrap()
    else {
        unreachable!()
    };
    let a = &mut unit.animations;
    let check = |a: &Animations| {
        Faults::read(|f| {
            a.check_mixes(f, ["Skill_2_Idle", "Idle"].into_iter());
            Ok(())
        })
    };
    check(a).unwrap();
    a.clips.get_mut("Skill_2_End").unwrap()[0]
        .mounts
        .remove(&MountKind(5));
    assert!(check(a).is_err());
}

/// Skill_3_Loop, which the third skill of phatm2 stands in, has its marker at zero, where the baked clock finds it
/// in the first update after Skill_3_Begin.
#[test]
fn phatm2_queues_a_loop_that_opens_with_its_marker() {
    let p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let key = "char_1042_phatm2";
    let log = Log::default();
    let record = p.entry(AssetKind::Character, key).unwrap();
    let value = p.value(&log, AssetKind::Character, key).unwrap().unwrap();
    let (Part::Unit(mut unit), _) = p
        .decode(&log, AssetKind::Character, key, record, value, None)
        .unwrap()
    else {
        unreachable!()
    };
    let a = &mut unit.animations;
    let check = |a: &Animations, timed: &[&str]| {
        Faults::read(|f| {
            let timed = timed.iter().copied().collect();
            a.check_timed_mixes(f, ["Idle", "Skill_3_Loop"].into_iter(), &timed);
            Ok(())
        })
    };
    check(a, &["Idle"]).unwrap();
    // An ability that waits for the marker, a marker of one face alone, and a later one.
    assert!(check(a, &["Skill_3_Loop"]).is_err());
    let back = std::mem::take(&mut a.clips.get_mut("Skill_3_Loop").unwrap()[1].events);
    assert!(check(a, &[]).is_err());
    let faces = a.clips.get_mut("Skill_3_Loop").unwrap();
    faces[1].events = back;
    check(a, &[]).unwrap();
    for face in &mut a.clips.get_mut("Skill_3_Loop").unwrap()[..2] {
        face.events[0].0 = 1.;
    }
    assert!(check(a, &[]).is_err());
}

/// The third tower of radian stands in Skill_Idle while the skill runs and comes to it from Idle through Skill_Begin,
/// on each of its three skeletons.
#[test]
fn a_third_face_mixes_as_the_other_two() {
    let key = "token_10053_radian_tower3";
    let clips = shipped::Shipped::clips(key);
    for (index, face_to) in [(0, (1., 0.)), (1, (0., 1.)), (2, (0., -1.))] {
        let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
        let u = b.unit_mut(id);
        (u.clips, u.face_to, u.back) = (clips.clone(), face_to, index == 1);
        assert!(b.play_animation(id, "Idle", true));
        assert!(b.play_animation(id, "Skill_Idle", true));
        let plays = |b: &crate::engine::BattleController, name: &str| {
            let p = b.unit(id).playback.as_ref().unwrap();
            assert_eq!(&*p.face.name, name);
            assert!(Arc::ptr_eq(&p.face, p.clip.faces[index].as_ref().unwrap()));
        };
        plays(&b, "Skill_Begin");
        // It takes a third of a second.
        b.tick_animation(id, 0.3);
        plays(&b, "Skill_Begin");
        b.tick_animation(id, 0.04);
        plays(&b, "Skill_Idle");
    }

    let p = &*shipped::LEVEL_INPUTS;
    let log = Log::default();
    let record = p.entry(AssetKind::Token, key).unwrap();
    let value = p.value(&log, AssetKind::Token, key).unwrap().unwrap();
    let (Part::Unit(mut unit), _) = p
        .decode(&log, AssetKind::Token, key, record, value, None)
        .unwrap()
    else {
        unreachable!()
    };
    let a = &mut unit.animations;
    let check = |a: &Animations| {
        Faults::read(|f| {
            a.check_mixes(f, ["Idle", "Skill_Idle", "Skill_Loop"].into_iter());
            Ok(())
        })
    };
    check(a).unwrap();
    // Another skeleton may take the place of a clip that is missing.
    a.three.as_mut().unwrap().fallback = true;
    assert!(check(a).is_err());
    a.three.as_mut().unwrap().fallback = false;
    let down = &mut a.clips.get_mut("Skill_Begin").unwrap()[2];
    down.mounts.remove(&MountKind(5));
    assert!(check(a).is_err());
}

#[test]
fn b2_weedy_idle_alias_keeps_the_requested_loop_and_requires_silent_faces() {
    let p = &*shipped::LEVEL_INPUTS;
    let key = "token_10009_weedy_cannon";
    let log = Log::default();
    let record = p.entry(AssetKind::Token, key).unwrap();
    let value = p.value(&log, AssetKind::Token, key).unwrap().unwrap();
    let (Part::Unit(mut unit), _) = p
        .decode(&log, AssetKind::Token, key, record, value, None)
        .unwrap()
    else {
        unreachable!()
    };
    let a = &mut unit.animations;
    let clips = shipped::Shipped::clips(key);
    assert!(clips.0["Idle"].looping);
    assert!(!clips.0["Die"].looping);
    let admitted = |a: &Animations| {
        a.mixes
            .iter()
            .filter_map(|m| a.transition(m))
            .filter(|[_, to, _]| *to == "Idle")
            .count()
    };
    assert_eq!(admitted(a), 2);
    a.clips.get_mut("Idle").unwrap()[1]
        .events
        .push((0., Marker::Attack));
    assert_eq!(admitted(a), 0);
}

#[test]
fn a4_crab_silent_aliases_need_identical_baked_transforms() {
    let key = "token_10014_bstalk_crab";
    let a = &shipped::LEVEL_INPUTS.fighter(key).animations;
    let mix = &a.mixes[0];
    assert!(a.fixed_mix(mix));
    let file = Path::new("prefab_data/bake/token_10014_bstalk_crab_default.json");
    let mut raw: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let check = |raw: &Value| {
        let mut data = Animations::default();
        Log::load(|log| data.bake(Field::root(log, file, raw))).unwrap();
        data.uniform_bake
    };
    assert!(check(&raw));
    let changed = raw["mountPoints"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row[1] == "Y_Die")
        .unwrap();
    changed[5][4] = Value::from("3f000000");
    assert!(!check(&raw));
}

#[test]
fn mode_transition_requires_complete_faces_and_valid_attack_markers() {
    let pair = Mix {
        pair: [Some("Idle".into()), Some("Attack".into())],
        between: Some("Begin".into()),
        down: None,
    };
    let mut data = Animations {
        faces: Some(2),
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
    for (duration, ok) in [(0.25, true), (0.5, true), (0.625, false)] {
        data.spine_mix = std::array::from_fn(|_| {
            Some(Arc::new(SpineMix {
                default: duration,
                ..Default::default()
            }))
        });
        assert_eq!(admitted(&data), ok);
    }
    data.spine_mix = Default::default();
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
    let intro = data.clips.get_mut("Begin").unwrap();
    intro[0].events.push((0., Marker::Attack));
    intro[1].events.push((1., Marker::Attack));
    assert!(admitted(&data));
    data.local_spine = true;
    assert!(!admitted(&data));
    data.local_spine = false;
    for (key, time, marker) in [
        ("Begin", 1., Marker::End),
        ("Begin", 1.1, Marker::Attack),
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
fn a_baked_socket_requires_the_whole_transform() {
    let file = Path::new("bake");
    let mut row = serde_json::json!([
        "Front",
        "Attack",
        2,
        1,
        1,
        [
            "40c00000", "3f800000", "3f800000", "3f800000", "00000000", "00000000", "00000000",
            "41000000", "3f800000", "3f800000", "3f800000", "3f800000", "00000000", "00000000",
            "00000000", "3f800000", "40c00000", "3f800000", "3f800000", "3f800000", "3f800000",
            "3f800000", "3f800000"
        ]
    ]);
    assert!(track(file, &row).is_some());
    for len in [22, 15, 7] {
        row[5].as_array_mut().unwrap().truncate(len);
        assert!(track(file, &row).is_none());
    }
}

#[test]
fn each_axis_of_a_mount_point_is_one_constant_or_a_sample_per_frame() {
    let read = |frames, mut data: &[f32]| channels::<3>(&mut data, frames);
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
