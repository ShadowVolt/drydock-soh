// SPDX-License-Identifier: MIT
//! Refusals (format/errors.ts). The error itself is wire.rs's `SohError`, whose `suggest` is the TypeScript core's
//! `Suggestion` as a wire value.

use crate::boundary::room_for;
pub use crate::wire::SohError;

/// The kind of a refusal by the game's blueprint v2 encoder (format/face-list-v2.ts FaceListV2Error, a SohError there
/// by inheritance): its size check then counts the old figure.
pub const FACE_LIST_V2_ERROR: &str = "FaceListV2Error";

/// A file whose content doesn't fit in the module's memory, or that would take many times its own size of it.
#[cold]
pub fn too_large() -> SohError {
    SohError::new("this file needs more memory than Drydock can give it")
}

/// Refuses when there is no room for `n` bytes, and then `later` more (boundary.rs `room_for`).
pub fn room(n: usize, later: usize) -> Result<(), SohError> {
    if room_for(n, later) { Ok(()) } else { Err(too_large()) }
}

/// `f()`, or `fallback` when it refuses (a body that doesn't decode); a fault of the call is passed on.
pub fn guarded<T>(f: impl FnOnce() -> Result<T, SohError>, fallback: T) -> Result<T, SohError> {
    match f() {
        Err(e) if e.kind == "SohError" || e.kind == FACE_LIST_V2_ERROR => Ok(fallback),
        r => r,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_gives_the_fallback_and_a_fault_does_not() {
        assert_eq!(guarded(|| Ok(1), 2), Ok(1));
        assert_eq!(guarded(|| Err(SohError::new("no")), 2), Ok(2));
        assert_eq!(guarded(|| Err(SohError { kind: FACE_LIST_V2_ERROR, message: String::new(), suggest: None, edit: None, no_room: None }), 2), Ok(2));
        assert_eq!(guarded(|| Err(SohError::arg("wrong")), 2).unwrap_err().kind, "ArgError");
    }
}
