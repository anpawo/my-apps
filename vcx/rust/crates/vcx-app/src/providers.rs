//! One module per provider (`providers/<name>.rs`), with what the app itself reads of it. A provider of
//! `each_provider!` without its module does not build.

use crate::quota::Quota;
use vcx_config::{Provider, each_provider};

macro_rules! quotas {
    ($($(#[$attribute:meta])* $variant:ident => $module:ident),+ $(,)?) => {
        $(pub(crate) mod $module;)+

        pub(crate) fn of(provider: Provider) -> &'static dyn Quota {
            match provider {
                $(Provider::$variant => &$module::Own),+
            }
        }
    };
}

each_provider!(quotas);

/// What every website's provider shares.
mod website;
