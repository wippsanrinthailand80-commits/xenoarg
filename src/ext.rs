use crate::tools::{resolve, Ctx};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

// ---------------- MCP client (JSON-RPC over stdio) ----------------
pub struct McpClient {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<std::process::ChildStdout>,
    next_id: i64,
}

impl McpClient {
    pub fn start(command: &str, args: &[String]) -> Result<McpClient, String> {
        let mut child = Command::new(command)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("เริ่ม MCP server `{command}` ไม่ได้: {e}"))?;
        let stdin = child.stdin.take().ok_or("MCP server ไม่มี stdin")?;
        let stdout = child.stdout.take().ok_or("MCP server ไม่มี stdout")?;
        let mut client = McpClient { child, stdin, reader: BufReader::new(stdout), next_id: 1 };
        client.call("initialize", json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "xenoarg", "version": "1.0.0"}
        }))?;
        client.notify("notifications/initialized", json!({}));
        Ok(client)
    }

    fn send_line(&mut self, v: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(v).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).map_err(|e| format!("ส่งไป MCP server ไม่ได้: {e}"))?;
        self.stdin.flush().map_err(|e| e.to_string())
    }

    fn notify(&mut self, method: &str, params: Value) {
        let _ = self.send_line(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send_line(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        // อ่านจนกว่าจะเจอคำตอบที่ id ตรงกัน (ข้าม notification)
        loop {
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => return Err("MCP server ปิดการเชื่อมต่อ".into()),
                Ok(_) => {}
                Err(e) => return Err(format!("อ่านจาก MCP server ไม่ได้: {e}")),
            }
            if line.trim().is_empty() { continue; }
            let v: Value = match serde_json::from_str(line.trim()) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if v.get("id").and_then(|x| x.as_i64()) != Some(id) {
                continue;
            }
            if let Some(err) = v.get("error") {
                return Err(format!("MCP error: {}", err));
            }
            return Ok(v.get("result").cloned().unwrap_or(Value::Null));
        }
    }
}

fn clients() -> &'static Mutex<HashMap<String, Arc<Mutex<McpClient>>>> {
    static C: OnceLock<Mutex<HashMap<String, Arc<Mutex<McpClient>>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone)]
pub struct ServerCfg {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
}

pub fn server_cfgs(ctx: &Ctx) -> Vec<ServerCfg> {
    let arr = ctx.cfg.raw.get("mcp_servers").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    arr.iter().filter_map(|s| {
        let command = s.get("command")?.as_str()?.to_string();
        let name = s.get("name").and_then(|v| v.as_str())
            .map(|x| x.to_string())
            .unwrap_or_else(|| command.rsplit('/').next().unwrap_or("server").to_string());
        let args: Vec<String> = s.get("args").and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(|y| y.to_string())).collect())
            .unwrap_or_default();
        Some(ServerCfg { name, command, args })
    }).collect()
}

fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '-' }).collect()
}

fn client_for(cfg: &ServerCfg) -> Result<Arc<Mutex<McpClient>>, String> {
    let key = format!("{}:{}", cfg.command, cfg.args.join(" "));
    let mut map = clients().lock().map_err(|_| "MCP registry ล็อกอยู่".to_string())?;
    if let Some(c) = map.get(&key) {
        return Ok(c.clone());
    }
    let c = McpClient::start(&cfg.command, &cfg.args)?;
    let arc = Arc::new(Mutex::new(c));
    map.insert(key, arc.clone());
    Ok(arc)
}

fn call_server(cfg: &ServerCfg, method: &str, params: Value) -> Result<Value, String> {
    let client = client_for(cfg)?;
    let mut guard = client.lock().map_err(|_| "MCP client ล็อกอยู่".to_string())?;
    guard.call(method, params)
}

/// สร้างนิยามเครื่องมือจาก MCP servers (ใช้เฉพาะเมื่อ agent เริ่มทำงานและโหมดไม่ใช่ Plan)
pub fn dynamic_mcp_defs(ctx: &Ctx) -> Vec<Value> {
    let mut out = Vec::new();
    for srv in server_cfgs(ctx) {
        if let Ok(list) = call_server(&srv, "tools/list", json!({})) {
            if let Some(tools) = list.get("tools").and_then(|v| v.as_array()) {
                for t in tools {
                    let tname = t.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    if tname.is_empty() { continue; }
                    out.push(json!({
                        "name": format!("mcp__{}__{}", sanitize(&srv.name), sanitize(tname)),
                        "description": format!("[MCP {}] {}", srv.name, t.get("description").and_then(|v| v.as_str()).unwrap_or("")),
                        "parameters": t.get("inputSchema").cloned().unwrap_or_else(|| json!({"type":"object","properties":{}})),
                        "_mcp_server": srv.name,
                        "_mcp_tool": tname,
                    }));
                }
            }
        }
    }
    out
}

pub fn mcp_call_tool(ctx: &Ctx, tool_name: &str, args: &Value) -> Result<String, String> {
    // tool_name: mcp__<server>__<tool>
    let rest = tool_name.strip_prefix("mcp__").unwrap_or(tool_name);
    let Some(sep) = rest.find("__") else {
        return Err(format!("ชื่อเครื่องมือ MCP ไม่ถูกต้อง: {tool_name}"));
    };
    let server_sanitized = &rest[..sep];
    let mcp_tool = &rest[sep + 2..];
    let srv = server_cfgs(ctx).into_iter()
        .find(|s| sanitize(&s.name) == server_sanitized)
        .ok_or_else(|| format!("ไม่พบ MCP server `{server_sanitized}` ใน config"))?;
    let real_tool = srv_tool_name(ctx, &srv, mcp_tool);
    let res = call_server(&srv, "tools/call", json!({"name": real_tool, "arguments": args}))?;
    Ok(crate::tools::trunc(&format_mcp_result(&res), 30000))
}

fn srv_tool_name(_ctx: &Ctx, srv: &ServerCfg, sanitized: &str) -> String {
    // สร้างชื่อจริงจาก tools/list ปัจจุบัน เทียบแบบ sanitize แล้ว
    if let Ok(list) = call_server(srv, "tools/list", json!({})) {
        if let Some(tools) = list.get("tools").and_then(|v| v.as_array()) {
            for t in tools {
                if let Some(n) = t.get("name").and_then(|v| v.as_str()) {
                    if sanitize(n) == sanitized {
                        return n.to_string();
                    }
                }
            }
        }
    }
    sanitized.to_string()
}

fn format_mcp_result(res: &Value) -> String {
    if let Some(content) = res.get("content").and_then(|v| v.as_array()) {
        let mut out = String::new();
        for c in content {
            match c.get("type").and_then(|v| v.as_str()) {
                Some("text") => out.push_str(c.get("text").and_then(|v| v.as_str()).unwrap_or("")),
                _ => out.push_str(&c.to_string()),
            }
            out.push('\n');
        }
        out
    } else {
        res.to_string()
    }
}

pub fn mcp_tool(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
    match action {
        "list" => {
            let servers = server_cfgs(ctx);
            if servers.is_empty() {
                return Ok("ไม่ได้ตั้งค่า MCP server ไว้ (เพิ่มใน config.json หัวข้อ mcp_servers: [{name, command, args}])".into());
            }
            let mut out = String::new();
            for srv in &servers {
                out.push_str(&format!("เซิร์ฟเวอร์ `{}` ({})\n", srv.name, srv.command));
                match call_server(srv, "tools/list", json!({})) {
                    Ok(list) => {
                        if let Some(tools) = list.get("tools").and_then(|v| v.as_array()) {
                            for t in tools {
                                out.push_str(&format!("  - {}: {}\n",
                                    t.get("name").and_then(|v| v.as_str()).unwrap_or("?"),
                                    t.get("description").and_then(|v| v.as_str()).unwrap_or("")));
                            }
                        }
                    }
                    Err(e) => out.push_str(&format!("  เชื่อมต่อไม่ได้: {e}\n")),
                }
            }
            Ok(out)
        }
        "call" => {
            let server_name = args.get("server").and_then(|v| v.as_str()).unwrap_or("");
            let tool = args.get("tool").and_then(|v| v.as_str()).unwrap_or("");
            let arg_str = args.get("arguments").and_then(|v| v.as_str()).unwrap_or("{}");
            if server_name.is_empty() || tool.is_empty() {
                return Err("ต้องระบุ server และ tool".into());
            }
            let srv = server_cfgs(ctx).into_iter().find(|s| s.name == server_name)
                .ok_or_else(|| format!("ไม่พบ MCP server `{server_name}`"))?;
            let arguments: Value = serde_json::from_str(arg_str).unwrap_or_else(|_| json!({}));
            let res = call_server(&srv, "tools/call", json!({"name": tool, "arguments": arguments}))?;
            Ok(crate::tools::trunc(&format_mcp_result(&res), 30000))
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (list|call)")),
    }
}

// ---------------- skills ----------------
pub struct Skill {
    pub name: String,
    pub description: String,
    pub dir: PathBuf,
    pub file: PathBuf,
}

pub fn skill_dirs(ctx: &Ctx) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    dirs.push(ctx.cfg.dir.join("skills"));
    dirs.push(ctx.cwd.join(".xenoarg").join("skills"));
    dirs.push(ctx.cwd.join("skills"));
    if let Some(extra) = ctx.cfg.raw.get("skills_dirs").and_then(|v| v.as_array()) {
        for e in extra {
            if let Some(s) = e.as_str() {
                dirs.push(resolve(ctx, s));
            }
        }
    }
    dirs
}

fn parse_frontmatter(text: &str) -> (HashMap<String, String>, String) {
    let mut map = HashMap::new();
    let mut body = text.to_string();
    if let Some(rest) = text.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let fm = &rest[..end];
            for line in fm.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    map.insert(k.trim().to_string(), v.trim().trim_matches('"').trim_matches('\'').to_string());
                }
            }
            body = rest[end + 4..].trim_start_matches('\n').to_string();
        }
    }
    (map, body)
}

pub fn list_skills(ctx: &Ctx) -> Vec<Skill> {
    let mut out = Vec::new();
    for base in skill_dirs(ctx) {
        let rd = match fs::read_dir(&base) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            let dir_name = e.file_name().to_string_lossy().to_string();
            let candidates = [p.join("SKILL.md"), p.join("skill.md"), p.clone()];
            for cand in &candidates {
                if cand.is_file() && cand.extension().map(|x| x == "md").unwrap_or(false) {
                    if let Ok(text) = fs::read_to_string(cand) {
                        let (fm, _) = parse_frontmatter(&text);
                        out.push(Skill {
                            name: fm.get("name").cloned().unwrap_or(dir_name.clone()),
                            description: fm.get("description").cloned().unwrap_or_default(),
                            dir: if p.is_dir() { p.clone() } else { cand.parent().unwrap_or(&p).to_path_buf() },
                            file: cand.clone(),
                        });
                    }
                    break;
                }
            }
        }
    }
    out
}

pub fn skill_index_text(ctx: &Ctx) -> String {
    let skills = list_skills(ctx);
    if skills.is_empty() {
        return String::new();
    }
    let mut out = "\nสกิลที่ติดตั้งอยู่ (โหลดรายละเอียดด้วยเครื่องมือ skills action=load):\n".to_string();
    for s in &skills {
        out.push_str(&format!("- {}: {}\n", s.name, s.description));
    }
    out
}

pub fn skills_tool(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
    match action {
        "list" | "index" => {
            let skills = list_skills(ctx);
            if skills.is_empty() {
                return Ok(format!("ไม่พบสกิล — วางโฟลเดอร์สกิล (มี SKILL.md) ได้ที่: {}\nหรือโฟลเดอร์ .xenoarg/skills ในโปรเจกต์", ctx.cfg.dir.join("skills").display()));
            }
            let mut out = format!("สกิลทั้งหมด {} รายการ:\n", skills.len());
            for s in &skills {
                out.push_str(&format!("- {} — {} ({})\n", s.name, s.description, s.file.display()));
            }
            Ok(out)
        }
        "load" => {
            let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.is_empty() {
                return Err("ต้องระบุ name ของสกิล (ดูรายการด้วย action=list)".into());
            }
            let skills = list_skills(ctx);
            let found = skills.iter().find(|s| s.name == name)
                .or_else(|| skills.iter().find(|s| s.dir.file_name().map(|n| n.to_string_lossy() == name).unwrap_or(false)));
            match found {
                Some(s) => {
                    let text = fs::read_to_string(&s.file).map_err(|e| e.to_string())?;
                    let (_, body) = parse_frontmatter(&text);
                    Ok(format!("[สกิล `{}` โหลดจาก {}]\n{}", s.name, s.file.display(), crate::tools::trunc(&body, 30000)))
                }
                None => Err(format!("ไม่พบสกิล `{name}` (รายการที่มี: {})", skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))),
            }
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (list|load)")),
    }
}

// กันเตือนฟังก์ชัน read_line ไม่ถูกใช้ในบางเส้นทาง
#[allow(dead_code)]
fn _unused(_d: Duration) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frontmatter_parsed() {
        let text = "---\nname: code-review\ndescription: ตรวจโค้ดแบบละเอียด\n---\nเนื้อหาใช้จริง";
        let (fm, body) = parse_frontmatter(text);
        assert_eq!(fm.get("name").map(|s| s.as_str()), Some("code-review"));
        assert!(body.contains("เนื้อหาใช้จริง"));
    }

    #[test]
    fn sanitize_names() {
        assert_eq!(sanitize("my server!"), "my-server-");
    }
}
