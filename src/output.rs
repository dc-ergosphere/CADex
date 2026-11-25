//! Publish a fully staged directory without replacing a concurrent output.
use std::path::Path;

#[cfg(windows)]
pub fn publish_directory(stage: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(existing: *const u16, new: *const u16) -> i32;
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let destination = parent
        .canonicalize()?
        .join(dest.file_name().ok_or(std::io::ErrorKind::InvalidInput)?);
    let wide = |p: &Path| -> std::io::Result<Vec<u16>> {
        let mut raw = p.as_os_str().encode_wide().collect::<Vec<_>>();
        if raw.contains(&0) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        raw.push(0);
        Ok(raw)
    };
    let old = wide(&stage.canonicalize()?)?;
    let new = wide(&destination)?;
    // MoveFileW on the same volume atomically renames and fails if the
    // destination exists. Both NUL-terminated buffers live across the call.
    if unsafe { MoveFileW(old.as_ptr(), new.as_ptr()) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(any(target_os = "linux", target_os = "android", target_vendor = "apple"))]
pub fn publish_directory(stage: &Path, dest: &Path) -> std::io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(
        CWD,
        stage,
        CWD,
        dest,
        RenameFlags::NOREPLACE,
    )?)
}
#[cfg(not(any(
    windows,
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple"
)))]
pub fn publish_directory(_stage: &Path, _dest: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "No atomic no-replace directory rename on this platform",
    ))
}
