//! Open the entire path relative to pinned directories. Never validate the
//! name and then reopen an unchecked replacement, even for the secret file.
use std::{fs::File, io, path::Path};

#[cfg(unix)]
pub(super) fn directory(path: &Path, create: bool) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, mkdirat, open, openat};
    use rustix::io::Errno;
    use std::path::Component;

    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(io::Error::other("expected an absolute directory"));
    }
    let mut dir = open("/", flags, Mode::empty())?;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(io::Error::other("invalid directory component"));
        };
        dir = match openat(&dir, name, flags, Mode::empty()) {
            Err(Errno::NOENT) if create => {
                match mkdirat(&dir, name, Mode::from_raw_mode(0o700)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(error) => return Err(error.into()),
                }
                openat(&dir, name, flags, Mode::empty())?
            }
            result => result?,
        };
    }
    Ok(File::from(dir))
}

#[cfg(unix)]
pub(super) fn regular(dir: &File, name: &str) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, openat};
    use std::os::unix::fs::MetadataExt;
    let flags =
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY;
    let file = File::from(openat(dir, name, flags, Mode::empty())?);
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(io::Error::other("expected an unaliased regular file"));
    }
    Ok(file)
}

#[cfg(not(unix))]
pub(super) fn directory(_: &Path, _: bool) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(unix))]
pub(super) fn regular(_: &File, _: &str) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}
