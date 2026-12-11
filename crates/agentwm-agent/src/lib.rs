//! The parts of agentwm's agent support that need no compositor: for now the action log,
//! which keeps what each agent did, in memory and in a file the user can read, and what the
//! programs an agent starts need for their accessibility tree.

pub mod access;
pub mod log;

pub use log::{ActionLog, entry_for, shorten};
