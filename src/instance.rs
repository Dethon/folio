//! Finding Folio's other windows, each of which is a process of its own.
//!
//! On Windows every Folio window carries a property that says which document
//! it shows. Any process can read it, and it goes with the window, so there
//! is nothing to keep in step or to clean up after a crash. Elsewhere a
//! program may not bring another's window forward, so this does nothing.

use std::path::Path;

use crate::file_id::FileId;

/// Brings forward a window that shows the file already, if there is one.
pub fn show(file: &Path) -> bool {
    crate::file_id::file_id(file).is_ok_and(platform::show)
}

/// Sets down which document a window shows, if any. `window` is its native
/// handle.
pub fn mark(window: isize, file: Option<FileId>) {
    platform::mark(window, file);
}

/// Whether another process has a Folio window open.
pub fn others() -> bool {
    platform::others()
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::hash::{DefaultHasher, Hash, Hasher};

    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetPropW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, SW_RESTORE,
        SetForegroundWindow, SetPropW, ShowWindowAsync,
    };
    use windows::core::{BOOL, PCWSTR, w};

    use super::FileId;

    const PROPERTY: PCWSTR = w!("Folio.Document");

    /// What the property holds for a window without a document. It cannot
    /// be 0, which is what a window without the property reads as.
    const NO_DOCUMENT: isize = 1;

    fn tag(file: FileId) -> isize {
        let mut hasher = DefaultHasher::new();

        file.hash(&mut hasher);
        // Neither 0 nor `NO_DOCUMENT`.
        hasher.finish() as isize | 2
    }

    /// The first window, from the front, whose property is as wanted.
    fn find(mut wanted: impl FnMut(HWND, isize) -> bool) -> Option<HWND> {
        struct Search<'a> {
            wanted: &'a mut dyn FnMut(HWND, isize) -> bool,
            found: Option<HWND>,
        }

        unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
            // `EnumWindows` passes on what it is given below, and is done
            // with it by the time it returns.
            let search = unsafe { &mut *(search.0 as *mut Search<'_>) };
            let property = unsafe { GetPropW(window, PROPERTY) }.0 as isize;

            if property != 0 && (search.wanted)(window, property) {
                search.found = Some(window);
            }

            search.found.is_none().into()
        }

        let mut search = Search {
            wanted: &mut wanted,
            found: None,
        };

        // Being stopped early counts as failing, so the result says nothing.
        unsafe {
            let _ = EnumWindows(Some(visit), LPARAM(&raw mut search as isize));
        }

        search.found
    }

    pub fn show(file: FileId) -> bool {
        let tag = tag(file);

        // One that no longer responds is no use to anyone.
        let found =
            find(|window, shown| shown == tag && !unsafe { IsHungAppWindow(window) }.as_bool());

        if let Some(window) = found {
            unsafe {
                if IsIconic(window).as_bool() {
                    let _ = ShowWindowAsync(window, SW_RESTORE);
                }

                // Allowed, as whoever asked for the file has just started
                // this process.
                let _ = SetForegroundWindow(window);
            }
        }

        found.is_some()
    }

    pub fn mark(window: isize, file: Option<FileId>) {
        if window != 0 {
            let value = HANDLE(file.map_or(NO_DOCUMENT, tag) as *mut c_void);

            unsafe {
                let _ = SetPropW(HWND(window as *mut c_void), PROPERTY, Some(value));
            }
        }
    }

    pub fn others() -> bool {
        let own = unsafe { GetCurrentProcessId() };

        find(|window, _| {
            let mut process = 0;

            unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
            process != own
        })
        .is_some()
    }

    #[cfg(test)]
    mod tests {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
        };

        use super::*;

        #[test]
        fn a_window_is_found_by_its_document() {
            // Never shown.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    PCWSTR::null(),
                    WS_POPUP,
                    0,
                    0,
                    10,
                    10,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("create window");

            let (first, second) = ((u64::MAX, 1), (u64::MAX, 2));
            let shows = |file| find(|found, shown| found == window && shown == tag(file)).is_some();

            assert!(!shows(first));

            mark(window.0 as isize, Some(first));
            assert!(shows(first) && !shows(second));

            mark(window.0 as isize, Some(second));
            assert!(shows(second) && !shows(first));

            mark(window.0 as isize, None);
            assert!(!shows(first) && !shows(second));
            assert!(find(|found, _| found == window).is_some());

            unsafe { DestroyWindow(window) }.expect("destroy window");
            assert!(find(|found, _| found == window).is_none());
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::FileId;

    pub fn show(_file: FileId) -> bool {
        false
    }

    pub fn mark(_window: isize, _file: Option<FileId>) {}

    pub fn others() -> bool {
        false
    }
}
