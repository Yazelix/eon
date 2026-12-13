//! Eon's benchmark harness (docs/DEVELOPMENT.md), a development tool outside
//! Eon's closure. Each suite writes its evidence under `--out`.

mod bundle;
pub mod child;
pub mod corpus;
mod environment;
pub mod floor;
pub mod frames;
pub mod gate;
pub mod headless;
pub mod installed;
mod isolation;
pub mod journey;
mod json;
mod kitten;
mod launcher;
pub mod memory;
pub mod orbit;
mod picture;
pub mod pressure;
pub mod proof_helper;
pub mod pty;
pub mod response;
mod result;
mod secondary;
mod sha256;
mod stats;
mod suite;
#[allow(unsafe_code, reason = "native process and counter APIs")]
mod sys;
pub mod terminals;
mod vtebench;
mod work;
pub mod writer;

/// Resolves the monotonic clock before anything is timed: rustix finds the
/// vDSO clock on its first use, so the bench pays that once at startup
/// rather than inside its first recorded stamp.
pub fn warm_clock() {
    environment::monotonic_ns();
}
