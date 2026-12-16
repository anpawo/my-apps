//! The bundle, built and signed under `dist`.

use crate::files::{copy, make_folder, remove_folder, run, said};
use crate::places::{Places, program};
use crate::{Outcome, Parts, sign};
use std::path::Path;
use std::process::Command;

const INFO: &str = include_str!("../Info.plist");
/// macOS shows a localized display name only while the file name matches the plist's `CFBundleDisplayName`.
const SHOWN: &str = include_str!("../InfoPlist.strings");

pub fn bundle(install: bool, parts: Parts, places: &Places) -> Outcome {
    compile(parts, places)?;
    let built = &places.built;
    remove_folder(built)?;
    if install && parts.worker != parts.app {
        // The part not named stays as installed, so the bundle is sealed over it unchanged.
        copy(&places.installed, built)?;
    }
    let identity = sign::identity();
    if parts.worker {
        let worker = program(built, "vcx-worker");
        copy(&places.workspace.join("target/release/vcx-worker"), &worker)?;
        sign::sign(identity, &worker)?;
    }
    if parts.app {
        copy(&places.workspace.join("target/release/vcx-rust"), &program(built, "vcx-rust"))?;
        resources(places)?;
    }
    sign::sign(identity, built)
}

/// Cargo unifies features across the packages it is given: a worker built without the app is another binary, which would
/// replace an unchanged part. Both packages are always given, and `--bin` picks what is built.
fn compile(parts: Parts, places: &Places) -> Outcome {
    let queue = vcx_config::homes::home_directory().join(".local/bin/build-stack");
    let mut command = match queue.is_file() {
        true => Command::new(queue),
        false => Command::new("/usr/bin/env"),
    };
    command.args(["cargo", "build", "--release", "-j", "2", "-p", "vcx-worker", "-p", "vcx-app"]);
    command.args(places.edition.cargo);
    for (named, name) in [(parts.worker, "vcx-worker"), (parts.app, "vcx-rust")] {
        if named {
            command.args(["--bin", name]);
        }
    }
    run(command.current_dir(&places.workspace))
}

fn resources(places: &Places) -> Outcome {
    let contents = places.built.join("Contents");
    let resources = contents.join("Resources");
    remove_folder(&resources)?;
    copy(&places.template(), &resources.join("template"))?;
    copy(&places.workspace.join("VCX.icns"), &resources.join("VCX.icns"))?;
    make_folder(&resources.join("en.lproj"))?;
    let edition = &places.edition;
    if edition.local_command {
        let bin = resources.join("bin");
        make_folder(&bin)?;
        let command = bin.join("vcx");
        std::os::unix::fs::symlink("../../MacOS/vcx-rust", &command).map_err(|error| said("link", &command, &error))?;
    }
    let info = INFO.replace("{version}", env!("CARGO_PKG_VERSION")).replace("{bundle}", edition.name)
        .replace("{shown}", edition.shown).replace("{identifier}", edition.identifier)
        .replace("    <!-- environment -->\n", edition.environment);
    write(&resources.join("en.lproj/InfoPlist.strings"), &SHOWN.replace("{shown}", edition.shown))?;
    write(&contents.join("Info.plist"), &info)
}

fn write(path: &Path, text: &str) -> Outcome {
    std::fs::write(path, text).map_err(|error| said("write", path, &error))
}
