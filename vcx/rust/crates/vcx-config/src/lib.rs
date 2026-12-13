//! What the VCX app, its worker and its command line stand on: the folders, his settings and the processes they
//! name.

pub mod history;
pub mod homes;
pub mod json;
pub mod process;
pub mod provider;
pub mod settings;
pub mod ticket;
pub mod usage;

pub use homes::{Homes, WorkerHomes, private_folder, write_private};
pub use json::{Document, Json, Style};
pub use provider::Provider;
pub use settings::{Account, Settings, SettingsFile};
