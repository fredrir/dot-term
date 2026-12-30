#![allow(clippy::single_range_in_vec_init)]

mod client;
mod layout;
mod screen;
mod style;

pub use client::{Key, Modifiers, MuxClient, MuxError, MuxEvent, PaneSummary};
pub use screen::{Cursor, Position, Selection, Snapshot};
pub use style::{Row, Run};

uniffi::setup_scaffolding!();
