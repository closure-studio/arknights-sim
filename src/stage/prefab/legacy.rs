//! Legacy clips are addressed by the serialized file and signed local ID, never by animation key.
use super::{BTreeMap, BTreeSet, Checked, Data, Field, Log, Path, PrefabData, checked};

/// The clip's key range and animated paths relative to its Animation component.
#[derive(Debug)]
pub struct LegacyClip {
    pub name: String,
    pub wrap_mode: i32,
    pub first: f32,
    pub last: f32,
    pub paths: Vec<String>,
}

#[derive(Debug)]
pub(super) struct Motion {
    pub clip: LegacyClip,
    channels: BTreeMap<String, Vec<Channel>>,
}

/// A sample valid at every Unity time, or None if the channel can vary.
#[derive(Debug)]
enum Channel {
    Position(Option<[f32; 3]>),
    Rotation(Option<[f32; 4]>),
    Scale(Option<[f32; 3]>),
}

impl Motion {
    pub(super) fn moves(&self, path: &str, node: &super::Node<'_>, origin: bool) -> bool {
        let Some(channels) = self.channels.get(path) else {
            // A listed path without exported keys is not proof of a stationary joint.
            return self.clip.paths.iter().any(|p| p == path);
        };
        // Transform.position (Unity 2D38AC–3948) only uses rotation and scale above the point.
        channels.iter().any(|channel| match channel {
            Channel::Position(p) => *p != Some(node.position.map(f32::from_bits)),
            Channel::Rotation(q) => !origin && *q != Some(node.rotation.map(f32::from_bits)),
            Channel::Scale(s) => !origin && *s != Some(node.scale.map(f32::from_bits)),
        })
    }
}

pub(super) type Index = BTreeMap<String, BTreeMap<i64, Motion>>;

impl PrefabData {
    /// Resolve an Animation's clip PPtr in the referring prefab's `bundle`.
    /// Missing data is not evidence that the clip leaves any transform still.
    pub fn legacy_clip(&self, bundle: &str, file: i32, id: i64) -> Option<&LegacyClip> {
        Some(&self.legacy_motion(bundle, file, id)?.clip)
    }

    pub(super) fn legacy_motion(&self, bundle: &str, file: i32, id: i64) -> Option<&Motion> {
        let source = if file == 0 {
            bundle
        } else {
            let index = usize::try_from(file).ok()?.checked_sub(1)?;
            self.externals.get(bundle)?.get(index)?
        };
        self.legacy.get(source)?.get(&id)
    }
}

pub(super) fn open(log: &Log, dir: &Path, resource: &str) -> Checked<Option<Index>> {
    let source = dir.join("legacy/sources.json");
    let file = dir.join("legacy/clips.json");
    if matches!(
        (source.try_exists(), file.try_exists()),
        (Ok(false), Ok(false))
    ) {
        return Ok(None);
    }
    let raw = log.json(&source)?;
    let mut origin = Field::root(log, &source, &raw).object()?;
    let version = origin.get("resource")?;
    version.require(
        version.string()? == resource,
        Data("require the prefab resource version"),
    )?;
    let digest = origin.string("fnv1a64")?;
    origin.leave(&["pins", "bundles"]);
    origin.close();
    let (_, value) = checked(log, &file, &source, "fnv1a64".into(), digest)?;
    read(Field::root(log, &file, &value), resource).map(Some)
}

fn number(f: &Field<'_>) -> Checked<f32> {
    let n = f32::from_bits(f.bits()?);
    f.require(n.is_finite(), Data("require a finite number"))?;
    Ok(n)
}

fn read(field: Field<'_>, resource: &str) -> Checked<Index> {
    let mut root = field.object()?;
    let version = root.get("resource")?;
    version.require(
        version.string()? == resource,
        Data("require the prefab resource version"),
    )?;
    let mut index = Index::new();
    let mut seen = BTreeSet::new();
    for list in ["clips", "missing"] {
        for item in root.get(list)?.indexed()? {
            let mut row = item.object()?;
            let source = row.string("source")?;
            let id = row.get("pathID")?;
            let pid = id.i64()?;
            id.require(
                !source.is_empty() && pid != 0 && seen.insert((source, pid)),
                Data("require a unique non-null clip reference"),
            )?;
            if list == "clips" {
                let name = row.string("name")?.to_owned();
                if name.is_empty() {
                    return Err(row.reject("name", Data("require a clip name")));
                }
                let wrap_mode = row.int("wrapMode")?;
                if !matches!(wrap_mode, 0 | 1 | 2 | 4 | 8) {
                    return Err(row.reject("wrapMode", Data("require a Unity WrapMode")));
                }
                let rate = row.get("sampleRate")?;
                rate.require(number(&rate)? > 0., Data("require a positive sample rate"))?;
                let first = number(&row.get("first")?)?;
                let last = number(&row.get("last")?)?;
                if last < first {
                    return Err(row.reject("last", Data("require first <= last")));
                }
                let mut paths = Vec::new();
                for path in row.get("paths")?.indexed()? {
                    let value = path.string()?;
                    if paths.last().is_some_and(|s: &String| s.as_str() >= value) {
                        return Err(path.shape("strictly increasing paths"));
                    }
                    paths.push(value.to_owned());
                }
                let clip = LegacyClip {
                    name,
                    wrap_mode,
                    first,
                    last,
                    paths,
                };
                let motion = clip.read_curves(row.get("curves")?)?;
                index
                    .entry(source.to_owned())
                    .or_default()
                    .insert(pid, motion);
            }
            row.close();
        }
    }
    root.close();
    Ok(index)
}

impl LegacyClip {
    fn read_curves(self, curves: Field<'_>) -> Checked<Motion> {
        let mut channels = BTreeMap::<String, Vec<Channel>>::new();
        let mut seen = BTreeSet::new();
        for c in curves.indexed()? {
            let mut curve = c.object()?;
            let path = curve.string("path")?;
            let kind = curve.string("kind")?;
            if !self.paths.iter().any(|p| p == path) || !seen.insert((path, kind)) {
                return Err(curve.reject("path", Data("require a unique channel on a listed path")));
            }
            for k in ["pre", "post", "order"] {
                curve.int(k)?;
            }
            let keys = curve.get("keys")?;
            let channel = match kind {
                "Position" => Channel::Position(self.constant_sample(keys)?),
                "Scale" => Channel::Scale(self.constant_sample(keys)?),
                "Rotation" => Channel::Rotation(self.constant_sample(keys)?),
                "Euler" => {
                    self.constant_sample::<3>(keys)?;
                    Channel::Rotation(None)
                }
                _ => return Err(curve.reject("kind", Data("require a transform channel"))),
            };
            channels.entry(path.to_owned()).or_default().push(channel);
            curve.close();
        }
        Ok(Motion {
            clip: self,
            channels,
        })
    }

    // Unity 6FC190/6FCC38: equal values and flat interval tangents zero every nonconstant
    // coefficient. FixedUpdate cannot supply the Unity sample time (477A20, 47844C).
    fn constant_sample<const N: usize>(&self, keys: Field<'_>) -> Checked<Option<[f32; N]>> {
        let mut prev = None;
        let mut sample = None;
        let mut outgoing = [0.; N];
        for key in keys.nonempty()? {
            let parts: Vec<_> = key.indexed()?.collect();
            let [time, value, left, right, mode, a, b] = parts.as_slice() else {
                return Err(key.shape("seven fields of a transform key"));
            };
            let t = number(time)?;
            time.require(
                (self.first..=self.last).contains(&t) && prev.is_none_or(|v| v < t),
                Data("require increasing key times in the clip range"),
            )?;
            let first = prev.replace(t).is_none();
            mode.require(mode.int()? == 0, Data("require unweighted transform keys"))?;
            let mut vectors = [[0.; N]; 5];
            for (i, vector) in [value, left, right, a, b].into_iter().enumerate() {
                let values = vector.indexed()?;
                if values.len() != N {
                    return Err(vector.shape("a vector of the channel's dimension"));
                }
                for (j, component) in values.enumerate() {
                    vectors[i][j] = match (i, component.string()?) {
                        (1 | 2, "7f800000") => f32::INFINITY,
                        (1, "ff800000") if first => f32::NEG_INFINITY,
                        _ => number(&component)?,
                    };
                }
            }
            let [value, left, right, ..] = vectors;
            if first {
                sample = Some(value);
            } else if sample != Some(value) || outgoing != [0.; N] || left != [0.; N] {
                sample = None;
            }
            outgoing = right;
        }
        Ok(sample)
    }
}

#[test]
fn legacy_clip_rejects_an_inverted_range_at_load() {
    let file = Path::new("prefab_data/legacy/clips.json");
    let mut raw = Log::default().json(file).unwrap();
    let resource = raw["resource"].as_str().unwrap().to_owned();
    let load =
        |raw: &serde_json::Value| Log::load(|log| read(Field::root(log, file, raw), &resource));
    load(&raw).unwrap();
    // Only the first key may have a left slope of negative infinity.
    let mut bad = raw.clone();
    let clips = bad["clips"].as_array_mut().unwrap().iter_mut();
    let mut curves = clips.flat_map(|c| c["curves"].as_array_mut().unwrap());
    let curve = curves
        .find(|c| c["keys"][0][2][1] == "ff800000" && c["keys"][1].is_array())
        .unwrap();
    curve["keys"][1][2][1] = "ff800000".into();
    let err = load(&bad).unwrap_err().to_string();
    assert!(err.contains("require a finite number"), "{err}");
    raw["clips"][0]["first"] = "7f7fffff".into();
    let err = load(&raw).unwrap_err().to_string();
    assert!(err.contains("clips[0].last"), "{err}");
}
