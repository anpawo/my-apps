//! Where Claude keeps a conversation, so a process can `--resume` it.

use std::path::{Path, PathBuf};

/// Whether Claude keeps a transcript of this conversation, so the process can `--resume` it. A closed session's
/// transcript of the default profile is deleted once his chats archive (my-setup's `macos/dream/chats.py`) holds it
/// exact, so it is written back first, into the folder Claude reads for `cwd`: the archive's own path is where the
/// session first ran, which a moved project no longer is (29/11: ~/self/trading became ~/self/money/trading).
pub(super) fn saved(id: &str, config: &Path, cwd: &str, restore: bool) -> bool {
    if restore {
        let archive = Path::new(&std::env::var("HOME").unwrap_or_default()).join("self/my-setup/macos/dream/chats.py");
        let _ = std::process::Command::new("/usr/bin/python3").arg("-I").arg(archive).args(["restore", id]).arg(transcript(config, cwd, id))
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
    std::fs::read_dir(config.join("projects")).into_iter().flatten().flatten().any(|project| project.path().join(format!("{id}.jsonl")).exists())
}

/// Claude keeps a folder's sessions under `projects/` in the folder's path with each character but a letter or digit
/// as a dash.
fn transcript(config: &Path, cwd: &str, id: &str) -> PathBuf {
    let folder: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    config.join("projects").join(folder).join(format!("{id}.jsonl"))
}

/// Claude resumes only the sessions kept under the folder it starts in, so a session whose folder is gone has its
/// transcript copied under the folder it starts in instead; a copy already there is the newer one and stays.
pub(super) fn carry(config: &Path, cwd: &str, folder: &Path, id: &str) {
    let (from, to) = (transcript(config, cwd, id), transcript(config, &folder.to_string_lossy(), id));
    if from != to && from.exists() && !to.exists() {
        let _ = to.parent().map(std::fs::create_dir_all);
        let _ = std::fs::copy(from, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_whose_folder_is_gone_resumes_from_the_closest_folder_still_there() {
        let root = std::env::temp_dir().join(format!("vcx-carry-{}", std::process::id()));
        let (config, gone) = (root.join("config"), root.join("work/deleted/app"));
        std::fs::create_dir_all(root.join("work")).unwrap();
        let saved = transcript(&config, &gone.to_string_lossy(), "s1");
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(&saved, "conversation").unwrap();

        let folder = crate::process::standing(&gone);
        carry(&config, &gone.to_string_lossy(), folder, "s1");

        assert_eq!(folder, root.join("work"));
        assert_eq!(std::fs::read_to_string(transcript(&config, &folder.to_string_lossy(), "s1")).unwrap(), "conversation");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_transcript_goes_into_the_project_folder_claude_reads_for_the_working_directory() {
        let config = Path::new("/Users/mr/.claude");

        let path = transcript(config, "/Users/mr/.paperclip/money/trading", "68cb1430");

        assert_eq!(path, Path::new("/Users/mr/.claude/projects/-Users-mr--paperclip-money-trading/68cb1430.jsonl"));
    }
}
