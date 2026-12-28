//! These tests delete, move and rename for real, so they refuse to run with an administrator's powers: a mistake in the
//! code under test must not be able to touch anything but its own temporary folder. Use `files/test.sh`.
pub fn ordinary_account() {
    assert_ne!(zima_files_engine::sys::euid(), 0, "run these tests as an ordinary account: files/test.sh does it for you");
}
