# To do

VCX holds nothing but Rust, and JS, HTML and CSS for the page (decided 2026-12-13), each part shipped on its own:

- [ ] VCX in Rust: CSV charts and the disk cleanup (`chart_csv.py`, `cleanup.py`)
- [ ] VCX in Rust: the trace and conversation archives (`trace_archive.py`, `conversation_archive.py`, `histories/`)
- [ ] VCX in Rust: background runs on the app's provider modules (`background.py`, `headless/`)
- [ ] VCX in Rust: the tests' made-up agents, the stream recorder and the router report (`rust/fixtures`, `tests`, `reports/router-eval`)
- [ ] VCX in Rust: the `vcx` command and the build and install (`rust/launchers`, `build-rust.sh`)
