//! The page folder the running app reads.

use crate::Outcome;
use crate::files::{copy, listed, said, same};
use crate::places::Places;

/// Whether the folder was made by this install.
pub fn install(places: &Places) -> Outcome<bool> {
    let (template, page) = (places.template(), &places.page);
    let first = !page.is_dir();
    let files = listed(&template)?;
    if !first && listed(page)? == files && files.iter().all(|file| same(&template.join(file), &page.join(file))) {
        println!("page: unchanged");
        return Ok(false);
    }
    // One copy writes every file well inside the windows' settle before a reload.
    copy(&template, page)?;
    for stale in listed(page)?.iter().filter(|file| !files.contains(file)) {
        std::fs::remove_file(page.join(stale)).map_err(|error| said("remove", stale, &error))?;
    }
    println!("page: installed in {}", page.display());
    Ok(first)
}
