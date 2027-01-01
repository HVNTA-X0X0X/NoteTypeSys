//! A value that is shared until someone changes it.
//!
//! Saving takes a picture of every page. With `Kept`, that picture shares the pages with the ones on
//! the screen, and only a page that is edited while the picture is still being written is copied.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Default)]
pub struct Kept<T>(Arc<T>);

impl<T> Clone for Kept<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> From<T> for Kept<T> {
    fn from(value: T) -> Self {
        Self(Arc::new(value))
    }
}

impl<T> Deref for Kept<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> DerefMut for Kept<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

impl<T: Clone> Kept<T> {
    /// The value itself, copied only if a picture still holds it.
    pub fn take(self) -> T {
        Arc::unwrap_or_clone(self.0)
    }
}

impl<T: PartialEq> PartialEq for Kept<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl<T: Serialize> Serialize for Kept<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(to)
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Kept<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        T::deserialize(from).map(Self::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_the_old_text_and_shares_the_rest() {
        let mut pages: Vec<Kept<String>> = vec!["one".to_owned().into(), "two".to_owned().into()];
        let picture = pages.clone();
        pages[0].push('!');
        assert_eq!((pages[0].as_str(), picture[0].as_str()), ("one!", "one"));
        assert!(Arc::ptr_eq(&pages[1].0, &picture[1].0));
        let json = serde_json::to_string(&pages).unwrap();
        assert_eq!(json, r#"["one!","two"]"#);
        assert_eq!(
            serde_json::from_str::<Vec<Kept<String>>>(&json).unwrap(),
            pages
        );
    }
}
