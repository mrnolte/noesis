//! Whether the welcome window is to show. It exists only from the first time it is needed, stays hidden until its page
//! is ready and is hidden, not closed, afterwards; so whether it is visible does not say whether the app still has it to
//! show. The decisions only; the shell makes, shows and hides the window.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// How far the window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Window {
    /// There is none.
    #[default]
    None,
    /// It is being made, or its page is not ready.
    Coming,
    /// Its page is ready.
    Ready,
}

#[derive(Debug, Default)]
struct State {
    wanted: bool,
    window: Window,
    error: Option<api::Message>,
}

/// What showing the welcome window comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Showing {
    /// It has to be made; it shows once its page is ready.
    Make,
    /// It is on its way and shows by itself.
    Coming,
    /// It is there: show it.
    Show,
}

/// The welcome window: whether it is to show, how far it is, and why it shows.
#[derive(Default)]
pub struct Welcome {
    state: Mutex<State>,
}

impl Welcome {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window is to show from now on, with `error` if an opening failed.
    pub fn show(&self, error: Option<api::Message>) -> Showing {
        let mut state = self.lock();
        state.wanted = true;
        state.error = error;
        match state.window {
            Window::None => {
                state.window = Window::Coming;
                Showing::Make
            }
            Window::Coming => Showing::Coming,
            Window::Ready => Showing::Show,
        }
    }

    /// Its page is ready: whether the window shows now, which it does not if it was hidden meanwhile.
    pub fn ready(&self) -> bool {
        let mut state = self.lock();
        state.window = Window::Ready;
        state.wanted
    }

    /// The window is not to show any more: the user closed it, or a project window took its place.
    pub fn hide(&self) {
        self.lock().wanted = false;
    }

    /// There is no window: it could not be made, or it is gone.
    pub fn gone(&self) {
        let mut state = self.lock();
        state.wanted = false;
        state.window = Window::None;
    }

    /// Whether the window shows or will: the app goes on for it.
    pub fn wanted(&self) -> bool {
        self.lock().wanted
    }

    /// Whether the window is to show and its page is still not ready.
    pub fn late(&self) -> bool {
        let state = self.lock();
        state.wanted && state.window == Window::Coming
    }

    /// Why the window shows (a failed opening), for it to say once.
    pub fn take_error(&self) -> Option<api::Message> {
        self.lock().error.take()
    }
}

#[cfg(test)]
mod tests {
    use super::{Showing, Welcome};

    #[test]
    fn the_app_stays_while_the_welcome_window_is_on_its_way() {
        let welcome = Welcome::default();
        assert!(!welcome.wanted(), "an app started with a project");
        assert_eq!(welcome.show(None), Showing::Make);
        assert!(welcome.wanted(), "before its page is ready");
        assert!(welcome.late());
        assert!(welcome.ready());
        assert!(welcome.wanted() && !welcome.late());
        welcome.hide();
        assert!(!welcome.wanted(), "closed by the user");
        assert_eq!(welcome.show(None), Showing::Show, "without a new window");
    }

    #[test]
    fn the_welcome_window_is_made_once() {
        let welcome = Welcome::default();
        assert_eq!(welcome.show(None), Showing::Make);
        assert_eq!(welcome.show(None), Showing::Coming, "two projects close");
        welcome.gone();
        assert!(!welcome.wanted(), "it could not be made");
        assert_eq!(welcome.show(None), Showing::Make, "the next one may");
    }

    #[test]
    fn a_welcome_window_hidden_on_its_way_does_not_show() {
        let welcome = Welcome::default();
        welcome.show(None);
        welcome.hide();
        assert!(!welcome.late());
        assert!(!welcome.ready(), "a project window took its place");
        assert_eq!(welcome.show(None), Showing::Show);
    }

    #[test]
    fn the_welcome_window_says_why_it_shows_now() {
        let welcome = Welcome::default();
        welcome.show(Some(api::msg!("app-window-closing")));
        welcome.show(None);
        assert!(
            welcome.take_error().is_none(),
            "the failure of before is over"
        );
        welcome.show(Some(api::msg!("app-window-closing")));
        assert!(welcome.take_error().is_some());
        assert!(welcome.take_error().is_none(), "said once");
    }
}
