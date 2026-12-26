//! JSON whose names keep the order in which they were written: a person's own file, or the lines of a constellation.
use std::fmt;
use std::marker::PhantomData;

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Number;

/// An object, with each name once.
#[derive(Debug, Clone, PartialEq)]
pub struct Ordered<T>(pub Vec<(String, T)>);

impl<T> Ordered<T> {
    pub fn get(&self, name: &str) -> Option<&T> {
        self.0.iter().find(|(its, _)| its == name).map(|(_, value)| value)
    }

    /// Give a name its value. One that is there keeps its place, and a new one goes to the end.
    pub fn put(&mut self, name: &str, value: T) {
        match self.0.iter_mut().find(|(its, _)| its == name) {
            Some((_, there)) => *there = value,
            None => self.0.push((name.into(), value)),
        }
    }
}

impl<T> Default for Ordered<T> {
    fn default() -> Self {
        Ordered(Vec::new())
    }
}

impl<T: Serialize> Serialize for Ordered<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(self.0.iter().map(|(name, value)| (name, value)))
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Reader<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Reader<T> {
            type Value = Ordered<T>;

            fn expecting(&self, to: &mut fmt::Formatter) -> fmt::Result {
                to.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut from: A) -> Result<Ordered<T>, A::Error> {
                let mut out: Vec<(String, T)> = Vec::new();
                while let Some((name, value)) = from.next_entry::<String, T>()? {
                    if out.iter().any(|(other, _)| *other == name) {
                        return Err(A::Error::custom(format!("`{name}` stands there twice")));
                    }
                    out.push((name, value));
                }
                Ok(Ordered(out))
            }
        }
        from.deserialize_map(Reader(PhantomData))
    }
}

/// Any JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Json {
    Object(Ordered<Json>),
    List(Vec<Json>),
    Text(String),
    Number(Number),
    Switch(bool),
    Null(()),
}

impl Json {
    pub fn get(&self, name: &str) -> Option<&Json> {
        let Json::Object(all) = self else { return None };
        all.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keep_their_order_and_stand_there_once() {
        let text = r#"{"z":1.5,"a":[{"y":null,"b":"x"},-3,true,[]],"m":{}}"#;
        let read: Json = serde_json::from_str(text).expect("JSON");
        assert_eq!(serde_json::to_string(&read).expect("JSON"), text);
        assert!(read.get("m").is_some() && read.get("b").is_none());
        assert!(serde_json::from_str::<Json>(r#"[{"a": 1, "a": 2}]"#).is_err());
    }
}
