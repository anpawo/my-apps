// The page does the sorting; this side only reads the bank's file and keeps the settings beside it.
use serde_json::{json, Value};
use std::{fs, io::ErrorKind, path::PathBuf, time::UNIX_EPOCH};

fn folder() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join("self/money/bank/state"))
}

#[tauri::command]
fn read_tally() -> Result<Value, String> {
    let dir = folder()?;
    let file = dir.join("payments.csv");
    let said = |e: std::io::Error| format!("{}: {e}", file.display());
    let payments = fs::read_to_string(&file).map_err(said)?;
    let changed = fs::metadata(&file).and_then(|m| m.modified()).map_err(said)?;
    let settings = match fs::read_to_string(dir.join("tally.json")) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("tally.json: {e}"))?,
        Err(e) if e.kind() == ErrorKind::NotFound => json!({}),
        Err(e) => return Err(format!("tally.json: {e}")),
    };
    let read = changed.duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_millis() as u64;
    Ok(json!({ "payments": payments, "settings": settings, "read": read }))
}

#[tauri::command]
fn save_settings(settings: Value) -> Result<(), String> {
    let dir = folder()?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    // Written beside then renamed, so a crash never leaves half a file.
    let draft = dir.join("tally.json.new");
    fs::write(&draft, text + "\n").map_err(|e| e.to_string())?;
    fs::rename(&draft, dir.join("tally.json")).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![read_tally, save_settings])
        .run(tauri::generate_context!())
        .expect("Tally failed to start");
}
