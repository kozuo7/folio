//! Folio core: the single source of planner rules shared by the desktop app and the `folio` CLI.
//!
//! Everything that reads or writes the planner goes through [`store::Store`]. The ICS parser
//! ([`ics`]) is pure and never touches the database; [`import`] turns parsed events into a
//! reviewable [`import::ImportPlan`] and applies it in exactly one SQLite transaction.

pub mod db;
pub mod error;
pub mod ics;
pub mod ids;
pub mod import;
pub mod model;
pub mod store;
pub mod time;

pub use error::{FolioError, Result};
pub use store::{Actor, Store};
