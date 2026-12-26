//! UnitDataFlowConfig 2BD64E4. A formula always reads the immutable source rows, even if its
//! destination has already been written by an earlier formula.
use super::*;
use crate::engine::{Blackboard, BlackboardValue as ValueOf, Fp};

#[derive(Debug)]
struct Address {
    kind: i32,
    talent: String,
    key: String,
}
#[derive(Debug)]
pub(in crate::stage) struct Formula {
    skills: Option<Vec<i32>>,
    source: Address,
    second: Option<Address>,
    target: Address,
    zero: bool,
    range: bool,
    operation: i32,
}

pub(super) fn read(h: &Hierarchy<'_>, unit: &Component<'_>) -> Result<Vec<Formula>> {
    if !unit.data.declares("_preprocessData") || unit.data.flag("_preprocessData")? == 0 {
        return Ok(Vec::new());
    }
    let Some(c) = h
        .components
        .values()
        .find(|c| c.owner == unit.owner && c.name == "Torappu.Battle.UnitDataFlowConfig")
    else {
        return Ok(Vec::new());
    };
    c.data
        .get("_config")?
        .elements()?
        .map(|d| {
            let whole = |key| d.get(key)?.field.int();
            let text = |key| d.get(key)?.field.string().map(str::to_owned);
            let address = |kind, talent, key| -> Result<_> {
                let kind = d.get(kind)?;
                let n = kind.field.int()?;
                if !(0..=2).contains(&n) {
                    return Err(kind.field.shape("data type 0..2"));
                }
                Ok(Address {
                    kind: n,
                    talent: text(talent)?,
                    key: text(key)?,
                })
            };
            let skills = if d.flag("_validateSkillIndices")? != 0 {
                Some(
                    d.get("_skillIndices")?
                        .elements()?
                        .map(|i| i.field.int())
                        .collect::<Result<_>>()?,
                )
            } else {
                None
            };
            let second = match whole("_formulaType")? {
                0 => None,
                1 => Some(address("_source2", "_sourceTalentKey2", "_sourceKey2")?),
                _ => return Err(d.field.shape("formula type TWO or THREE")),
            };
            let operation = whole("_type")?;
            if !(0..=4).contains(&operation) || second.is_some() && !(1..=3).contains(&operation) {
                return Err(d.field.shape("a valid UnitDataFlowConfig operation"));
            }
            Ok(Formula {
                skills,
                source: address("_source", "_sourceTalentKey", "_sourceKey")?,
                second,
                target: address("_target", "_targetTalentKey", "_targetKey")?,
                zero: d.flag("_acceptEmptyBB")? != 0,
                range: d.flag("_overrideRangeId")? != 0,
                operation,
            })
        })
        .collect()
}

impl Address {
    fn row<'a>(&self, p: &'a MemberParameters) -> Option<(&'a Blackboard, Option<&'a str>)> {
        let c = match self.kind {
            0 => p.keyed(&self.talent)?,
            1 => {
                let s = p.skill.as_ref()?;
                return Some((&s.board.blackboard, s.range_id.as_deref()));
            }
            _ => p.trait_candidate.as_ref()?,
        };
        Some((&c.board.blackboard, c.range_id.as_deref()))
    }
}

#[test]
fn t10_j9_two_uses_the_original_target_and_range_is_last_write_even_for_another_kind() {
    use crate::stage::{Board, CandidateParameters, MemberParameters, Source};
    let source = Source::Trait {
        character: "actor".into(),
        candidate: 0,
    };
    let raw: Blackboard = [
        ("x".into(), ValueOf::Number(3.)),
        ("y".into(), ValueOf::Number(2.)),
    ]
    .into_iter()
    .collect();
    let p = MemberParameters {
        skill: None,
        talents: vec![],
        trait_candidate: Some(CandidateParameters {
            prefab_key: None,
            range_id: Some("r".into()),
            board: Board {
                source,
                blackboard: raw.clone(),
            },
        }),
    };
    let address = |key: &str| Address {
        kind: 2,
        key: key.into(),
        talent: String::new(),
    };
    let mut formula = Formula {
        skills: None,
        source: address("y"),
        second: None,
        target: address("x"),
        zero: true,
        range: true,
        operation: 1,
    };
    let mut out = raw.clone();
    let mut range = None;
    for _ in 0..2 {
        formula.apply(&p, 2, "", &raw, &mut out, &mut range);
    }
    assert_eq!(out.number("x"), Some(5.));
    assert_eq!(range.as_deref(), Some("r"));
    formula.range = false;
    formula.target.kind = 1;
    formula.apply(&p, 2, "", &raw, &mut out, &mut range);
    assert_eq!(range, None);
    assert_eq!(out.number("x"), Some(5.));
    formula.target = address("x");
    formula.second = Some(address("missing"));
    formula.operation = 2;
    formula.apply(&p, 2, "", &raw, &mut out, &mut range);
    assert_eq!(out.number("x"), Some(5.));
    formula.second = Some(Address {
        kind: 1,
        ..address("missing")
    });
    formula.apply(&p, 2, "", &raw, &mut out, &mut range);
    assert_eq!(out.number("x"), Some(0.));
    formula.second = Some(address("x"));
    formula.apply(&p, 2, "", &raw, &mut out, &mut range);
    assert_eq!(out.number("x"), Some(6.));
}

impl Formula {
    /// GetDelta 2BD6AE8: the range output is also overwritten by an empty range.
    pub(in crate::stage) fn apply(
        &self,
        p: &MemberParameters,
        kind: i32,
        talent: &str,
        raw: &Blackboard,
        board: &mut Blackboard,
        range: &mut Option<String>,
    ) {
        let index = p.skill.as_ref().map_or(-1, |s| s.index);
        let to = &self.target;
        if self.skills.as_ref().is_some_and(|v| !v.contains(&index))
            || kind == 0 && (to.talent.is_empty() || to.talent != talent)
        {
            return;
        }
        let source = self.source.row(p);
        let read = |a: &Address| match a.row(p) {
            Some((b, _)) => b.number(&a.key),
            None => self.zero.then_some(0.),
        };
        let incoming = if self.range {
            source.and_then(|s| s.1)
        } else {
            None
        };
        if to.key.is_empty() && incoming.is_none_or(str::is_empty) {
            return;
        }
        *range = incoming.map(str::to_owned);
        if to.kind != kind || to.key.is_empty() {
            return;
        }
        let value = if let Some(other) = &self.second {
            let (Some(a), Some(b)) = (read(&self.source), read(other)) else {
                return;
            };
            ValueOf::Number(match self.operation {
                1 => a + b,
                2 => a * b,
                _ => (a - 1.) * b + 1.,
            })
        } else if self.operation == 4 {
            let Some(s) = source.and_then(|s| s.0.text(&self.source.key)) else {
                return;
            };
            ValueOf::String(s.into())
        } else {
            let Some(value) = read(&self.source) else {
                return;
            };
            if self.operation == 0 {
                ValueOf::Number(value)
            } else {
                let Some(base) = raw.number(&to.key) else {
                    return;
                };
                let (a, b, one) = (Fp::from_float(base), Fp::from_float(value), Fp::from(1));
                ValueOf::Number(
                    match self.operation {
                        1 => a + b,
                        2 => a * b,
                        _ => (a - one) * b + one,
                    }
                    .as_float(),
                )
            }
        };
        board.put(&to.key, value);
    }
}
