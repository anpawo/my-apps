use crate::front;
use crate::pane::Emit;
use crate::template::Store;
use serde_json::Value;
use std::sync::Arc;
use tao::window::Window;

#[cfg(all(feature = "webkit", feature = "webstone"))]
compile_error!("Select one renderer. For Webstone build with --no-default-features --features webstone.");
#[cfg(not(any(feature = "webkit", feature = "webstone")))]
compile_error!("Select webkit or webstone.");

#[cfg(feature = "webkit")]
mod webkit;
#[cfg(feature = "webkit")]
pub use webkit::WebView;
#[cfg(feature = "webkit")]
pub mod snapshot;

#[cfg(feature = "webstone")]
mod webstone;
#[cfg(feature = "webstone")]
pub use webstone::{WebView, snapshot};

pub(crate) trait Renderer: Sized {
    const NAME: &'static str;
    fn attach(window: &Window, store: &Arc<Store>, emit: &Emit, titlebar: f64) -> Result<Self, String>;
    fn watch_key(&self) -> Option<front::Watch>;
    fn push_chart(&self, update: &crate::chart::Update) -> Result<(), String>;
    fn query(&self, script: &str, then: impl Fn(String) + Send + 'static) -> Result<(), String>;
    fn receive(&self, message: &Value) -> Result<(), String>;
    fn restyle(&self, version: u64) -> Result<(), String>;
    fn reload_page(&self, load: u64) -> Result<(), String>;
    /// Stops drawing the page while `resting`, its scripts running on, or draws it again.
    fn rest(&self, resting: bool);
}
