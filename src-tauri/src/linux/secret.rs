use std::fs::{Permissions, set_permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Linux has no keyring that is always there: file permissions protect it.
pub fn protect(plain: &[u8]) -> Option<Vec<u8>> {
    Some(plain.to_vec())
}

pub fn unprotect(sealed: &[u8]) -> Option<Vec<u8>> {
    Some(sealed.to_vec())
}

/// Keeps other users out. Used on the folder before anything is written.
pub fn restrict(path: &Path) {
    let _ = set_permissions(path, Permissions::from_mode(0o700));
}
