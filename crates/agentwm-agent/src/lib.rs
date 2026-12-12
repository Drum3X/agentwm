//! The parts of agentwm's agent support that need no compositor: the action log, which keeps
//! what each agent did, in memory and in a file the user can read; what the programs an agent
//! starts need for their accessibility tree; the permissions agents ask the user for; and
//! replays of their sessions.

pub mod access;
pub mod events;
pub mod log;
pub mod permissions;
pub mod replay;

pub use log::{ActionLog, entry_for, shorten};
