//! Client and social front: presentation.
//!
//! First version: a read-only event-log viewer.
//! - [`money::format_money`]: integer cents to display text.
//! - [`render::Viewer`] / [`render::render_log`]: events as readable lines.
//!
//! Presentation code only: it reads game data and never changes game state.
//! See CLAUDE.md before adding anything.

pub mod money;
pub mod render;

pub use money::format_money;
pub use render::{Viewer, render_log};

/// Name of this front.
pub const FRONT: &str = "client";
