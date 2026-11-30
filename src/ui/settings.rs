//! The settings.

use iced::widget::{button, column, container, mouse_area, row, space, text, toggler};
use iced::{Center, Element, Fill, mouse};

use super::icon::Icon;
use super::{strong, theme, tool};
use crate::app::{App, Message};
use crate::store::PLACES_LIMIT;
use crate::ui::theme::Palette;

const WIDTH: f32 = 360.0;

/// The settings, floating over the top right of the page view.
pub fn panel(app: &App) -> Element<'_, Message> {
    let palette = app.palette;
    let settings = &app.settings;

    let header = row![
        text("Settings").size(theme::TEXT).font(strong()),
        space().width(Fill),
        tool(
            palette,
            Icon::Close,
            "Close  Esc",
            Some(Message::Escape),
            false
        ),
    ]
    .align_y(Center);

    let places = column![
        switch(
            palette,
            "Reopen documents where I left off",
            settings.remember_places,
            Message::RememberPlaces,
        ),
        row![
            note(
                palette,
                format!(
                    "The paths of the last {PLACES_LIMIT}, and your place in each, \
                     are kept on this computer only."
                )
            ),
            quiet(palette, "Clear", Some(Message::ForgetPlaces)),
        ]
        .spacing(12)
        .align_y(Center),
    ]
    .spacing(8);

    popover(
        palette,
        column![header, places].spacing(12).width(WIDTH).into(),
    )
}

fn switch<'a>(
    palette: Palette,
    label: &'a str,
    on: bool,
    message: fn(bool) -> Message,
) -> Element<'a, Message> {
    row![
        text(label).size(theme::TEXT).width(Fill),
        toggler(on)
            .size(18)
            .on_toggle(message)
            .style(move |_, status| theme::switch(palette, status)),
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}

fn note<'a>(palette: Palette, note: String) -> Element<'a, Message> {
    text(note)
        .size(theme::TEXT_SMALL)
        .color(palette.muted)
        .width(Fill)
        .into()
}

fn quiet<'a>(palette: Palette, label: &'a str, message: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(theme::TEXT_SMALL))
        .padding([5, 10])
        .on_press_maybe(message)
        .style(move |_, status| theme::quiet_button(palette, status))
        .into()
}

/// A floating surface. Clicks on it stay off the page beneath.
fn popover(palette: Palette, content: Element<'_, Message>) -> Element<'_, Message> {
    mouse_area(
        container(content)
            .padding([10, 14])
            .style(move |_| theme::popover(palette)),
    )
    .interaction(mouse::Interaction::Idle)
    .into()
}
