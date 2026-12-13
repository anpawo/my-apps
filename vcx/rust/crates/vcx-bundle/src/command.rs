//! The `vcx` command: a link to the installed app's binary (`vcx_cli::launcher` tells what that name does).

use crate::Outcome;
use crate::files::{make_folder, said};
use crate::places::{Places, program};

pub fn install(places: &Places) -> Outcome {
    let (command, target) = (&places.command, program(&places.installed, "vcx-rust"));
    if std::fs::read_link(command).is_ok_and(|current| current == target) {
        println!("vcx command: unchanged");
        return Ok(());
    }
    if let Some(folder) = command.parent() {
        make_folder(folder)?;
    }
    // By a rename: a process reading what stood there keeps it whole.
    let new = command.with_extension("new");
    let _ = std::fs::remove_file(&new);
    std::os::unix::fs::symlink(&target, &new).and_then(|()| std::fs::rename(&new, command)).map_err(|error| said("link", command, &error))?;
    println!("vcx command: installed in {}", command.display());
    Ok(())
}
