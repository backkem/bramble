//! How a view ends.

use std::sync::{Arc, OnceLock};
use tokio::sync::Notify;

/// Why there is no view any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum How {
    /// It was closed.
    Closed,
    /// It said by itself that it cannot start.
    Refused,
    /// It is none that can run here.
    Unfit,
    /// Its code went wrong.
    Stopped,
    /// It gave no sign of life and was ended.
    Hung,
    /// Its GPU was lost and it brought no other.
    Lost,
}

/// The end of a view.
#[derive(Clone, Debug)]
pub struct End {
    /// What kind of end it is.
    pub how: How,
    /// A sentence for the person. Empty for a view that was closed.
    pub sentence: String,
    /// For who mends it.
    pub error: String,
}

impl End {
    pub(crate) fn new(how: How, sentence: &str, error: impl ToString) -> Self {
        Self {
            how,
            sentence: sentence.to_owned(),
            error: error.to_string(),
        }
    }

    pub(crate) fn closed() -> Self {
        Self::new(How::Closed, "", "closed")
    }

    pub(crate) fn hung() -> Self {
        Self::new(How::Hung, "It hung, and was ended.", "no sign of life")
    }

    pub(crate) fn lost() -> Self {
        let sentence = "The GPU was lost, and the view with it.";
        Self::new(How::Lost, sentence, "no other device was brought")
    }

    pub(crate) fn stopped(error: &wasmtime::Error) -> Self {
        let why = error.root_cause();
        let sentence = format!("It stopped: {why}.");
        Self::new(How::Stopped, &sentence, format!("{error:?}"))
    }
}

/// The one end of a view: whoever comes first says it, once.
#[derive(Clone)]
pub(crate) struct Once {
    wake: Arc<Notify>,
    end: Arc<OnceLock<End>>,
    tell: Arc<dyn Fn(End) + Send + Sync>,
}

impl Once {
    pub(crate) fn new(tell: impl Fn(End) + Send + Sync + 'static) -> Self {
        Self {
            wake: Arc::default(),
            end: Arc::default(),
            tell: Arc::new(tell),
        }
    }

    pub(crate) fn is(&self) -> bool {
        self.end.get().is_some()
    }

    /// Comes when there is an end. For the view's thread alone.
    pub(crate) async fn came(&self) {
        self.wake.notified().await;
    }

    pub(crate) fn say(&self, end: End) {
        if self.end.set(end.clone()).is_ok() {
            (self.tell)(end);
            self.wake.notify_one();
        }
    }
}
