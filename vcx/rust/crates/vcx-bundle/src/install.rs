//! The built bundle put in place of the installed one, file by file.

use crate::files::{copy, listed, remove_empty_folders, replace, said, same};
use crate::places::{Places, program};
use crate::sign::{same_code, same_signature};
use crate::{Outcome, Parts};
use std::path::Path;

/// The programs an install changed.
#[derive(Default)]
pub struct Changed {
    pub worker: bool,
    pub app: bool,
}

pub fn bundle(parts: Parts, places: &Places) -> Outcome<Changed> {
    let (built, installed) = (&places.built, &places.installed);
    if !installed.is_dir() {
        copy(built, installed)?;
        println!("installed {}", installed.display());
        return Ok(Changed::default());
    }
    let pair = |name: &str| (program(built, name), program(installed, name));
    let (worker, app) = (pair("vcx-worker"), pair("vcx-rust"));
    let changed = Changed { worker: parts.worker && !same_signature(&worker.0, &worker.1), app: parts.app && !same_code(&app.0, &app.1) };
    let replaced = replace_files(built, installed)?;
    let state = |changed: bool| if changed { "replaced" } else { "unchanged" };
    if parts.worker {
        println!("worker: {}", state(changed.worker));
    }
    if parts.app {
        println!("app: {}", state(changed.app));
    }
    println!("{replaced} files replaced in {}", installed.display());
    Ok(changed)
}

fn replace_files(built: &Path, installed: &Path) -> Outcome<usize> {
    let files = listed(built)?;
    let mut differing: Vec<_> = files.iter().filter(|file| !same(&built.join(file), &installed.join(file))).collect();
    // A certificate's signature carries its signing time, so a program signed again differs with the same signature. When
    // that is all that differs, the installed bundle stays whole.
    if differing.iter().all(|file| same_signature(&built.join(file), &installed.join(file))) {
        differing.clear();
    }
    for file in &differing {
        replace(&built.join(file), &installed.join(file))?;
    }
    let stale: Vec<_> = listed(installed)?.into_iter().filter(|file| !files.contains(file)).collect();
    for file in &stale {
        std::fs::remove_file(installed.join(file)).map_err(|error| said("remove", file, &error))?;
    }
    remove_empty_folders(installed);
    let replaced = differing.len() + stale.len();
    if replaced > 0 {
        // Finder and LaunchServices read the bundle again when its folder changes.
        let folder = std::fs::File::open(installed).and_then(|folder| folder.set_modified(std::time::SystemTime::now()));
        folder.map_err(|error| said("touch", installed, &error))?;
    }
    Ok(replaced)
}
