//! The settings, and the announcement of a new version.

use iced::widget::{button, column, container, mouse_area, row, space, text, toggler};
use iced::{Center, Element, Fill, mouse};

use super::icon::Icon;
use super::{strong, theme, tool};
use crate::app::{App, Message};
use crate::store::PLACES_LIMIT;
use crate::ui::theme::Palette;
use crate::update::{Available, Version};

const WIDTH: f32 = 360.0;

/// The settings, floating over the top right of the page view.
pub fn panel(app: &App) -> Element<'_, Message> {
    let palette = app.palette;
    let settings = &app.settings;
    let updates = &app.updates;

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

    let (status, action) = match &updates.available {
        _ if updates.checking => ("Checking for updates…".to_owned(), None),
        Some(available) => (announce(available), Some(install(app, available))),
        None => (
            updates
                .status
                .clone()
                .unwrap_or_else(|| format!("Folio {}", Version::current())),
            Some(quiet(palette, "Check now", Some(Message::CheckNow))),
        ),
    };

    let updates = column![
        switch(
            palette,
            "Check for updates once a day",
            settings.check_for_updates,
            Message::CheckForUpdates,
        ),
        row![note(palette, status)]
            .push(action)
            .spacing(12)
            .align_y(Center),
    ]
    .spacing(8);

    popover(
        palette,
        column![header, places, rule(palette), updates]
            .spacing(12)
            .width(WIDTH)
            .into(),
    )
}

/// Says that there is a new version, until it is installed or dismissed.
pub fn announcement(app: &App) -> Option<Element<'_, Message>> {
    let palette = app.palette;
    let updates = &app.updates;

    // The settings say the same.
    let available = updates
        .available
        .as_ref()
        .filter(|_| updates.announced && !app.settings_open)?;

    let notes = available
        .installer
        .is_some()
        .then(|| quiet(palette, "What's new", Some(Message::OpenReleasePage)));

    Some(popover(
        palette,
        row![text(announce(available)).size(theme::TEXT)]
            .push(notes)
            .push(install(app, available))
            .push(tool(
                palette,
                Icon::Close,
                "Not now",
                Some(Message::DismissUpdate),
                false,
            ))
            .spacing(8)
            .align_y(Center)
            .into(),
    ))
}

fn announce(available: &Available) -> String {
    let version = available.version;

    if available.installer.is_some() {
        format!("Folio {version} is ready to install.")
    } else {
        format!("Folio {version} is available.")
    }
}

/// Installs the new version, or where Folio cannot, opens its page.
fn install<'a>(app: &App, available: &Available) -> Element<'a, Message> {
    let palette = app.palette;

    let (label, message) = if available.installer.is_none() {
        ("Download", Some(Message::OpenReleasePage))
    } else {
        // Quitting would cut off an export or a print.
        (
            "Restart to update",
            (!app.is_working()).then_some(Message::InstallUpdate),
        )
    };

    button(text(label).size(theme::TEXT_SMALL).font(strong()))
        .padding([5, 10])
        .on_press_maybe(message)
        .style(move |_, status| theme::primary_button(palette, status))
        .into()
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

fn rule<'a>(palette: Palette) -> Element<'a, Message> {
    container(space().width(Fill).height(1))
        .style(move |_| theme::rule(palette))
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

#[cfg(test)]
mod tests {
    use iced::Size;

    use super::*;
    use crate::app::Options;

    /// What clicking on a text anywhere in the window does.
    fn click(app: &App, label: &str) -> Vec<String> {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(1180.0, 840.0),
            app.view(),
        );

        ui.click(label).expect("it is there to click on");
        ui.into_messages()
            .map(|message| format!("{message:?}"))
            .collect()
    }

    #[test]
    fn buttons_do_what_they_say() {
        let (mut app, _) = App::boot(Options::default());

        app.updates.announced = true;
        app.updates.available = Some(Available {
            version: "999.0.0".parse().unwrap(),
            installer: None,
        });
        assert_eq!(click(&app, "Download"), ["OpenReleasePage"]);

        app.updates.available = Some(Available {
            version: "999.0.0".parse().unwrap(),
            installer: Some("setup.exe".into()),
        });
        assert_eq!(click(&app, "What's new"), ["OpenReleasePage"]);
        assert_eq!(click(&app, "Restart to update"), ["InstallUpdate"]);

        // The settings offer it too, in place of the announcement.
        app.settings_open = true;
        assert_eq!(click(&app, "Restart to update"), ["InstallUpdate"]);
        assert_eq!(click(&app, "Clear"), ["ForgetPlaces"]);

        // Not while there is work it would cut off.
        app.toast = Some(crate::app::Toast {
            text: "Printing…".into(),
            tone: crate::app::Tone::Info,
            expires: None,
            progress: Some(0.5),
        });
        assert!(click(&app, "Restart to update").is_empty());

        app.updates.available = None;
        assert_eq!(click(&app, "Check now"), ["CheckNow"]);
    }
}
