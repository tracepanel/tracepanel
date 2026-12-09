//! MCP Apps (the `io.modelcontextprotocol/ui` extension): in a chat host that renders them (Claude, ChatGPT, VS Code
//! Copilot…), `get_trace`, `compare_traces` and `report` show the trace in the chat, as the console does. Off unless
//! the server runs with `--apps`, and then only for a client that says it renders them: the rest, Claude Code and
//! Codex among them, get the same text as without.
//!
//! The viewer is one static page (`ui://tracepanel/trace`): the console's script and stylesheet with no trace in it
//! (`tracepanel_server::viewer_page`, given by the binary). The host gives it the tool's result, whose
//! `structuredContent` names the traces; it asks for their snapshots (`Reader::snapshot`, the console's Share) through
//! `ui_trace_snapshot`, a tool only the app sees, in parts: a tool's result stays small whatever the trace holds.

use crate::Server;
use crate::compact::text;
use crate::tools::{Answer, Refusal, required};
use rmcp::model::{ClientCapabilities, ExtensionCapabilities, JsonObject};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tracepanel_store_local::{Calls, Reader, Remote};

/// The extension's id, in the client's capabilities and the server's.
pub(crate) const EXTENSION: &str = "io.modelcontextprotocol/ui";
/// The viewer's MIME type: HTML for an MCP App.
pub(crate) const MIME: &str = "text/html;profile=mcp-app";
/// The viewer.
pub(crate) const VIEWER: &str = "ui://tracepanel/trace";
/// The tool the viewer asks for a trace's snapshot with.
pub(crate) const SNAPSHOT_TOOL: &str = "ui_trace_snapshot";
/// The tools whose result the viewer shows.
const SHOWN: [&str; 3] = ["get_trace", "compare_traces", "report"];
/// A part of a snapshot, in characters of its JSON.
const PART: usize = 200_000;
/// How many snapshots are kept for the parts still to come.
const KEPT: usize = 4;

/// A trace's snapshot as JSON (`tracepanel_server::snapshot_data`): the store, the trace, with values, the other
/// projects' traces down its calls. None when the trace isn't stored.
pub type SnapshotData = fn(&Reader, &str, bool, Remote) -> Result<Option<Value>, String>;

/// The viewer's page (`tracepanel_server::viewer_page`).
pub type ViewerPage = fn() -> Result<String, String>;

/// What `--apps` adds: how to make the viewer and the snapshots it asks for.
pub(crate) struct Apps {
    snapshot: SnapshotData,
    viewer: ViewerPage,
    /// The snapshots asked for lately, as JSON by trace id, for their next parts.
    kept: Mutex<VecDeque<(String, Arc<String>)>>,
}

impl Apps {
    pub(crate) fn new(snapshot: SnapshotData, viewer: ViewerPage) -> Self {
        Self {
            snapshot,
            viewer,
            kept: Mutex::default(),
        }
    }
}

impl Clone for Apps {
    fn clone(&self) -> Self {
        Self::new(self.snapshot, self.viewer)
    }
}

/// The server's side of the extension, in its capabilities.
pub(crate) fn capability() -> ExtensionCapabilities {
    ExtensionCapabilities::from([(EXTENSION.to_owned(), JsonObject::new())])
}

/// Whether the client renders MCP Apps: it declares the extension with the viewer's MIME type.
pub(crate) fn rendered(client: Option<&ClientCapabilities>) -> bool {
    client
        .and_then(|client| client.extensions.as_ref())
        .and_then(|extensions| extensions.get(EXTENSION))
        .and_then(|ui| ui.get("mimeTypes"))
        .and_then(Value::as_array)
        .is_some_and(|types| types.iter().any(|each| each == MIME))
}

/// The tools for a client that renders MCP Apps: the viewer on those it shows, and the tool only it calls.
pub(crate) fn tools(mut tools: Value) -> Value {
    let Some(list) = tools.as_array_mut() else {
        return tools;
    };
    for tool in list.iter_mut() {
        if SHOWN.contains(&text(tool, "name")) {
            tool["_meta"] = json!({"ui": {"resourceUri": VIEWER}});
        }
    }
    list.push(json!({
        "name": SNAPSHOT_TOOL,
        "title": "A trace's snapshot, for the viewer",
        "description": "For Tracepanel's trace viewer only: one part of a trace's snapshot as JSON.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "The trace's id."},
                "part": {"type": "integer", "minimum": 0, "default": 0, "description": "Which part, from 0."},
            },
            "required": ["id"],
            "additionalProperties": false,
        },
        "annotations": {"readOnlyHint": true, "openWorldHint": false},
        "_meta": {"ui": {"visibility": ["app"]}},
    }));
    tools
}

/// A shown tool's answer with the traces the viewer shows in its `structuredContent`: `get_trace` has none of its
/// own, so it gets `{"id": …}`; `compare_traces` and `report` name theirs in `before` and `after`.
pub(crate) fn shown(name: &str, args: &Value, mut answer: Answer) -> Answer {
    if name == "get_trace" && answer.structured.is_none() {
        answer.structured = Some(json!({"id": text(args, "id").trim()}));
    }
    answer
}

/// `ui_trace_snapshot`: part `part` of the trace's snapshot, with how many parts there are and the trace's console
/// link.
pub(crate) fn snapshot_part(server: &Server, apps: &Apps, args: &Value) -> Result<Answer, Refusal> {
    let id = required(args, "id")?;
    let part = args.get("part").and_then(Value::as_u64).unwrap_or(0) as usize;
    let json = if part == 0 {
        None
    } else {
        let kept = apps
            .kept
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        kept.iter()
            .find(|(each, _)| *each == id)
            .map(|(_, json)| json.clone())
    };
    let json = match json {
        Some(json) => json,
        None => {
            let remote = |calls: Calls| server.served(calls);
            let snapshot = (apps.snapshot)(&server.reader, &id, server.values, &remote)
                .map_err(Refusal)?
                .ok_or_else(|| Refusal(format!("trace {id} is not stored")))?;
            let json = Arc::new(snapshot.to_string());
            let mut kept = apps
                .kept
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            kept.retain(|(each, _)| *each != id);
            kept.push_front((id.clone(), json.clone()));
            kept.truncate(KEPT);
            json
        }
    };
    let parts = parts(&json);
    let data = parts.get(part).ok_or_else(|| {
        Refusal(format!(
            "the snapshot has {} parts, not {}",
            parts.len(),
            part + 1
        ))
    })?;
    Ok(Answer {
        text: format!(
            "Part {} of {} of trace {id}'s snapshot.",
            part + 1,
            parts.len()
        ),
        structured: Some(json!({
            "id": id,
            "part": part,
            "parts": parts.len(),
            "data": data,
            "console": server.console().trace(&id, None, None),
        })),
        facts: Value::Null,
    })
}

/// The JSON in parts of `PART` characters at most.
fn parts(json: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = json;
    while !rest.is_empty() {
        let mut end = rest.len().min(PART);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        parts.push(&rest[..end]);
        rest = &rest[end..];
    }
    if parts.is_empty() {
        parts.push("");
    }
    parts
}

/// The viewer, as `resources/list` lists it.
pub(crate) fn resource() -> Value {
    json!({
        "uri": VIEWER,
        "name": "trace-viewer",
        "title": "Tracepanel trace viewer",
        "description": "A trace as the console shows it: call tree, issues, SQL, logs; before and after for a compare.",
        "mimeType": MIME,
    })
}

/// The viewer's page, as `resources/read` returns it.
pub(crate) fn read(apps: &Apps) -> Result<Value, String> {
    Ok(json!({
        "contents": [{
            "uri": VIEWER,
            "mimeType": MIME,
            "text": (apps.viewer)()?,
            "_meta": {"ui": {"prefersBorder": true}},
        }],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_split_on_characters() {
        let json = format!("{}é{}", "a".repeat(PART - 1), "b".repeat(10));

        let parts = parts(&json);

        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].len(), PART - 1);
        assert_eq!(parts.concat(), json);
        assert_eq!(super::parts(""), vec![""]);
    }
}
