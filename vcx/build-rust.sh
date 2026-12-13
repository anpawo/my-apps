#!/usr/bin/env bash
# Builds VCX as "VCX Rust.app". Nothing here launches it. Its worker ships beside it (Contents/MacOS/vcx-worker), which
# the app starts unless settings.json's "worker" names another.
#
# --install [page] [worker] [app] upgrades the named parts of ~/Applications/VCX Rust.app, all three when none is
# named, each without rebuilding or restarting the others:
#   page    the template folder, copied outside the signed bundle (`Homes::page` in vcx-config), which the running
#           app's windows reload live; no cargo at all.
#   worker  vcx-worker, built and replaced; only the running workers get SIGUSR1 and exec it, keeping their sessions.
#   app     vcx-rust, its page (Resources/template, read at run time, never compiled in), Info.plist and background.py,
#           built and replaced; only a changed vcx-rust signals the running app, which execs the new build once no window
#           is in sight. The other files are read at each use or at the next launch, so they restart nothing. The `vcx`
#           command (rust/launchers/vcx) goes to ~/.local/bin.
# A part whose installed copy is already the same is neither replaced nor signalled. VCX_RUST_INSTALL_DIR,
# VCX_RUST_CONFIG_HOME and VCX_RUST_BIN_DIR move the install, the page folder and the command (scratch installs).
set -euo pipefail
cd "$(dirname "$0")"
name="VCX Rust"
# The name shown (menu bar, Finder, Dock, System Settings); the bundle, its id and state folders keep "VCX Rust".
shown="Vibe Code X"
app="dist/$name.app"
installed="${VCX_RUST_INSTALL_DIR:-$HOME/Applications}/$name.app"
page="${VCX_RUST_CONFIG_HOME:-$HOME/Library/Application Support/VCX Rust}/page"
template="rust/template"
launcher="rust/launchers/vcx"
command="${VCX_RUST_BIN_DIR:-$HOME/.local/bin}/vcx"

usage() { echo "usage: build-rust.sh [--install [page] [worker] [app]]" >&2; exit 2; }
install=false
parts=()
for argument in "$@"; do
    case "$argument" in
        --install) install=true ;;
        page | worker | app) parts+=("$argument") ;;
        *) usage ;;
    esac
done
(( ${#parts[@]} == 0 )) || $install || usage
(( ${#parts[@]} )) || parts=(page worker app)
named() { [[ " ${parts[*]} " == *" $1 "* ]]; }
if $install && ! { named worker && named app; } && { named worker || named app; } && [[ ! -d "$installed" ]]; then
    echo "$installed is not installed yet: run --install with both worker and app first" >&2
    exit 1
fi

# An ad-hoc signature changes with every build, and Screen Recording and Accessibility grants are pinned to it: a
# fixed identity when the keychain holds it, under a minute's alarm against a keychain prompt.
identity=-
[[ "$(security find-identity -v -p codesigning)" != *"Shot Self-Signed"* ]] || identity="Shot Self-Signed"
sign() { perl -e 'alarm 60; exec @ARGV' codesign --force --sign "$identity" "$1"; }

python_package() {
    rm -rf "$app/Contents/Resources/$1"
    mkdir "$app/Contents/Resources/$1"
    cp "$1"/*.py "$app/Contents/Resources/$1/"
}

# Cargo unifies features across the packages it is given: a worker built without the app is another binary (syn and
# bitflags features differ), which would recompile shared crates and replace an unchanged part. Both packages are
# always given, and --bin picks what is built.
binaries=()
if named worker; then binaries+=(--bin vcx-worker); fi
if named app; then binaries+=(--bin vcx-rust); fi
if (( ${#binaries[@]} )); then
    (cd rust && ~/.local/bin/build-stack cargo build --release -j 2 -p vcx-worker -p vcx-app "${binaries[@]}")
    rm -rf "$app"
    if $install && [[ -d "$installed" ]] && ! { named worker && named app; }; then
        # The part not named stays as installed, so the bundle is sealed over it unchanged.
        ditto "$installed" "$app"
    else
        mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    fi
    if named worker; then
        cp rust/target/release/vcx-worker "$app/Contents/MacOS/vcx-worker"
        sign "$app/Contents/MacOS/vcx-worker"
        # The worker runs these from ../Resources on each use, so a change to them alone needs no signal.
        for script in cleanup.py trace_archive.py conversation_archive.py; do
            cp "$script" "$app/Contents/Resources/$script"
        done
        python_package histories
    fi
    if named app; then
        cp rust/target/release/vcx-rust "$app/Contents/MacOS/vcx-rust"
        cp background.py "$app/Contents/Resources/background.py"
        python_package headless
        cp chart_csv.py "$app/Contents/Resources/chart_csv.py"
        rm -rf "$app/Contents/Resources/template"
        ditto rust/template "$app/Contents/Resources/template"
        cp rust/VCX.icns "$app/Contents/Resources/VCX.icns"
        version="$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -1)"
        # macOS shows a localized display name only while the file name matches the plist's CFBundleDisplayName.
        mkdir -p "$app/Contents/Resources/en.lproj"
        printf '"CFBundleDisplayName" = "%s";\n"CFBundleName" = "%s";\n' "$shown" "$shown" > "$app/Contents/Resources/en.lproj/InfoPlist.strings"
        cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>$name</string>
    <key>CFBundleExecutable</key><string>vcx-rust</string>
    <key>CFBundleIconFile</key><string>VCX</string>
    <key>CFBundleGetInfoString</key><string>The VCX rebuild in Rust: many session windows in one process.</string>
    <key>CFBundleIdentifier</key><string>com.mr.vcx.rust</string>
    <key>CFBundleName</key><string>$shown</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>1</string>
    <key>LSHasLocalizedDisplayName</key><true/>
    <key>LSMinimumSystemVersion</key><string>15.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST
        plutil -lint "$app/Contents/Info.plist" >/dev/null
    fi
    # Python leaves byte code beside a script it ran from the bundle: sealed in, it would break the next install's seal.
    find "$app" -name __pycache__ -type d -prune -exec rm -rf {} +
    touch "$app"
    sign "$app"
fi
$install || exit 0

# True when two signed executables hold the same code, whatever their signatures: sealing the bundle over a new
# worker re-signs vcx-rust without changing it.
# The same code signed by the same signer: the code directory's hash (code, identifier, Info.plist and sealed resources)
# and the certificate chain, never the signing time a certificate's signature carries.
signed_as() { codesign -dvvv "$1" 2>&1 | grep -E '^(CDHash|Authority|Identifier)=' || true; }
same_signature() {
    local first
    first="$(signed_as "$1")"
    [[ -n "$first" && "$first" == "$(signed_as "$2")" ]]
}

same_code() {
    local first second same=0
    first="$(mktemp)"
    second="$(mktemp)"
    cp "$1" "$first"
    cp "$2" "$second"
    codesign --remove-signature "$first" && codesign --remove-signature "$second" && cmp -s "$first" "$second" || same=1
    rm -f "$first" "$second"
    return "$same"
}

page_created=false
if named page; then
    if [[ -d "$page" ]] && diff -rq "$template" "$page" >/dev/null; then
        echo "page: unchanged"
    else
        [[ -d "$page" ]] || page_created=true
        mkdir -p "$page"
        # One ditto writes every file within a few milliseconds, well inside the windows' settle before a reload.
        ditto "$template" "$page"
        (cd "$page" && find . -type f) | while IFS= read -r file; do
            [[ -e "$template/$file" ]] || rm "$page/$file"
        done
        echo "page: installed in $page"
    fi
fi

worker_changed=false
app_changed=false
if named worker || named app; then
    if [[ ! -d "$installed" ]]; then
        mkdir -p "$(dirname "$installed")"
        ditto "$app" "$installed"
        echo "installed $installed"
    else
        contents="$app/Contents"
        mine="$installed/Contents"
        if named worker && ! same_signature "$contents/MacOS/vcx-worker" "$mine/MacOS/vcx-worker"; then worker_changed=true; fi
        if named app && ! same_code "$contents/MacOS/vcx-rust" "$mine/MacOS/vcx-rust"; then app_changed=true; fi
        replaced=0
        differing=""
        while IFS= read -r file; do
            cmp -s "$app/$file" "$installed/$file" || differing+="$file"$'\n'
        done < <(cd "$app" && find . -type f)
        # A certificate's signature carries its signing time, so a binary signed again differs with the same signature.
        # When that is all that differs, the installed bundle stays whole.
        resigned_only=true
        while IFS= read -r file; do
            [[ -z "$file" ]] || same_signature "$app/$file" "$installed/$file" || { resigned_only=false; break; }
        done <<< "$differing"
        if $resigned_only; then differing=""; fi
        # Each file goes in by a rename, never written over: a running process keeps the image it started from.
        while IFS= read -r file; do
            [[ -n "$file" ]] || continue
            mkdir -p "$(dirname "$installed/$file")"
            cp -p "$app/$file" "$installed/$file.new"
            mv -f "$installed/$file.new" "$installed/$file"
            replaced=$((replaced + 1))
        done <<< "$differing"
        while IFS= read -r file; do
            [[ -e "$app/$file" ]] || { rm "$installed/$file"; replaced=$((replaced + 1)); }
        done < <(cd "$installed" && find . -type f)
        find "$installed" -mindepth 1 -depth -type d -empty -delete
        if (( replaced )); then touch "$installed"; fi
        if named worker; then $worker_changed && echo "worker: replaced" || echo "worker: unchanged"; fi
        if named app; then $app_changed && echo "app: replaced" || echo "app: unchanged"; fi
        echo "$replaced files replaced in $installed"
    fi
fi

if named app; then
    if [[ -x "$command" ]] && cmp -s "$launcher" "$command"; then
        echo "vcx command: unchanged"
    else
        mkdir -p "$(dirname "$command")"
        install -m 755 "$launcher" "$command.new"
        # By a rename: a shell still reading the old script keeps it whole.
        mv -f "$command.new" "$command"
        echo "vcx command: installed in $command"
    fi
fi

# Only this bundle's processes, and only those of a part that changed. A first page install restarts the app once: it
# reads the page folder only at launch.
# ~/Applications can be a link to the folder the app was opened from: ps names it by either path.
resolved="$(cd "$installed" 2>/dev/null && pwd -P || echo "$installed")"
ps -axo pid=,comm= | while read -r pid comm; do
    if $worker_changed && [[ "$comm" == "$installed/Contents/MacOS/vcx-worker" || "$comm" == "$resolved/Contents/MacOS/vcx-worker" ]]; then
        kill -USR1 "$pid" && echo "updating worker $pid"
    elif { $app_changed || $page_created; } && [[ "$comm" == "$installed/Contents/MacOS/vcx-rust" || "$comm" == "$resolved/Contents/MacOS/vcx-rust" ]]; then
        kill -USR1 "$pid" && echo "updating app $pid"
    fi
done
