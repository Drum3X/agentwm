//! The parts of agentwm's agent support that need no compositor: for now the action log,
//! which keeps what each agent did, in memory and in a file the user can read.

pub mod log;

pub use log::{ActionLog, entry_for, shorten};
