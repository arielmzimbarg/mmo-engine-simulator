//! Client and social front: presentation.
//!
//! First version: a read-only event-log viewer.
//! - [`money::format_money`]: integer cents to display text.
//! - [`render::Viewer`] / [`render::render_log`]: events as readable lines.
//! - [`cli::run`]: the `game-client <data-dir> [events-file]` command.
//!
//! Presentation code only: it reads game data and never changes game state.
//! See CLAUDE.md before adding anything.

pub mod cli;
pub mod money;
pub mod render;

pub use money::format_money;
pub use render::{Viewer, render_log};

/// Name of this front.
pub const FRONT: &str = "client";
