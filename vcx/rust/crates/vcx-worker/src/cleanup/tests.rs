use super::docker::declared;
use super::sweeps::Scratch;
use super::*;

struct Tree(PathBuf);

impl Tree {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("vcx-sweep-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        Self(real(&root))
    }

    /// A file at `path`, it and its folders up to the tree last written `age` ago.
    fn file(&self, path: &str, age: Duration) -> PathBuf {
        let file = self.0.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        for written in file.ancestors().take_while(|folder| *folder != self.0) {
            File::open(written).unwrap().set_modified(SystemTime::now() - age).unwrap();
        }
        file
    }

    fn has(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const OLD: Duration = Duration::from_secs(2 * 24 * 3600);
const NEW: Duration = Duration::ZERO;
const ANY_SIZE: Scratch = Scratch { idle: DAY, least_kb: 0 };

#[test]
fn removes_idle_scratch_and_keeps_what_is_fresh_used_or_another_programs() {
    let tree = Tree::new();
    tree.file("stale/a/file", OLD);
    tree.file("fresh/a/file", NEW);
    tree.file("claude-501/file", OLD);
    tree.file("busy/file", OLD);
    let mut sweep = Sweep::default();

    sweep.temporary(&[(&tree.0, "")], &[tree.0.join("busy")], ANY_SIZE);

    assert!(!tree.has("stale"));
    assert!(tree.has("fresh/a/file") && tree.has("claude-501/file") && tree.has("busy/file"));
}

#[test]
fn keeps_small_scratch_unless_vcx_made_it() {
    let tree = Tree::new();
    tree.file("notes/file", OLD);
    tree.file("vcx-check/file", OLD);
    let mut sweep = Sweep::default();

    sweep.temporary(&[(&tree.0, "")], &[], sweeps::SCRATCH);

    assert!(tree.has("notes/file") && !tree.has("vcx-check"));
}

#[test]
fn sweeps_only_the_names_its_folder_is_given_for() {
    let tree = Tree::new();
    tree.file("tmp.abc/file", OLD);
    tree.file("other/file", OLD);
    let mut sweep = Sweep::default();

    sweep.temporary(&[(&tree.0, "tmp.")], &[], ANY_SIZE);

    assert!(!tree.has("tmp.abc") && tree.has("other/file"));
}

#[test]
fn a_dry_run_tells_what_it_would_free_and_removes_nothing() {
    let tree = Tree::new();
    tree.file("stale/file", OLD);
    let mut sweep = Sweep { dry: true, ..Sweep::default() };

    sweep.temporary(&[(&tree.0, "")], &[], ANY_SIZE);

    assert!(tree.has("stale/file"));
    assert!(sweep.lines()[0].contains(&format!("would free 0.00 GB {} (idle scratch)", tree.0.join("stale").display())), "{:?}", sweep.lines());
}

#[test]
fn removes_idle_incremental_caches_and_keeps_the_rest_of_the_build() {
    let tree = Tree::new();
    tree.file("crate/target/debug/incremental/old-1/s/f", OLD);
    tree.file("crate/target/debug/incremental/new-2/s/f", NEW);
    tree.file("crate/target/debug/deps/libx.rlib", OLD);
    tree.file("crate/target/CACHEDIR.TAG", OLD);
    tree.file("plain/target/debug/incremental/old-1/s/f", OLD);
    let mut sweep = Sweep::default();

    sweep.incremental(&tree.0, DAY);

    assert!(!tree.has("crate/target/debug/incremental/old-1"));
    assert!(tree.has("crate/target/debug/incremental/new-2/s/f") && tree.has("crate/target/debug/deps/libx.rlib"));
    assert!(tree.has("plain/target/debug/incremental/old-1/s/f"), "a target without Cargo's tag is someone else's folder");
}

fn git(folder: &Path, arguments: &[&str]) {
    let identity = ["-c", "user.name=vcx", "-c", "user.email=vcx@example.invalid"];
    assert!(Command::new(GIT).arg("-C").arg(folder).args(identity).args(arguments).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success());
}

#[test]
fn removes_the_idle_builds_of_another_worktree_only() {
    let week = Duration::from_secs(7 * 24 * 3600);
    let tree = Tree::new();
    tree.file("main/file", NEW);
    git(&tree.0.join("main"), &["init", "-q"]);
    git(&tree.0.join("main"), &["add", "."]);
    git(&tree.0.join("main"), &["commit", "-qm", "chore: start"]);
    git(&tree.0.join("main"), &["worktree", "add", "-q", "../other"]);
    tree.file("main/target/f", week);
    tree.file("other/target/f", week);
    tree.file("other/.build/f", NEW);
    let mut sweep = Sweep::default();

    sweep.worktrees(&tree.0.join("main"), &tree.0.join("main"), &[]);

    assert!(tree.has("main/target/f") && !tree.has("other/target") && tree.has("other/.build/f"));
}

#[test]
fn a_volume_is_declared_by_a_compose_file_here_or_on_a_recent_branch() {
    let tree = Tree::new();
    tree.file("docker-compose.yml", NEW);
    fs::write(tree.0.join("docker-compose.yml"), "volumes:\n  db-data-pg16:\n").unwrap();
    git(&tree.0, &["init", "-q"]);
    git(&tree.0, &["add", "."]);
    git(&tree.0, &["commit", "-qm", "chore: pg16"]);
    fs::write(tree.0.join("docker-compose.yml"), "volumes:\n  db-data-pg17:\n").unwrap();

    let found = ["db-data-pg17", "db-data-pg16", "db-data"].map(|volume| declared(volume, &tree.0));

    assert_eq!(found, [true, true, false]);
}

#[test]
fn sweeps_a_project_once_an_hour_unless_forced() {
    let tree = Tree::new();
    let ask = |force| throttled(&tree.0, "/work/project", force).unwrap();

    let asked = [ask(false), ask(false), ask(true)];

    assert_eq!(asked, [false, true, false]);
    assert!(tree.has("work_project"));
}

#[test]
fn a_second_run_leaves_while_the_first_holds_the_lock() {
    let tree = Tree::new();
    let lock = File::create(tree.0.join("lock")).unwrap();
    lock.lock().unwrap();

    let printed = sweep(&tree.0, &tree.0, &tree.0, true, true).unwrap();

    assert_eq!(printed, "");
}
