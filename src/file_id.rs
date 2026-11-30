//! Telling files apart, whatever names they go by.

use std::path::Path;

/// The volume a file is on, and its number there.
pub type FileId = (u64, u64);

/// Whether two paths lead to one existing file. Comparing the paths, even
/// resolved, would not do: a hard link is the same file under another name,
/// and writing to it writes to the document.
pub fn same_file(a: &Path, b: &Path) -> bool {
    match (file_id(a), file_id(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(unix)]
pub fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::unix::fs::MetadataExt;

    path.metadata().map(|file| (file.dev(), file.ino()))
}

#[cfg(windows)]
pub fn file_id(path: &Path) -> std::io::Result<FileId> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    // Asking for no access to the contents, it opens whoever else has it.
    let file = std::fs::OpenOptions::new().access_mode(0).open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();

    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;

    Ok((
        info.dwVolumeSerialNumber.into(),
        u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
    ))
}
