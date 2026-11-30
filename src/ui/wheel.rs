//! How far a notch of the mouse wheel scrolls.

/// What a notch scrolls, in logical pixels, set to [`DEFAULT_LINES`].
pub const NOTCH: f32 = 56.0;

/// The lines a notch scrolls unless the user has chosen otherwise.
const DEFAULT_LINES: u32 = 3;

/// The system's setting for a screenful at a time.
const SCREENFUL: u32 = u32::MAX;

/// Kept in view when scrolling by a screenful.
const OVERLAP: f32 = 40.0;

/// The distance a notch scrolls a view of the given height, as the user has
/// set up the mouse.
pub fn notch(height: f32) -> f32 {
    distance(lines(), height)
}

/// A screenful, less what is kept of the last one.
pub fn screenful(height: f32) -> f32 {
    (height - OVERLAP).max(OVERLAP)
}

fn distance(lines: u32, height: f32) -> f32 {
    match lines {
        SCREENFUL => screenful(height),
        lines => (NOTCH * lines as f32 / DEFAULT_LINES as f32).min(screenful(height)),
    }
}

/// Asked each time, so a change applies at once. It is only a read of memory
/// the system shares with every program.
#[cfg(windows)]
fn lines() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETWHEELSCROLLLINES, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut lines = DEFAULT_LINES;

    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            Some((&raw mut lines).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };

    asked.map_or(DEFAULT_LINES, |()| lines)
}

/// Elsewhere the setting, where there is one, has been applied already.
#[cfg(not(windows))]
fn lines() -> u32 {
    DEFAULT_LINES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_scrolls_what_the_user_chose() {
        assert_eq!(distance(DEFAULT_LINES, 800.0), NOTCH);
        assert_eq!(distance(6, 800.0), 2.0 * NOTCH);
        assert_eq!(distance(0, 800.0), 0.0);

        // However many lines, nothing is skipped.
        assert_eq!(distance(SCREENFUL, 800.0), 760.0);
        assert_eq!(distance(100, 800.0), 760.0);
    }
}
