use super::{Digest, LoadError};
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

pub(super) struct Field<'a, P = String> {
    pub(super) file: &'a Path,
    pub(super) path: P,
    pub(super) name: &'static str,
    pub(super) value: &'a Value,
    pub(super) pin: Option<&'a Digest>,
}

pub(super) struct Object<'a> {
    pub(super) field: Field<'a>,
    fields: &'a Dict,
    remaining: Vec<&'a str>,
}

impl<'a> Field<'a> {
    pub(super) fn root(file: &'a Path, value: &'a Value, pin: Option<&'a Digest>) -> Self {
        Self {
            file,
            path: String::new(),
            value,
            name: "",
            pin,
        }
    }

    pub(super) fn reject(&self, rule: &'static str) -> LoadError {
        unsupported(self.file, &self.path, rule)
    }

    pub(super) fn require(&self, ok: bool, rule: &'static str) -> Result<()> {
        if ok { Ok(()) } else { Err(self.reject(rule)) }
    }

    pub(super) fn unpinned(mut self) -> Self {
        self.pin = None;
        self
    }
}

impl<'a, P: std::fmt::Display> Field<'a, P> {
    pub(super) fn shape(&self, expected: &'static str) -> LoadError {
        shape(self.file, self.path.to_string(), expected)
    }

    pub(super) fn array(&self) -> Result<&'a [Value]> {
        let a = self.value.as_array().ok_or_else(|| self.shape("array"))?;
        let len = u32::try_from(a.len()).map_err(|_| self.shape("array with u32 length"))?;
        self.feed(b'a', &len.to_le_bytes());
        Ok(a)
    }

    // Only typed reads add to a pin, in schema order, never JSON member order.
    fn feed(&self, kind: u8, payload: &[u8]) {
        if let Some(pin) = self.pin {
            pin.feed(self.name.as_bytes());
            pin.feed(&[0, kind]);
            pin.feed(payload);
        }
    }

    pub(super) fn string(&self) -> Result<&'a str> {
        let s = self.value.as_str().ok_or_else(|| self.shape("string"))?;
        if self.pin.is_some() && s.contains('\0') {
            return Err(self.shape("string without NUL"));
        }
        self.feed(b's', s.as_bytes());
        if let Some(pin) = self.pin {
            pin.feed(&[0]);
        }
        Ok(s)
    }

    pub(super) fn int(&self) -> Result<i32> {
        let n = self
            .value
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| self.shape("32-bit integer"))?;
        self.feed(b'i', &i64::from(n).to_le_bytes());
        Ok(n)
    }

    pub(super) fn i64(&self) -> Result<i64> {
        let n = self
            .value
            .as_i64()
            .ok_or_else(|| self.shape("64-bit integer"))?;
        self.feed(b'I', &n.to_le_bytes());
        Ok(n)
    }

    pub(super) fn bits(&self) -> Result<u32> {
        let error = || self.shape("binary32 as eight lowercase hex digits");
        let s = self.value.as_str().ok_or_else(error)?;
        if s.len() != 8 || !s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(error());
        }
        let n = u32::from_str_radix(s, 16).map_err(|_| error())?;
        self.feed(b'F', &n.to_le_bytes());
        Ok(n)
    }

    pub(super) fn float(&self) -> Result<f32> {
        let n = self.value.as_f64().ok_or_else(|| self.shape("number"))? as f32;
        if !n.is_finite() {
            return Err(self.shape("finite binary32 number"));
        }
        self.feed(b'f', &n.to_le_bytes());
        Ok(n)
    }

    pub(super) fn bool(&self) -> Result<bool> {
        let b = self.value.as_bool().ok_or_else(|| self.shape("boolean"))?;
        self.feed(b'b', &[u8::from(b)]);
        Ok(b)
    }

    pub(super) fn dict(&self) -> Result<&'a Dict> {
        self.value.as_object().ok_or_else(|| self.shape("object"))
    }
}

impl<'a> Field<'a> {
    pub(super) fn object(self) -> Result<Object<'a>> {
        let fields = self.dict()?;
        self.feed(b'o', &[1]);
        Ok(Object {
            field: self,
            fields,
            remaining: fields.keys().map(String::as_str).collect(),
        })
    }

    pub(super) fn items(&self) -> Result<impl ExactSizeIterator<Item = Field<'a>> + use<'a>> {
        let a = self.array()?;
        let path = format!("{}[]", self.path);
        let (file, pin) = (self.file, self.pin);
        Ok(a.iter().map(move |value| Field {
            file,
            path: path.clone(),
            name: "",
            value,
            pin,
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
            name,
            value: &self.fields[name],
            pin: self.field.pin,
        })
    }

    pub(super) fn get(&mut self, name: &'static str) -> Result<Field<'a>> {
        self.optional(name)
            .ok_or_else(|| shape(self.field.file, self.path(name), "required member"))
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
        self.end_object();
        Ok(())
    }

    pub(super) fn end_object(self) {
        if let Some(pin) = self.field.pin {
            pin.feed(&[2]);
        }
    }
}
