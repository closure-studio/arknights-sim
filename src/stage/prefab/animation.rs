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
#[derive(Debug)]
struct Mix {
    pair: [Option<String>; 2],
    between: Option<String>,
    illegal: bool,
    down: Option<(i64, bool, Refusal)>,
}
fn pairs(entry: &Slot<'_, '_>) -> [Mix; 2] {
    let text = |name| Some(entry.value(name)?.as_str()?.to_owned());
    let named = entry.is("acceptAllSource", 0);
    [
        ["sourceAnimName", "targetAnimName"],
        ["illegalSourceAnimName", "illegalTargetAnimName"],
    ]
    .into_iter()
    .enumerate()
    .map(|(i, [source, target])| Mix {
        pair: [text(source).filter(|_| named), text(target)],
        between: (i == 0).then(|| text("mixAnimName")).flatten(),
        illegal: i == 1,
        down: None,
    })
    .collect::<Vec<_>>()
    .try_into()
    .unwrap()
}

pub(super) const STATES: [&str; 6] = ["Born", "Default", "Die", "Idle", "Move", "Stun"];

impl Animations {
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

    fn transition<'a>(&self, mix: &'a Mix) -> Option<[&'a str; 3]> {
        let [Some(from), Some(to)] = &mix.pair else {
            return None;
        };
        let via = mix.between.as_deref()?;
        let count = self.face_count();
        if !(1..=2).contains(&count) || from.is_empty() || via.is_empty() || to.is_empty() {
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
        if (!looping || mixed || front || count == 1)
            && intro[..faces]
                .iter()
                .chain(&target[..shown])
                .any(|f| !target[0].mounts.keys().eq(f.mounts.keys()))
        {
            return None;
        }
        Some([from, to, via])
    }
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
            // `transitions` keeps the old clip for a named illegal pair, but has no edge from any source.
            !(mix.illegal && mix.pair[0].is_some())
                && mix.pair.iter().all(plays)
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
                illegal: false,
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
                let [Some(from), Some(to)] = &m.pair else {
                    return None;
                };
                if m.illegal {
                    return Some(crate::entity::Transition {
                        from: from.into(),
                        to: to.into(),
                        intro: None,
                        front: None,
                        attack: None,
                    });
                }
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
