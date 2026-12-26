//! What a task says about itself.

use std::any::Any;
use std::fmt;
use std::sync::Arc;

/// A title, a step or a failure, in English for logs, with what its author words it from in other languages.
///
/// Compared by its English text.
#[derive(Clone)]
pub struct Words {
    text: Arc<str>,
    origin: Option<Arc<dyn Any + Send + Sync>>,
}

impl Words {
    /// The English `text` with the `origin` it can be worded from in other languages.
    pub fn with_origin<T: Any + Send + Sync>(text: impl Into<Arc<str>>, origin: T) -> Words {
        Words {
            text: text.into(),
            origin: Some(Arc::new(origin)),
        }
    }

    /// What it was made from, if that is a `T`.
    pub fn origin<T: Any>(&self) -> Option<&T> {
        self.origin.as_deref()?.downcast_ref()
    }
}

impl Default for Words {
    fn default() -> Words {
        Words::from("")
    }
}

impl std::ops::Deref for Words {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl From<&str> for Words {
    fn from(text: &str) -> Words {
        Words {
            text: text.into(),
            origin: None,
        }
    }
}

impl From<String> for Words {
    fn from(text: String) -> Words {
        Words::from(text.as_str())
    }
}

impl PartialEq for Words {
    fn eq(&self, other: &Words) -> bool {
        self.text == other.text
    }
}

impl Eq for Words {}

impl PartialEq<str> for Words {
    fn eq(&self, other: &str) -> bool {
        &*self.text == other
    }
}

impl PartialEq<&str> for Words {
    fn eq(&self, other: &&str) -> bool {
        &*self.text == *other
    }
}

impl fmt::Display for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.text, f)
    }
}
