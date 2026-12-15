use super::rows_text;
use crate::database::archive;
use crate::tests::Fixture;
use rusqlite::params;
use serde_json::{Value, json};
use uuid::Uuid;

fn add(fixture: &Fixture, updated: i64, title: &str, prompt: &str) -> Uuid {
    let database = archive(&fixture.state).unwrap();
    let id = Uuid::new_v4();
    let summary = json!({"title": title, "hasRows": true}).to_string();
    let rows = json!({"rows": [{"kind": "user", "items": [{"content": [{"type": "text", "text": prompt}]}]}, {"kind": "assistant", "items": [{"text": "⟶ It costs  a lot"}]}]});
    let record = crate::files::compress(rows.to_string().as_bytes()).unwrap();
    database.execute("INSERT INTO conversations (id,record,updated_at,native_thread,status,recent_summary) VALUES (?,?,?,'','archived',?)", params![id.as_bytes(), record, updated, summary]).unwrap();
    id
}

fn indexed(fixture: &Fixture) -> Vec<Value> {
    fixture.call("search", json!({})).unwrap()["records"].as_array().unwrap().clone()
}

#[test]
fn the_index_holds_each_conversations_prompts_newest_first() {
    let fixture = Fixture::new();
    add(&fixture, 1, "Older", "what does the tesla   roadster cost");
    let newer = add(&fixture, 2, "Newer", "fix the build");

    let records = indexed(&fixture);

    assert_eq!(records.iter().map(|record| record["summary"]["title"].clone()).collect::<Vec<_>>(), [json!("Newer"), json!("Older")]);
    assert_eq!(records[0]["id"], json!(newer.to_string().to_uppercase()));
    assert_eq!(records[1]["text"], json!("what does the tesla roadster cost\n⟶ It costs a lot\n"));
}

#[test]
fn the_index_follows_a_conversation_archived_again_and_one_removed() {
    let fixture = Fixture::new();
    let kept = add(&fixture, 1, "Kept", "first words");
    let removed = add(&fixture, 1, "Removed", "gone");
    indexed(&fixture);
    let database = archive(&fixture.state).unwrap();
    database.execute("UPDATE conversations SET updated_at=5, recent_summary=? WHERE id=?", params![json!({"title": "Kept again", "hasRows": true}).to_string(), kept.as_bytes()]).unwrap();
    database.execute("DELETE FROM messages WHERE conversation_id=?", [removed.as_bytes()]).unwrap();
    database.execute("DELETE FROM conversations WHERE id=?", [removed.as_bytes()]).unwrap();
    drop(database);

    let records = indexed(&fixture);

    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["summary"]["title"], json!("Kept again"));
}

#[test]
fn keeps_the_answer_that_ended_each_turn_and_not_the_ones_on_the_way() {
    let rows = json!([
        {"kind": "user", "items": [{"text": "first ask"}]},
        {"kind": "assistant", "items": [{"text": "Reading the files"}]},
        {"kind": "activity", "items": [{"text": "a tool"}]},
        {"kind": "assistant", "items": [{"text": "⟶ First answer"}, {"text": " "}]},
        {"kind": "user", "items": [{"content": [{"type": "text", "text": "second ask"}]}]},
        {"kind": "assistant", "items": [{"text": "⟶ Second answer"}]},
    ]);
    let rows: Vec<vcx_config::Json> = rows.as_array().unwrap().iter().map(vcx_config::Json::from_value).collect();

    let text = rows_text(&rows);

    assert_eq!(text, "first ask\nsecond ask\n⟶ First answer\n⟶ Second answer\n");
}
