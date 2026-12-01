//! A path for a test's Unix socket that every system the tests run on takes as the
//! address of a socket.

use std::path::{Path, PathBuf};

/// The longest path a socket address holds on every system the tests run on: macOS and
/// the BSDs keep 104 bytes for `sun_path`, the last of them for the closing NUL; Linux
/// keeps 108.
const LONGEST: usize = 103;

/// Where a socket goes when the directory for temporary files is too deep for one.
const SHORT_DIRECTORY: &str = "/tmp";

/// A fresh path for a socket named after `tag`: in the system's directory for temporary
/// files when the path fits a socket address, in `/tmp` when it does not, as on macOS,
/// whose `$TMPDIR` (`/var/folders/…/T/`) leaves too little of the 104 bytes for a UUID.
pub(crate) fn socket_path(tag: &str) -> PathBuf {
    socket_path_in(&std::env::temp_dir(), tag)
}

/// [`socket_path`] with `temporary` as the directory for temporary files.
///
/// # Panics
///
/// Panics if `tag` is so long that not even a path in `/tmp` fits a socket address.
fn socket_path_in(temporary: &Path, tag: &str) -> PathBuf {
    let name = format!("fvoci-{tag}-{}.sock", fvoci_model::new_id());
    let path = temporary.join(&name);
    if path.as_os_str().len() <= LONGEST {
        return path;
    }
    let path = Path::new(SHORT_DIRECTORY).join(name);
    assert!(
        path.as_os_str().len() <= LONGEST,
        "the socket tag {tag:?} is too long for a socket address: {}",
        path.display()
    );
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `$TMPDIR` is for a user on macOS: `/var/folders/`, two characters, thirty,
    /// and `T/`.
    const MACOS_TMPDIR: &str = "/var/folders/zz/zyxvpxvq6csfxvn_n0000000000000/T/";

    #[test]
    fn a_socket_under_a_deep_temporary_directory_goes_to_tmp() {
        // `fvoci-operator-<UUID>.sock` is 56 bytes, 105 with macOS's `$TMPDIR`.
        let path = socket_path_in(Path::new(MACOS_TMPDIR), "operator");
        assert!(path.starts_with(SHORT_DIRECTORY), "{}", path.display());
        assert!(
            path.as_os_str().len() <= LONGEST,
            "{} bytes: {}",
            path.as_os_str().len(),
            path.display()
        );
    }

    #[test]
    fn a_socket_under_a_shallow_temporary_directory_stays_there() {
        let directory = Path::new("/tmp/fvoci-tests");
        let path = socket_path_in(directory, "operator");
        assert!(path.starts_with(directory), "{}", path.display());
        assert_ne!(
            path,
            socket_path_in(directory, "operator"),
            "every path is fresh"
        );
    }
}
