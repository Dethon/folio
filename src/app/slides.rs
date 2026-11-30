//! Showing the document as slides: a page at a time, over the whole screen.

use iced::keyboard::{self, Key, key::Named};
use iced::window;
use iced::{Point, Task};

use super::{App, Message};

impl App {
    /// Starts at `page`, over the whole screen.
    pub(super) fn start_slides(&mut self, page: u32) -> Task<Message> {
        if self.document().is_none() || self.viewer.slide().is_some() {
            return Task::none();
        }

        self.settings_open = false;
        self.turned = 0.0;
        self.viewer.start_slides(page);

        set_mode(window::Mode::Fullscreen)
    }

    /// Goes back to reading, in a window as it was before.
    pub(super) fn end_slides(&mut self) -> Task<Message> {
        if self.viewer.slide().is_none() {
            return Task::none();
        }

        self.viewer.end_slides();

        leave_full_screen().chain(self.sidebar.restore_scroll())
    }

    /// Follows a link, or anywhere else moves on.
    pub(super) fn slide_pressed(&mut self, at: Point) {
        match self.viewer.link_at(at).map(|link| link.target.clone()) {
            Some(target) => self.follow(target),
            None => self.viewer.step_slide(1),
        }
    }

    /// Moves a slide for each notch of the wheel. A touchpad reports small
    /// parts of one, so they are added up.
    pub(super) fn slide_turned(&mut self, notches: f32) {
        // Turning back starts counting afresh.
        if self.turned * notches < 0.0 {
            self.turned = 0.0;
        }

        self.turned += notches;

        if self.turned.abs() >= 1.0 {
            self.viewer.step_slide(self.turned.signum() as i32);
            self.turned = 0.0;
        }
    }

    pub(super) fn slide_key_pressed(
        &mut self,
        key: Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        match key.as_ref() {
            Key::Named(Named::F5) => return self.end_slides(),
            Key::Named(Named::Space) if modifiers.shift() => self.viewer.step_slide(-1),
            Key::Named(
                Named::ArrowRight
                | Named::ArrowDown
                | Named::PageDown
                | Named::Space
                | Named::Enter,
            ) => self.viewer.step_slide(1),
            Key::Named(Named::ArrowLeft | Named::ArrowUp | Named::PageUp | Named::Backspace) => {
                self.viewer.step_slide(-1)
            }
            Key::Named(Named::Home) => self.viewer.go_to_page(0),
            Key::Named(Named::End) => self.viewer.go_to_page(u32::MAX),
            _ => {}
        }

        Task::none()
    }
}

pub(super) fn leave_full_screen() -> Task<Message> {
    set_mode(window::Mode::Windowed)
}

fn set_mode(mode: window::Mode) -> Task<Message> {
    window::oldest().and_then(move |id| window::set_mode(id, mode))
}
