//! What Claude reports it has loaded (`vcx/catalog`); its hooks are read from its settings files, not here.

use crate::capabilities::mcp_summary;
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub skills: Vec<String>,
    /// Built-in slash commands, without the hidden ones.
    pub commands: Vec<String>,
    pub mcp: Vec<String>,
    /// The current permission mode as VCX names it (`bypass` or `ask`).
    pub mode: Option<String>,
}

/// Claude's `vcx/catalog`: its skills (commands not built in), its visible built-ins, its MCP servers and mode.
pub fn read(catalog: &Value) -> Catalog {
    let commands = catalog["commands"].as_array().cloned().unwrap_or_default();
    let names = |builtin: bool| -> Vec<String> {
        let mut names: Vec<String> = commands.iter().filter(|command| (command["builtin"] == true) == builtin).filter_map(|command| command["name"].as_str().map(str::to_owned)).filter(|name| !(builtin && name.starts_with('_'))).collect();
        names.sort();
        names
    };
    let mut mcp: Vec<String> = catalog["mcp_servers"].as_array().into_iter().flatten().filter_map(mcp_summary).collect();
    mcp.sort();
    let mode = catalog["current_permission_mode"].as_str().map(|mode| if mode == "bypassPermissions" { "bypass" } else { "ask" }.to_owned());
    Catalog { skills: names(false), commands: names(true), mcp, mode }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn reads_claude_skills_builtins_and_mode_from_its_catalog() {
        let catalog = json!({"commands": [{"name": "compact", "builtin": true}, {"name": "_hidden", "builtin": true}, {"name": "fixture-skill", "builtin": false}],
            "mcp_servers": [{"name": "fixture-mcp", "status": "connected"}], "current_permission_mode": "bypassPermissions"});

        let read = super::read(&catalog);

        assert_eq!((read.skills, read.commands), (vec!["fixture-skill".to_owned()], vec!["compact".to_owned()]));
        assert_eq!((read.mcp, read.mode), (vec!["fixture-mcp · connected".to_owned()], Some("bypass".to_owned())));
    }
}
