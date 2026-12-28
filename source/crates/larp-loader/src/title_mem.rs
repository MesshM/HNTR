//! What the guards against the title's crashes share (`pool_wait.rs`, `kind_lookup.rs`, `script_guard.rs`,
//! `script_null.rs`): the build they know, and reads that cannot fault, for the exception handler.
//!
//! From Suspect 3.0.1 (`parachute_guard.rs`, after VODKA 0.8.1), GPL-3.0-or-later. The parachute guard itself is
//! not here: the one call it knew is answered the same way by `script_null.rs`.

use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

pub(crate) const TITLE_HASH: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

pub(crate) fn read<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    read_into(address, &mut bytes).then_some(bytes)
}

/// Fills `bytes` from `address`, through the kernel, which refuses a page that cannot be read instead of faulting:
/// whether all of them were read.
pub(crate) fn read_into(address: usize, bytes: &mut [u8]) -> bool {
    let mut copied = 0;
    // SAFETY: the OS checks the source range. The destination is a live slice of that length.
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), address as *const _, bytes.as_mut_ptr().cast(), bytes.len(), &mut copied)
    };
    ok != 0 && copied == bytes.len()
}

pub(crate) fn word(base: usize, offset: usize) -> Option<usize> {
    Some(usize::from_le_bytes(read(base.checked_add(offset)?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_read_is_none_and_never_a_fault() {
        let words = [7usize, 9];
        assert_eq!(word(words.as_ptr() as usize, 8), Some(9));
        assert_eq!(word(0, 0x10), None);
        assert_eq!(word(usize::MAX, 8), None);
    }
}
