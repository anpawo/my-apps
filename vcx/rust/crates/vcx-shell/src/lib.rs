//! VCX windows use tao and a renderer selected at build time.
//! `vcx-shell` runs one window; `vcx-app` runs many over the same panes.

pub mod app;
pub mod bridge;
pub mod chart;
pub mod check;
pub mod composer;
pub mod front;
pub mod input;
pub mod link;
pub mod menu;
pub mod outbox;
pub mod pane;
pub mod run;
pub mod session;
mod renderer;
pub use renderer::snapshot;
pub mod summary;
pub mod todos;
pub mod template;
