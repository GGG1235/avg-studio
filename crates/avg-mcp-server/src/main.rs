//! 面向外部 AI 客户端（Claude Desktop / Cursor / Codex / Antigravity）的标准 MCP（Model Context Protocol）服务端。
//!
//! 设计要点：
//! 1. 基于 `stdin`/`stdout` 行分隔 JSON-RPC 2.0 协议实现 MCP `2024-11-05` 规范，零额外网络或异步运行时依赖。
//! 2. 直接驱动无头 `avg-studio-core::StudioCore`，所有写操作均经过强类型 Schema 校验并自动落盘至 `project.json`，
//!    配合 Windows/macOS 原生壳的文件热监听实现外部 AI 协同创作时的实时所见即所得更新。

use avg_ai::build_mcp_authoring_manifest;
use avg_schema::{BlockId, ChapterId, FragmentId, StoryBlock};
use avg_studio_core::{EditorCommand, StudioCore, StudioDeltaKind, export::ExportTarget};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "avg-studio-mcp";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct JsonRpcRequest {
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

struct McpSession {
    core: StudioCore,
    project_path: Option<PathBuf>,
}

impl McpSession {
    fn new(project_path: Option<PathBuf>) -> Self {
        let mut core = StudioCore::new();
        if let Some(ref path) = project_path
            && path.is_file()
        {
            let _ = core.dispatch(EditorCommand::OpenProjectFile {
                path: path.to_string_lossy().into_owned(),
            });
        }
        Self { core, project_path }
    }

    /// 将当前工程持久化到磁盘，触发编辑器前端的文件监听热重载。
    fn persist_if_bound(&mut self) -> Result<(), String> {
        let Some(path) = &self.project_path else {
            return Ok(());
        };
        self.core
            .dispatch(EditorCommand::SaveProjectFile {
                path: path.to_string_lossy().into_owned(),
            })
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    /// 处理单行 JSON-RPC 2.0 请求；对于无需回复的通知返回 `None`。
    fn handle_line(&mut self, line: &str) -> Option<Value> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: JsonRpcRequest = match serde_json::from_str(trimmed) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Some(json_rpc_error(
                    Value::Null,
                    -32700,
                    format!("parse error: {err}"),
                ));
            }
        };

        let id = req.id?;
        match req.method.as_str() {
            "initialize" => Some(json_rpc_ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {}
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": SERVER_VERSION
                    }
                }),
            )),
            "ping" => Some(json_rpc_ok(id, json!({}))),
            "tools/list" => Some(json_rpc_ok(id, json!({ "tools": list_tool_schemas() }))),
            "tools/call" => Some(self.handle_tool_call(id, &req.params)),
            "resources/list" => Some(json_rpc_ok(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "avg://project/manifest",
                            "name": "AVG Project Authoring Manifest",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "avg://project/json",
                            "name": "Current Project Schema JSON",
                            "mimeType": "application/json"
                        }
                    ]
                }),
            )),
            "resources/read" => Some(self.handle_resource_read(id, &req.params)),
            other => Some(json_rpc_error(
                id,
                -32601,
                format!("method not found: {other}"),
            )),
        }
    }

    fn handle_resource_read(&self, id: Value, params: &Value) -> Value {
        let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
        let snapshot = self.core.snapshot();
        let text = match uri {
            "avg://project/manifest" => {
                let manifest = build_mcp_authoring_manifest(&snapshot.project);
                serde_json::to_string_pretty(&manifest).unwrap_or_default()
            }
            "avg://project/json" => {
                serde_json::to_string_pretty(&snapshot.project).unwrap_or_default()
            }
            _ => {
                return json_rpc_error(id, -32602, format!("unknown resource uri: {uri}"));
            }
        };
        json_rpc_ok(
            id,
            json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": text
                }]
            }),
        )
    }

    fn handle_tool_call(&mut self, id: Value, params: &Value) -> Value {
        let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        let result = match tool_name {
            "open_project" => self.tool_open_project(&args),
            "get_project_manifest" => self.tool_get_manifest(),
            "get_flow_graph" => self.tool_get_flow_graph(),
            "list_blocks" => self.tool_list_blocks(&args),
            "insert_block" => self.tool_insert_block(&args),
            "update_dialogue" => self.tool_update_dialogue(&args),
            "remove_block" => self.tool_remove_block(&args),
            "audit_performance" => self.tool_audit_performance(),
            "export_package" => self.tool_export_package(&args),
            _ => Err(format!("unknown tool: {tool_name}")),
        };

        match result {
            Ok(payload) => json_rpc_ok(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                    }],
                    "isError": false
                }),
            ),
            Err(msg) => json_rpc_ok(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": msg
                    }],
                    "isError": true
                }),
            ),
        }
    }

    fn tool_open_project(&mut self, args: &Value) -> Result<Value, String> {
        let path = required_str(args, "path")?;
        let delta = self
            .core
            .dispatch(EditorCommand::OpenProjectFile {
                path: path.to_owned(),
            })
            .map_err(|err| err.to_string())?;
        self.project_path = Some(PathBuf::from(path));
        Ok(json!({ "opened": path, "revision": delta.revision }))
    }

    fn tool_get_manifest(&self) -> Result<Value, String> {
        let snapshot = self.core.snapshot();
        let manifest = build_mcp_authoring_manifest(&snapshot.project);
        serde_json::to_value(manifest).map_err(|err| err.to_string())
    }

    fn tool_get_flow_graph(&self) -> Result<Value, String> {
        let snapshot = self.core.snapshot();
        serde_json::to_value(snapshot.flow_graph).map_err(|err| err.to_string())
    }

    fn tool_list_blocks(&self, args: &Value) -> Result<Value, String> {
        let snapshot = self.core.snapshot();
        let chapter_id = args.get("chapter_id").and_then(Value::as_str);
        let fragment_id = args.get("fragment_id").and_then(Value::as_str);

        let chapter = match chapter_id {
            Some(cid) => snapshot
                .project
                .chapters
                .iter()
                .find(|c| c.id.0 == cid)
                .ok_or_else(|| format!("chapter not found: {cid}"))?,
            None => snapshot
                .project
                .chapters
                .first()
                .ok_or_else(|| "project has no chapters".to_owned())?,
        };
        let fragment = match fragment_id {
            Some(fid) => chapter
                .fragments
                .iter()
                .find(|f| f.id.0 == fid)
                .ok_or_else(|| format!("fragment not found: {fid}"))?,
            None => chapter
                .fragments
                .first()
                .ok_or_else(|| "chapter has no fragments".to_owned())?,
        };

        Ok(json!({
            "chapter_id": chapter.id.0,
            "fragment_id": fragment.id.0,
            "fragment_name": fragment.name,
            "blocks": fragment.blocks
        }))
    }

    fn tool_insert_block(&mut self, args: &Value) -> Result<Value, String> {
        let (default_ch, default_frag, default_len) = self.default_target_location();
        let chapter_id = args
            .get("chapter_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_ch)
            .to_owned();
        let fragment_id = args
            .get("fragment_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_frag)
            .to_owned();
        let index = args
            .get("index")
            .and_then(Value::as_u64)
            .map_or(default_len, |n| n as usize);
        let block_val = args
            .get("block")
            .cloned()
            .ok_or_else(|| "missing required argument: block".to_owned())?;
        let block: StoryBlock = serde_json::from_value(block_val)
            .map_err(|err| format!("invalid StoryBlock: {err}"))?;

        let delta = self
            .core
            .dispatch(EditorCommand::InsertBlock {
                chapter_id: ChapterId(chapter_id),
                fragment_id: FragmentId(fragment_id),
                index,
                block,
            })
            .map_err(|err| err.to_string())?;
        self.persist_if_bound()?;
        Ok(json!({ "ok": true, "revision": delta.revision }))
    }

    fn tool_update_dialogue(&mut self, args: &Value) -> Result<Value, String> {
        let (default_ch, default_frag, _) = self.default_target_location();
        let chapter_id = args
            .get("chapter_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_ch)
            .to_owned();
        let fragment_id = args
            .get("fragment_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_frag)
            .to_owned();
        let block_id = required_str(args, "block_id")?.to_owned();
        let new_text = required_str(args, "text")?.to_owned();

        let delta = self
            .core
            .dispatch(EditorCommand::UpdateBlockText {
                chapter_id: ChapterId(chapter_id),
                fragment_id: FragmentId(fragment_id),
                block_id: BlockId(block_id),
                new_text,
            })
            .map_err(|err| err.to_string())?;
        self.persist_if_bound()?;
        Ok(json!({ "ok": true, "revision": delta.revision }))
    }

    fn tool_remove_block(&mut self, args: &Value) -> Result<Value, String> {
        let (default_ch, default_frag, _) = self.default_target_location();
        let chapter_id = args
            .get("chapter_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_ch)
            .to_owned();
        let fragment_id = args
            .get("fragment_id")
            .and_then(Value::as_str)
            .unwrap_or(&default_frag)
            .to_owned();
        let block_id = required_str(args, "block_id")?.to_owned();

        let delta = self
            .core
            .dispatch(EditorCommand::RemoveBlock {
                chapter_id: ChapterId(chapter_id),
                fragment_id: FragmentId(fragment_id),
                block_id: BlockId(block_id),
            })
            .map_err(|err| err.to_string())?;
        self.persist_if_bound()?;
        Ok(json!({ "ok": true, "revision": delta.revision }))
    }

    fn tool_audit_performance(&mut self) -> Result<Value, String> {
        let delta = self
            .core
            .dispatch(EditorCommand::RunPerformanceAudit)
            .map_err(|err| err.to_string())?;
        match delta.payload {
            StudioDeltaKind::PerformanceAuditCompleted { report } => {
                serde_json::to_value(report).map_err(|err| err.to_string())
            }
            _ => Err("unexpected audit delta".to_owned()),
        }
    }

    fn tool_export_package(&mut self, args: &Value) -> Result<Value, String> {
        let output_dir = required_str(args, "output_dir")?.to_owned();
        let target = match args.get("target").and_then(Value::as_str) {
            Some("mac_os_app_bundle") => ExportTarget::MacOsAppBundle,
            Some("web_playable_demo") => ExportTarget::WebPlayableDemo,
            _ => ExportTarget::WindowsDesktop,
        };
        let delta = self
            .core
            .dispatch(EditorCommand::ExportStandalonePackage { output_dir, target })
            .map_err(|err| err.to_string())?;
        Ok(json!({ "ok": true, "revision": delta.revision }))
    }

    fn default_target_location(&self) -> (String, String, usize) {
        let snap = self.core.snapshot();
        let ch = &snap.project.chapters[0];
        let frag = &ch.fragments[0];
        (ch.id.0.clone(), frag.id.0.clone(), frag.blocks.len())
    }
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing required string argument: {key}"))
}

fn json_rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn json_rpc_error(id: Value, code: i32, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn list_tool_schemas() -> Value {
    json!([
        {
            "name": "open_project",
            "description": "Open an AVG Studio project.json file from disk for inspection and authoring.",
            "inputSchema": {
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"]
            }
        },
        {
            "name": "get_project_manifest",
            "description": "Get structured project metadata, chapters, known speakers, scenes, and all 28 supported StoryBlock types.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "get_flow_graph",
            "description": "Get the chapter narrative flowchart nodes, edges, and static diagnostics (orphans, broken targets).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "list_blocks",
            "description": "List StoryBlocks in a chapter fragment (defaults to first chapter entry fragment).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chapter_id": { "type": "string" },
                    "fragment_id": { "type": "string" }
                }
            }
        },
        {
            "name": "insert_block",
            "description": "Insert any strongly-typed StoryBlock JSON into a fragment and auto-save project.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chapter_id": { "type": "string" },
                    "fragment_id": { "type": "string" },
                    "index": { "type": "integer" },
                    "block": { "type": "object" }
                },
                "required": ["block"]
            }
        },
        {
            "name": "update_dialogue",
            "description": "Update text of an existing dialogue or narration block by block_id and auto-save project.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chapter_id": { "type": "string" },
                    "fragment_id": { "type": "string" },
                    "block_id": { "type": "string" },
                    "text": { "type": "string" }
                },
                "required": ["block_id", "text"]
            }
        },
        {
            "name": "remove_block",
            "description": "Remove a StoryBlock by block_id and auto-save project.json.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chapter_id": { "type": "string" },
                    "fragment_id": { "type": "string" },
                    "block_id": { "type": "string" }
                },
                "required": ["block_id"]
            }
        },
        {
            "name": "audit_performance",
            "description": "Run static VRAM budget (256 MB SLA) and missing-asset audit on the active project.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "export_package",
            "description": "Export encrypted .avgpak standalone build for windows_desktop, mac_os_app_bundle, or web_playable_demo.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "output_dir": { "type": "string" },
                    "target": { "type": "string", "enum": ["windows_desktop", "mac_os_app_bundle", "web_playable_demo"] }
                },
                "required": ["output_dir"]
            }
        }
    ])
}

fn parse_cli_project_path() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--project"
            && let Some(val) = args.next()
        {
            return Some(PathBuf::from(val));
        }
    }
    None
}

fn main() {
    let mut session = McpSession::new(parse_cli_project_path());
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };
        if let Some(resp) = session.handle_line(&line)
            && let Ok(serialized) = serde_json::to_string(&resp)
        {
            let _ = writeln!(stdout, "{serialized}");
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_stdio_protocol_initialize_list_insert_and_audit_work_end_to_end() {
        let mut session = McpSession::new(None);

        // 1. MCP initialize 握手
        let init = session
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .expect("initialize response");
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert_eq!(init["result"]["serverInfo"]["name"], SERVER_NAME);

        // 2. tools/list 枚举全部 9 项创作工具
        let tools = session
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#)
            .expect("tools/list response");
        assert_eq!(tools["result"]["tools"].as_array().map(Vec::len), Some(9));

        // 3. 通过 insert_block 工具写入一条强类型对话积木
        let insert = session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"insert_block","arguments":{"block":{"type":"dialogue","id":"blk_mcp_1","speaker":"Sora","text":"Hello from external AI via MCP!"}}}}"#,
            )
            .expect("insert response");
        assert_eq!(insert["result"]["isError"], false);

        // 4. 通过 get_project_manifest 验证新说话人已被识别
        let manifest = session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_project_manifest","arguments":{}}}"#,
            )
            .expect("manifest response");
        let manifest_text = manifest["result"]["content"][0]["text"].as_str().unwrap();
        assert!(manifest_text.contains("Sora"));

        // 5. 通过 audit_performance 执行静态显存体检
        let audit = session
            .handle_line(
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"audit_performance","arguments":{}}}"#,
            )
            .expect("audit response");
        assert_eq!(audit["result"]["isError"], false);
    }
}
