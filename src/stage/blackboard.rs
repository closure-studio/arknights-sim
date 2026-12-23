use super::read::{Field, Result, unsupported};

/// Key prefix of the entries a skill or talent addresses to the attack ability
/// (`ATTACK_BLACKBOARD_PREFIX`).
const ATTACK: &str = "attack@";

#[derive(Clone, Debug, PartialEq)]
pub enum BlackboardValue {
    Number(f32),
    String(String),
}

/// Ordered parameters of one source. Keys are unique ignoring ASCII case.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blackboard(Vec<(String, BlackboardValue)>);

impl Blackboard {
    /// `None` is a missing key; an explicit zero is `Number(0.0)`.
    pub fn get(&self, key: &str) -> Option<&BlackboardValue> {
        self.position(key).map(|i| &self.0[i].1)
    }

    pub fn entries(&self) -> &[(String, BlackboardValue)] {
        &self.0
    }

    /// Blackboard.Assign(IList) (4350A1C): later entries win in place and keep their own key case.
    pub(super) fn assign(&mut self, other: &Self) {
        for (key, value) in &other.0 {
            self.put(key.clone(), value.clone());
        }
    }

    /// The entries addressed to the attack ability, without their prefix.
    pub(super) fn attack(&self) -> Self {
        self.project(ATTACK)
    }

    /// GenerateBlackboardWithPrefix (4352CAC, 4352F00), whose prefix is case-sensitive.
    pub(super) fn project(&self, prefix: &str) -> Self {
        self.strip(|key| key.strip_prefix(prefix))
    }

    /// The entries of one enemy talent. AssignByPrefix and AssignValueStrByPrefix (43530B8,
    /// 4353410) ignore the case of the prefix.
    pub(super) fn talent(&self, talent: &str) -> Self {
        self.strip(|key| addressed(key, talent))
    }

    // The typed Assign overloads (4350E5C, 435129C) store lower-case keys.
    fn strip(&self, strip: impl Fn(&str) -> Option<&str>) -> Self {
        let mut subset = Self::default();
        for (key, value) in &self.0 {
            if let Some(key) = strip(key) {
                subset.put(key.to_ascii_lowercase(), value.clone());
            }
        }
        subset
    }

    /// The board that a skill scales a talent with (435053C, 43503F8): every number is multiplied as
    /// a float, before the rule of any key reads it.
    pub(super) fn scaled(&self, scale: f32) -> Self {
        let mut scaled = self.clone();
        for (_, value) in &mut scaled.0 {
            if let BlackboardValue::Number(n) = value {
                *n *= scale;
            }
        }
        scaled
    }

    /// The client copies a table's list verbatim (4350038).
    pub(super) fn read(field: &Field<'_>) -> Result<Self> {
        let board = Self(entries(field)?);
        board.require_distinct(field)?;
        Ok(board)
    }

    /// EnemyDatabase._ApplyBlackboardData (4430784) removes the exact key, then appends.
    pub(super) fn overlay(&mut self, delta: &Field<'_>) -> Result<()> {
        for (key, value) in entries(delta)? {
            self.0.retain(|(k, _)| *k != key);
            self.0.push((key, value));
        }
        self.require_distinct(delta)
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.0.iter().position(|(k, _)| k.eq_ignore_ascii_case(key))
    }

    pub(super) fn put(&mut self, key: String, value: BlackboardValue) {
        match self.position(&key) {
            Some(i) => self.0[i] = (key, value),
            None => self.0.push((key, value)),
        }
    }

    // Raw lists look up the first duplicate and Assign keeps the last, so neither is a safe choice.
    fn require_distinct(&self, field: &Field<'_>) -> Result<()> {
        for (i, (key, _)) in self.0.iter().enumerate() {
            if self.position(key) != Some(i) {
                return Err(unsupported(
                    field.file,
                    &format!("{}[{key}]", field.path),
                    "require blackboard keys distinct ignoring case",
                ));
            }
        }
        Ok(())
    }
}

/// The key an entry has for `talent`, or `None` if it is not addressed to it.
pub(super) fn addressed<'a>(key: &'a str, talent: &str) -> Option<&'a str> {
    let (head, rest) = key.split_at_checked(talent.len())?;
    let rest = rest.strip_prefix('.')?;
    head.eq_ignore_ascii_case(talent).then_some(rest)
}

fn entries(field: &Field<'_>) -> Result<Vec<(String, BlackboardValue)>> {
    field
        .indexed()?
        .map(|entry| {
            let mut pair = entry.object()?;
            let key = pair.get("key")?;
            let name = key.string()?;
            // The client compares keys by culture, which only agrees with bytes for these.
            key.require(
                !name.is_empty() && name.bytes().all(|b| matches!(b, b' '..=b'~')),
                "require a nonempty printable ASCII key",
            )?;
            let text = match pair.optional("valueStr") {
                Some(text) => text.nullable_string()?.filter(|s| !s.is_empty()),
                None => None,
            };
            let value = match text {
                Some(text) => {
                    if let Some(number) = pair.optional("value") {
                        number
                            .require(number.float()? == 0., "require value 0 beside a valueStr")?;
                    }
                    BlackboardValue::String(text.into())
                }
                None => BlackboardValue::Number(pair.get("value")?.float()?),
            };
            pair.close()?;
            Ok((name.into(), value))
        })
        .collect()
}
