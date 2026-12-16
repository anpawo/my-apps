//! Shrinks an attach snapshot that would not fit in one frame: a long session (thousands of commands) can pass the
//! frame limit even though each output is already capped. Only the copy sent to the frontend shrinks; the session keeps
//! its items whole.

use serde_json::Value;
use vcx_proto::Object;

/// What an old command keeps of its output once the snapshot is too large: its end, as the transcript shows.
const SHORT_OUTPUT_CHARS: usize = 2_048;
const CUT_MARK: &str = "[Earlier output cut so this long conversation fits in its window.]\n";
/// The structured copy of a command no frontend reads, dropped first.
const UNREAD_KEYS: [&str; 1] = ["commandActions"];
const OUTPUT_KEY: &str = "aggregatedOutput";

fn size(value: &impl serde::Serialize) -> usize {
    serde_json::to_vec(value).map_or(usize::MAX, |data| data.len())
}

fn items(state: &mut Object) -> impl Iterator<Item = &mut Object> {
    let rows = state.get_mut("rows").and_then(Value::as_array_mut).into_iter().flatten();
    rows.filter_map(|row| row.get_mut("items")).filter_map(Value::as_array_mut).flatten().filter_map(Value::as_object_mut)
}

/// Brings `state` under `limit` bytes when it can: unread keys go first, then old outputs are cut, oldest first.
pub fn fit(state: &mut Object, limit: usize) {
    let mut total = size(state);
    if total <= limit {
        return;
    }
    let shrink = |item: &mut Object, cut: fn(&mut Object), total: &mut usize| {
        let before = size(item);
        cut(item);
        *total = total.saturating_sub(before.saturating_sub(size(item)));
    };
    for item in items(state) {
        shrink(item, drop_unread, &mut total);
    }
    for item in items(state) {
        if total <= limit {
            return;
        }
        shrink(item, cut_output, &mut total);
    }
}

fn drop_unread(item: &mut Object) {
    for key in UNREAD_KEYS {
        item.remove(key);
    }
}

fn cut_output(item: &mut Object) {
    let Some(Value::String(output)) = item.get(OUTPUT_KEY) else { return };
    let extra = output.chars().count().saturating_sub(SHORT_OUTPUT_CHARS);
    if extra == 0 {
        return;
    }
    let kept = CUT_MARK.to_owned() + &output.chars().skip(extra).collect::<String>();
    item.insert(OUTPUT_KEY.into(), Value::String(kept));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(outputs: usize, chars: usize) -> Object {
        let items: Vec<Value> = (0..outputs).map(|index| json!({"id": format!("c{index}"), "type": "commandExecution", "commandActions": [{"type": "unknown"}], OUTPUT_KEY: "o".repeat(chars)})).collect();
        let rows: Vec<Value> = items.into_iter().map(|item| json!({"id": "R", "kind": "activity", "items": [item]})).collect();
        json!({"rows": rows}).as_object().cloned().unwrap()
    }

    fn output(state: &Object, row: usize) -> &str {
        state["rows"][row]["items"][0][OUTPUT_KEY].as_str().unwrap()
    }

    #[test]
    fn leaves_a_snapshot_under_the_limit_untouched() {
        let mut snapshot = state(3, 10_000);
        let before = snapshot.clone();

        fit(&mut snapshot, usize::MAX);

        assert_eq!(snapshot, before);
    }

    #[test]
    fn cuts_the_oldest_outputs_first_until_it_fits() {
        let mut snapshot = state(10, 10_000);
        let limit = size(&snapshot) - 25_000;

        fit(&mut snapshot, limit);

        assert!(size(&snapshot) <= limit);
        assert!(snapshot["rows"][0]["items"][0].get("commandActions").is_none());
        assert!(output(&snapshot, 0).starts_with(CUT_MARK));
        assert_eq!(output(&snapshot, 9).len(), 10_000);
    }
}
