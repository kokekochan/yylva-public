use std::io::{self, Write};
use std::path::Path;

/// Replace a private file through a new file in the same directory. The caller
/// must supply an existing, trusted parent directory. Do not follow a symlink
/// at the destination or leave a predictable scratch name on error.
pub fn replace_private_file(path: &Path, content: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .ok_or_else(|| io::Error::other("a private parent directory is required"))?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("invalid private parent directory"));
    }
    let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
    temporary.write_all(content)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|error| error.error)?;
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn private_file_replaces_the_link_itself_and_cleans_up_failed_writes() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other");
        fs::write(&other, "original").unwrap();
        let path = dir.path().join("snapshot");
        symlink(&other, &path).unwrap();
        replace_private_file(&path, b"first").unwrap();
        replace_private_file(&path, b"second").unwrap();
        assert_eq!(fs::read(&other).unwrap(), b"original");
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        let invalid = dir.path().join("existing");
        fs::create_dir(&invalid).unwrap();
        assert!(replace_private_file(&invalid, b"private").is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 3);
        let alias = dir.path().join("alias");
        symlink(&invalid, &alias).unwrap();
        assert!(replace_private_file(&alias.join("output"), b"private").is_err());
        assert!(!invalid.join("output").exists());
    }
}
