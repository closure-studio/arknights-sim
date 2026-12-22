use super::LoadError;
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;

pub(super) type Result<T> = std::result::Result<T, LoadError>;
pub(super) type Dict = Map<String, Value>;

pub(super) fn json(path: &Path) -> Result<Value> {
    parse(path, text(path)?.as_bytes())
}

pub(super) fn text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).map_err(|source| LoadError::Read {
        path: path.into(),
        source,
    })?;
    String::from_utf8(bytes).map_err(|source| LoadError::Syntax {
        path: path.into(),
        source: Box::new(source),
    })
}

pub(super) fn parse(path: &Path, bytes: &[u8]) -> Result<Value> {
    serde_json::from_slice(bytes).map_err(|source| LoadError::Syntax {
        path: path.into(),
        source: Box::new(source),
    })
}

pub(super) fn shape(file: &Path, path: String, expected: &'static str) -> LoadError {
    LoadError::Shape {
        file: file.into(),
        path,
        expected,
    }
}

pub(super) fn unsupported(file: &Path, path: &str, rule: &'static str) -> LoadError {
    LoadError::Unsupported {
        file: file.into(),
        path: path.into(),
        rule,
    }
}

#[derive(Clone)]
pub(super) struct Field<'a, P = String> {
    pub(super) file: &'a Path,
    pub(super) path: P,
    pub(super) value: &'a Value,
}

pub(super) struct Object<'a> {
    pub(super) field: Field<'a>,
    fields: &'a Dict,
    remaining: Vec<&'a str>,
}

impl<'a> Field<'a> {
    pub(super) fn root(file: &'a Path, value: &'a Value) -> Self {
        Self {
            file,
            path: String::new(),
            value,
        }
    }

    pub(super) fn reject(&self, rule: &'static str) -> LoadError {
        unsupported(self.file, &self.path, rule)
    }

    pub(super) fn require(&self, ok: bool, rule: &'static str) -> Result<()> {
        if ok { Ok(()) } else { Err(self.reject(rule)) }
    }
}

impl<'a, P: std::fmt::Display> Field<'a, P> {
    pub(super) fn shape(&self, expected: &'static str) -> LoadError {
        shape(self.file, self.path.to_string(), expected)
    }

    pub(super) fn array(&self) -> Result<&'a [Value]> {
        self.value
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| self.shape("array"))
    }

    pub(super) fn string(&self) -> Result<&'a str> {
        self.value.as_str().ok_or_else(|| self.shape("string"))
    }

    pub(super) fn nullable_string(&self) -> Result<Option<&'a str>> {
        if self.value.is_null() {
            return Ok(None);
        }
        self.string().map(Some)
    }

    pub(super) fn int(&self) -> Result<i32> {
        self.value
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| self.shape("32-bit integer"))
    }

    pub(super) fn i64(&self) -> Result<i64> {
        self.value
            .as_i64()
            .ok_or_else(|| self.shape("64-bit integer"))
    }

    pub(super) fn bits(&self) -> Result<u32> {
        let error = || self.shape("binary32 as eight lowercase hex digits");
        let s = self.value.as_str().ok_or_else(error)?;
        if s.len() != 8 || !s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(error());
        }
        u32::from_str_radix(s, 16).map_err(|_| error())
    }

    pub(super) fn float(&self) -> Result<f32> {
        let n = self.value.as_f64().ok_or_else(|| self.shape("number"))? as f32;
        if !n.is_finite() {
            return Err(self.shape("finite binary32 number"));
        }
        Ok(n)
    }

    pub(super) fn bool(&self) -> Result<bool> {
        self.value.as_bool().ok_or_else(|| self.shape("boolean"))
    }

    pub(super) fn dict(&self) -> Result<&'a Dict> {
        self.value.as_object().ok_or_else(|| self.shape("object"))
    }
}

impl<'a> Field<'a> {
    pub(super) fn object(self) -> Result<Object<'a>> {
        let fields = self.dict()?;
        Ok(Object {
            field: self,
            fields,
            remaining: fields.keys().map(String::as_str).collect(),
        })
    }

    pub(super) fn items(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let a = self.array()?;
        let path = format!("{}[]", self.path);
        let file = self.file;
        Ok(a.iter().map(move |value| Field {
            file,
            path: path.clone(),
            value,
        }))
    }

    pub(super) fn indexed(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let path = self.path.clone();
        let file = self.file;
        Ok(self
            .array()?
            .iter()
            .enumerate()
            .map(move |(i, value)| Field {
                file,
                path: format!("{path}[{i}]"),
                value,
            }))
    }

    pub(super) fn nonempty(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let items = self.items()?;
        self.require(items.len() > 0, "require a non-empty array")?;
        Ok(items)
    }
}

impl<'a> Object<'a> {
    pub(super) fn path(&self, key: &str) -> String {
        if self.field.path.is_empty() {
            key.into()
        } else {
            format!("{}.{key}", self.field.path)
        }
    }

    pub(super) fn optional(&mut self, name: &'static str) -> Option<Field<'a>> {
        let index = self.remaining.iter().position(|k| *k == name)?;
        self.remaining.swap_remove(index);
        Some(Field {
            file: self.field.file,
            path: self.path(name),
            value: &self.fields[name],
        })
    }

    pub(super) fn get(&mut self, name: &'static str) -> Result<Field<'a>> {
        self.optional(name)
            .ok_or_else(|| shape(self.field.file, self.path(name), "required member"))
    }

    /// `None` only for an absent member that is not `required`.
    pub(super) fn member(
        &mut self,
        name: &'static str,
        required: bool,
    ) -> Result<Option<Field<'a>>> {
        if required {
            self.get(name).map(Some)
        } else {
            Ok(self.optional(name))
        }
    }

    pub(super) fn ignore(&mut self, names: &[&str]) {
        self.remaining.retain(|name| !names.contains(name));
    }

    pub(super) fn close_enemy(mut self) -> Result<()> {
        self.remaining.retain(|k| {
            let v = &self.fields[*k];
            !v.is_null() && v.get("m_defined") != Some(&Value::Bool(false))
        });
        self.close()
    }

    pub(super) fn close(self) -> Result<()> {
        if let Some(k) = self.remaining.iter().min() {
            return Err(shape(self.field.file, self.path(k), "known field"));
        }
        Ok(())
    }
}
