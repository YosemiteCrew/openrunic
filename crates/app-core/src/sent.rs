//! Reading what a browser sent: the fields of a form, and the query of an address.
//!
//! Both are pairs of a name and a text. The name says where in the struct the text belongs:
//! `name.given` is the field `given` of the field `name`, and `lines.0.code` the field `code` of the
//! first of the `lines`. A name that comes several times, such as a row of checkboxes, is a list.

use std::collections::BTreeMap;

use serde::de::value::{Error, MapDeserializer, SeqDeserializer, StringDeserializer};
use serde::de::{DeserializeOwned, Error as _, IntoDeserializer, Visitor};
use serde::{Deserializer, forward_to_deserialize_any};

use crate::kept::{KEPT, SIGNED_IN_AS};

/// No form nests deeper than this. Without a limit, a name of a million dots would nest a million deep,
/// and a stack that runs over ends the whole server.
const DEEPEST: usize = 8;

/// The program in the browser adds a pair with this name for each field that somebody has been in and left, while
/// they are still filling in the form.
pub(crate) const LEFT: &str = "left";

/// In place of the name of a field: somebody has sent the form before, so every field counts.
pub(crate) const EVERY: &str = "*";

/// What a form has sent.
pub(crate) struct Sent<T> {
    /// What is in it.
    pub values: T,
    /// The names of the fields that somebody has left.
    pub left: Vec<String>,
    /// Whose page it stands on, if it says so.
    pub signed_in_as: Option<String>,
}

/// Reads a form.
///
/// A name that the struct does not have is a mistake of ours and is said, because what was typed there
/// would be lost without a word.
pub(crate) fn form<T: DeserializeOwned>(sent: &[u8]) -> Result<Sent<T>, Error> {
    let mut form = Node::read(sent, true)?;
    form.parts.remove(KEPT);
    let mut texts = |name| form.parts.remove(name).unwrap_or_default().texts;
    Ok(Sent {
        left: texts(LEFT),
        signed_in_as: texts(SIGNED_IN_AS).pop(),
        values: T::deserialize(form)?,
    })
}

/// Reads the query of an address.
///
/// People keep addresses, and other programs add to them. So names that the struct does not have are passed over,
/// and so is a text that makes no sense where it stands. What is left still counts.
pub(crate) fn query<T: DeserializeOwned>(sent: &str) -> Result<T, Error> {
    let all = Node::read(sent.as_bytes(), false)?;
    let only = |parts| Node {
        parts,
        ..Node::default()
    };
    T::deserialize(all.clone()).or_else(|_| {
        let makes_sense = |name: &String, node: &mut Node| {
            T::deserialize(only(BTreeMap::from([(name.clone(), node.clone())]))).is_ok()
        };
        let mut parts = all.parts;
        parts.retain(makes_sense);
        T::deserialize(only(parts))
    })
}

/// One name, with the texts sent under it and the names that go on from it.
#[derive(Clone, Default)]
struct Node {
    texts: Vec<String>,
    parts: BTreeMap<String, Node>,
    /// Whether every name has to be known, and may come once where there is room for one text.
    strict: bool,
}

impl Node {
    fn read(sent: &[u8], strict: bool) -> Result<Self, Error> {
        let empty = || Self {
            strict,
            ..Self::default()
        };
        let mut root = empty();
        for (name, text) in form_urlencoded::parse(sent) {
            if name.split('.').count() > DEEPEST {
                return Err(Error::custom("a name with too many parts"));
            }
            let node = name.split('.').fold(&mut root, |node, part| {
                node.parts.entry(part.to_owned()).or_insert_with(empty)
            });
            // A browser ends a line with two characters and our program with one. What is stored, and
            // what is counted against a limit, must not depend on who sent it.
            node.texts.push(text.replace("\r\n", "\n"));
        }
        Ok(root)
    }

    /// The one text there is. Of several in an address the first counts.
    fn text(self) -> Result<String, Error> {
        if !self.parts.is_empty() {
            return Err(Error::custom("a group of fields where a text belongs"));
        }
        if self.strict && self.texts.len() > 1 {
            return Err(Error::custom("a field was sent twice"));
        }
        self.texts
            .into_iter()
            .next()
            .ok_or_else(|| Error::custom("a field is missing"))
    }

    /// The rows of a list, in the order of their numbers: the tenth comes after the ninth.
    fn rows(self) -> Result<Vec<Self>, Error> {
        if self.parts.is_empty() {
            let strict = self.strict;
            let row = |text| Self {
                texts: vec![text],
                strict,
                ..Self::default()
            };
            return Ok(self.texts.into_iter().map(row).collect());
        }
        let mut rows = Vec::new();
        for (number, row) in self.parts {
            let number: u32 = number
                .parse()
                .map_err(|_| Error::custom("a list whose rows are not numbered"))?;
            rows.push((number, row));
        }
        rows.sort_by_key(|(number, _)| *number);
        Ok(rows.into_iter().map(|(_, row)| row).collect())
    }
}

impl<'de> IntoDeserializer<'de, Error> for Node {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

/// Reads a number, or whatever else a text can be read as.
macro_rules! read {
    ($($method:ident $visit:ident)*) => {
        $(fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            let text = self.text()?;
            visitor.$visit(text.parse().map_err(|_| Error::custom("a text that is not a number"))?)
        })*
    };
}

impl<'de> Deserializer<'de> for Node {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.parts.is_empty() {
            self.deserialize_string(visitor)
        } else {
            self.deserialize_map(visitor)
        }
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_string(self.text()?)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_string(visitor)
    }

    /// A checkbox sends `true` or is not sent at all.
    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.text()?.as_str() {
            "true" => visitor.visit_bool(true),
            "false" => visitor.visit_bool(false),
            _ => Err(Error::custom("a text that is neither true nor false")),
        }
    }

    read! {
        deserialize_i32 visit_i32
        deserialize_i64 visit_i64
        deserialize_u16 visit_u16
        deserialize_u32 visit_u32
        deserialize_u64 visit_u64
    }

    /// A field that somebody left empty is sent as an empty text, and means nothing.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if self.parts.is_empty() && self.texts.iter().all(String::is_empty) {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    /// `()` is the form that has a button and no fields.
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.parts.first_key_value() {
            Some((name, _)) if self.strict => Err(unknown(name)),
            _ => visitor.visit_unit(),
        }
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_seq(SeqDeserializer::new(self.rows()?.into_iter()))
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if !self.texts.is_empty() {
            return Err(Error::custom("a text where a group of fields belongs"));
        }
        visitor.visit_map(MapDeserializer::new(self.parts.into_iter()))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        known: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        if self.strict
            && let Some(name) = self
                .parts
                .keys()
                .find(|name| !known.contains(&name.as_str()))
        {
            return Err(unknown(name));
        }
        self.deserialize_map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let text: StringDeserializer<Error> = self.text()?.into_deserializer();
        visitor.visit_enum(text)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    forward_to_deserialize_any! {
        i8 i16 i128 u8 u128 f32 f64 char bytes byte_buf unit_struct tuple tuple_struct identifier
        ignored_any
    }
}

/// The name is one of a form and written by us, or by somebody who wants it in the log.
fn unknown(name: &str) -> Error {
    Error::custom(format_args!("the form has no field {name:?}"))
}
