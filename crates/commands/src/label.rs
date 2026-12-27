//! What a transaction is called in the undo menu.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use logging::{HIDDEN, LogValue, Origin};

/// The label of a transaction or step, in English, with what its author words it from in other languages.
///
/// Compared by its English text.
#[derive(Clone)]
pub struct Label {
    text: Arc<str>,
    origin: Option<Arc<dyn Origin>>,
}

impl Label {
    /// The English `text` with the `origin` it can be worded from in other languages.
    pub fn with_origin<T: Origin>(text: impl Into<Arc<str>>, origin: T) -> Label {
        Label {
            text: text.into(),
            origin: Some(Arc::new(origin)),
        }
    }

    /// What it was made from, if that is a `T`.
    pub fn origin<T: Any>(&self) -> Option<&T> {
        let origin: &dyn Any = self.origin.as_deref()?;
        origin.downcast_ref()
    }
}

impl Default for Label {
    fn default() -> Label {
        Label::from("")
    }
}

impl std::ops::Deref for Label {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl From<&str> for Label {
    fn from(text: &str) -> Label {
        Label {
            text: text.into(),
            origin: None,
        }
    }
}

impl From<String> for Label {
    fn from(text: String) -> Label {
        Label::from(text.as_str())
    }
}

impl PartialEq for Label {
    fn eq(&self, other: &Label) -> bool {
        self.text == other.text
    }
}

impl Eq for Label {}

impl PartialEq<str> for Label {
    fn eq(&self, other: &str) -> bool {
        &*self.text == other
    }
}

impl PartialEq<&str> for Label {
    fn eq(&self, other: &&str) -> bool {
        &*self.text == *other
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.text, f)
    }
}

/// What it was made from says what of it the log may hold; the text alone may name anything.
impl LogValue for Label {
    fn log(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.origin {
            Some(origin) => origin.log(f),
            None if *self == crate::merge::LABEL => crate::merge::LABEL.log(f),
            None => f.write_str(HIDDEN),
        }
    }
}
