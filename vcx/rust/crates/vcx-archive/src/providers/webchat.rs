use super::{Found, History};
use crate::error::Result;
use std::fs::File;
use std::path::Path;

pub(super) struct Own;

impl History for Own {
    /// VCX runs its turns itself: the record holds them all.
    fn files(&self, _: &Path, _: &str, _: Option<&Path>) -> Result<Option<Found>> {
        Ok(None)
    }

    fn check_identity(&self, _: &mut File, _: &str) -> Result<()> {
        Ok(())
    }
}
