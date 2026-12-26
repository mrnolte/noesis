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
    /// Its page is ready, or had all the time it gets.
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

    /// The window is to show from now on, with `error` if an opening failed; one that its
    /// page has not read yet stays otherwise.
    pub fn show(&self, error: Option<api::Message>) -> Showing {
        let mut state = self.lock();
        state.wanted = true;
        if error.is_some() {
            state.error = error;
        }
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

    /// The window is not to show any more: the user closed it, or the app ends.
    pub fn hide(&self) {
        let mut state = self.lock();
        state.wanted = false;
        state.error = None;
    }

    /// The page of another window is ready; `project`: it is a project window, which takes the place of this one.
    /// Whether this one goes: not for a tool or editor window, whose project window is there already, and not before
    /// its page has the error it shows for.
    pub fn replaced(&self, project: bool) -> bool {
        let mut state = self.lock();
        let goes = project && state.error.is_none();
        if goes {
            state.wanted = false;
        }
        goes
    }

    /// There is no window: it could not be made, or it is gone.
    pub fn gone(&self) {
        let mut state = self.lock();
        state.wanted = false;
        state.error = None;
        state.window = Window::None;
    }

    /// Whether the window shows or will: the app goes on for it.
    pub fn wanted(&self) -> bool {
        self.lock().wanted
    }

    /// Its page had all the time it gets. Whether the window shows now without it, for the user to see and close; from
    /// here on it shows like one whose page is ready.
    pub fn late(&self) -> bool {
        let mut state = self.lock();
        let coming = state.window == Window::Coming;
        if coming {
            state.window = Window::Ready;
        }
        state.wanted && coming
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
        assert!(welcome.ready());
        assert!(!welcome.late());
        assert!(welcome.wanted());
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
    fn only_a_project_window_takes_the_place_of_the_welcome_window() {
        let welcome = Welcome::default();
        welcome.show(None);
        welcome.ready();
        assert!(!welcome.replaced(false), "a tool window came out");
        assert!(welcome.wanted());
        assert!(welcome.replaced(true));
        assert!(!welcome.wanted());
    }

    #[test]
    fn the_welcome_window_stays_until_its_error_is_read() {
        let welcome = Welcome::default();
        welcome.show(Some(api::msg!("app-window-closing")));
        assert!(!welcome.replaced(true), "before its page is ready");
        assert!(welcome.ready());
        assert!(!welcome.replaced(true), "before its page asked");
        welcome.show(None);
        assert!(welcome.take_error().is_some(), "another project closed");
        assert!(welcome.replaced(true));
        assert!(!welcome.wanted());
    }

    #[test]
    fn a_welcome_window_whose_page_never_reports_shows_each_time() {
        let welcome = Welcome::default();
        welcome.show(None);
        assert!(welcome.late(), "it shows without its page");
        assert!(!welcome.late(), "once");
        welcome.hide();
        assert_eq!(welcome.show(None), Showing::Show, "closed by the user");

        let welcome = Welcome::default();
        welcome.show(None);
        welcome.hide();
        assert!(!welcome.late(), "hidden when its time was over");
        assert_eq!(welcome.show(None), Showing::Show);
    }

    #[test]
    fn the_welcome_window_says_why_it_shows_now() {
        let welcome = Welcome::default();
        welcome.show(Some(api::msg!("app-window-closing")));
        welcome.hide();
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
