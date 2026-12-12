//! `Value` normally takes the last occurrence of a field. A recipe must
//! never silently discard instructions, even inside points or device params.

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

pub(super) struct Action {
    pub value: Value,
    pub duplicate: Option<String>,
}

impl Action {
    fn new(value: impl Into<Value>) -> Self {
        Self {
            value: value.into(),
            duplicate: None,
        }
    }
}

impl<'de> Deserialize<'de> for Action {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ReadAction)
    }
}

struct ReadAction;

impl<'de> Visitor<'de> for ReadAction {
    type Value = Action;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Action, M::Error> {
        let mut values = Map::new();
        let mut duplicate = None;
        while let Some((key, child)) = map.next_entry::<String, Action>()? {
            duplicate = duplicate.or(child.duplicate);
            if values.contains_key(&key) {
                duplicate.get_or_insert(key);
            } else {
                values.insert(key, child.value);
            }
        }
        Ok(Action {
            value: Value::Object(values),
            duplicate,
        })
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Action, S::Error> {
        let mut values = Vec::new();
        let mut duplicate = None;
        while let Some(child) = seq.next_element::<Action>()? {
            duplicate = duplicate.or(child.duplicate);
            values.push(child.value);
        }
        Ok(Action {
            value: Value::Array(values),
            duplicate,
        })
    }

    fn visit_unit<E>(self) -> Result<Action, E> {
        Ok(Action::new(Value::Null))
    }
    fn visit_bool<E>(self, value: bool) -> Result<Action, E> {
        Ok(Action::new(value))
    }
    fn visit_i64<E>(self, value: i64) -> Result<Action, E> {
        Ok(Action::new(value))
    }
    fn visit_u64<E>(self, value: u64) -> Result<Action, E> {
        Ok(Action::new(value))
    }
    fn visit_f64<E>(self, value: f64) -> Result<Action, E> {
        Ok(Action::new(value))
    }
    fn visit_str<E>(self, value: &str) -> Result<Action, E> {
        Ok(Action::new(value))
    }
}
