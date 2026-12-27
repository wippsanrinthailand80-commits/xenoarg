use crate::config::AppConfig;
use crate::permissions::{dangerous_reason, is_readonly_command, Mode};
use crate::store::Store;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type ConfirmFn = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type AskFn = Arc<dyn Fn(&str) -> String + Send + Sync>;
pub type SpawnFn = Arc<dyn Fn(&Ctx, String) -> Result<String, String> + Send + Sync>;

#[derive(Clone)]
pub struct Ctx {
    pub cwd: PathBuf,
    pub mode: Mode,
    pub store: Arc<Store>,
    pub cfg: Arc<AppConfig>,
    pub confirm: ConfirmFn,
    pub ask: AskFn,
    pub cancel: Arc<AtomicBool>,
    pub session: String,
    pub depth: usize,
    pub spawn_subagent: Option<SpawnFn>,
}

impl Ctx {
    pub fn confirm_prompt(&self, prompt: &str) -> bool {
        (self.confirm)(prompt)
    }
    pub fn denied(&self, what: &str) -> String {
        format!("⛔ ผู้ใช้ไม่อนุญาต: {what} (ยังไม่ได้ทำอะไร)")
    }
}

pub fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}\n…(ตัดทอน เหลือ {max} ตัวอักษรแรก)")
    }
}

pub fn command_exists(name: &str) -> bool {
    if name.contains('/') {
        return Path::new(name).exists();
    }
    std::env::var("PATH").unwrap_or_default().split(':').any(|d| {
        let p = Path::new(d).join(name);
        p.exists() && {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                p.metadata().map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
            }
            #[cfg(not(unix))]
            {
                true
            }
        }
    })
}

pub fn resolve(ctx: &Ctx, p: &str) -> PathBuf {
    let path = Path::new(p);
    if path.is_absolute() { path.to_path_buf() } else { ctx.cwd.join(path) }
}

pub fn run_capture(prog: &str, args: &[&str], cwd: &Path, timeout_secs: u64) -> (i32, String) {
    match Command::new(prog).args(args).current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped()).stderr(Stdio::piped())
        .output()
    {
        Ok(o) => {
            let _ = timeout_secs;
            let mut s = String::from_utf8_lossy(&o.stdout).to_string();
            let e = String::from_utf8_lossy(&o.stderr).to_string();
            if !e.trim().is_empty() {
                if !s.is_empty() { s.push('\n'); }
                s.push_str(&e);
            }
            (o.status.code().unwrap_or(-1), s)
        }
        Err(e) => (-1, format!("รัน `{prog}` ไม่ได้: {e}")),
    }
}

fn run_capture_timeout(prog: &str, args: &[&str], cwd: &Path, timeout: Duration) -> (i32, String) {
    let mut cmd = Command::new(prog);
    cmd.args(args).current_dir(cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (-1, format!("รัน `{prog}` ไม่ได้: {e}")),
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut s = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let mut buf = Vec::new();
                    let _ = so.read_to_end(&mut buf);
                    s.push_str(&String::from_utf8_lossy(&buf));
                }
                if let Some(mut se) = child.stderr.take() {
                    let mut buf = Vec::new();
                    let _ = se.read_to_end(&mut buf);
                    let e = String::from_utf8_lossy(&buf).to_string();
                    if !e.trim().is_empty() { s.push('\n'); s.push_str(&e); }
                }
                return (status.code().unwrap_or(-1), s);
            }
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return (-2, format!("หมดเวลา {} วินาที (ถูกหยุด)", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return (-1, format!("รอโปรเซสไม่ได้: {e}")),
        }
    }
}

// ---------------- registry ----------------
pub struct ToolDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub params: Value,
}

fn p_obj(props: Vec<(&'static str, Value)>, required: &[&'static str]) -> Value {
    let mut o = serde_json::Map::new();
    for (k, v) in props {
        o.insert(k.to_string(), v);
    }
    json!({"type": "object", "properties": Value::Object(o), "required": required})
}
fn s(desc: &str) -> Value { json!({"type":"string","description":desc}) }
fn i(desc: &str) -> Value { json!({"type":"integer","description":desc}) }
fn b(desc: &str) -> Value { json!({"type":"boolean","description":desc}) }

pub fn registry() -> Vec<ToolDef> {
    use Mode::*;
    let _ = [Plan, Vibe, Build];
    vec![
        ToolDef { name: "read", desc: "อ่านไฟล์ข้อความ (ระบุ offset/limit เป็นบรรทัดเริ่ม/จำนวนบรรทัดได้)", params: p_obj(vec![("path", s("เส้นทางไฟล์")), ("offset", i("บรรทัดเริ่ม (1-based)")), ("limit", i("จำนวนบรรทัดสูงสุด"))], &["path"]) },
        ToolDef { name: "write", desc: "เขียนไฟล์ใหม่หรือเขียนทับทั้งไฟล์ สร้างโฟลเดอร์แม่ให้อัตโนมัติ", params: p_obj(vec![("path", s("เส้นทางไฟล์")), ("content", s("เนื้อหา"))], &["path", "content"]) },
        ToolDef { name: "edit", desc: "แก้ไฟล์แทนที่ข้อความเดิม (old_string) ด้วยข้อความใหม่ ต้องตรงเป๊ะและพบครั้งเดียว", params: p_obj(vec![("path", s("เส้นทาง")), ("old_string", s("ข้อความเดิมเป๊ะ ๆ")), ("new_string", s("ข้อความใหม่"))], &["path", "old_string", "new_string"]) },
        ToolDef { name: "patch", desc: "ใช้ unified diff แก้ไฟล์ (รองรับหลาย hunk ในไฟล์เดียว)", params: p_obj(vec![("path", s("เส้นทาง")), ("patch", s("unified diff"))], &["path", "patch"]) },
        ToolDef { name: "move", desc: "ย้าย/เปลี่ยนชื่อไฟล์หรือโฟลเดอร์", params: p_obj(vec![("src", s("ที่ตั้งเดิม")), ("dst", s("ปลายทาง"))], &["src", "dst"]) },
        ToolDef { name: "delete", desc: "ลบไฟล์หรือโฟลเดอร์ (จะถามผู้ใช้ก่อนเสมอ)", params: p_obj(vec![("path", s("เส้นทางที่จะลบ"))], &["path"]) },
        ToolDef { name: "list", desc: "รายการไฟล์/โฟลเดอร์ในไดเรกทอรี", params: p_obj(vec![("path", s("ไดเรกทอรี (ว่าง = ปัจจุบัน)")), ("all", b("รวมไฟล์ซ่อน"))], &[]) },
        ToolDef { name: "tree", desc: "แสดงโครงสร้างไฟล์แบบต้นไม้", params: p_obj(vec![("path", s("ไดเรกทอรีเริ่ม")), ("max_depth", i("ความลึกสูงสุด"))], &[]) },
        ToolDef { name: "grep", desc: "ค้นหาข้อความด้วย regex ในไฟล์ทั้งหมด", params: p_obj(vec![("pattern", s("regex")), ("path", s("โฟลเดอร์เริ่มค้นหา")), ("include", s("glob กรองชื่อไฟล์ เช่น *.rs"))], &["pattern"]) },
        ToolDef { name: "glob", desc: "ค้นหาไฟล์ด้วยรูปแบบ glob เช่น src/**/*.rs", params: p_obj(vec![("pattern", s("glob")), ("path", s("โฟลเดอร์เริ่ม"))], &["pattern"]) },
        ToolDef { name: "find_symbol", desc: "หานิยามของสัญลักษณ์/ฟังก์ชัน/คลาสตามชื่อ", params: p_obj(vec![("name", s("ชื่อสัญลักษณ์")), ("path", s("โฟลเดอร์เริ่ม"))], &["name"]) },
        ToolDef { name: "find_references", desc: "หาจุดที่ชื่อสัญลักษณ์ถูกอ้างถึงทุกแห่ง", params: p_obj(vec![("name", s("ชื่อสัญลักษณ์")), ("path", s("โฟลเดอร์เริ่ม"))], &["name"]) },
        ToolDef { name: "bash", desc: "รันคำสั่งใน shell (คำสั่งอันตรายจะถามผู้ใช้ก่อน)", params: p_obj(vec![("command", s("คำสั่ง")), ("timeout", i("วินาที (สูงสุด 600)"))], &["command"]) },
        ToolDef { name: "run_background", desc: "รันคำสั่งในเบื้องหลัง คืนหมายเลขงาน (job_id) เอาไว้อ่าน log ทีหลัง", params: p_obj(vec![("command", s("คำสั่ง")), ("label", s("ป้ายชื่อ"))], &["command"]) },
        ToolDef { name: "read_logs", desc: "อ่าน log ของงานเบื้องหลัง หรือไฟล์ log ตามเส้นทาง", params: p_obj(vec![("job_id", s("job_id จาก run_background")), ("path", s("เส้นทางไฟล์ log")), ("tail", i("จำนวนบรรทัดท้าย"))], &[]) },
        ToolDef { name: "kill_process", desc: "หยุดงานเบื้องหลังที่รันอยู่", params: p_obj(vec![("job_id", s("job_id"))], &["job_id"]) },
        ToolDef { name: "git_status", desc: "สถานะ git ปัจจุบัน", params: p_obj(vec![], &[]) },
        ToolDef { name: "git_diff", desc: "ดู diff ของไฟล์ (staged=true ถ้าต้องการ staged)", params: p_obj(vec![("staged", b("staged เท่านั้น")), ("path", s("ไฟล์เฉพาะ"))], &[]) },
        ToolDef { name: "git_commit", desc: "commit การเปลี่ยนแปลงที่ stage ไว้แล้ว (หรือ add_all)", params: p_obj(vec![("message", s("ข้อความ commit")), ("add_all", b("add -A ก่อน commit"))], &["message"]) },
        ToolDef { name: "git_log", desc: "ประวัติ commit ล่าสุด", params: p_obj(vec![("n", i("จำนวน"))], &[]) },
        ToolDef { name: "git_branch", desc: "รายการ/สร้าง/สลับสาขา (action: list|create|switch|delete)", params: p_obj(vec![("action", s("list|create|switch|delete")), ("name", s("ชื่อสาขา"))], &["action"]) },
        ToolDef { name: "git_undo", desc: "ย้อนกลับ: last_commit (ถอย commit ล่าสุดแบบ soft) หรือ restore_file <path>", params: p_obj(vec![("action", s("last_commit|restore_file")), ("path", s("ไฟล์"))], &["action"]) },
        ToolDef { name: "git_push", desc: "push ขึ้น remote (ถามผู้ใช้ก่อนเสมอ)", params: p_obj(vec![("remote", s("remote (origin)")), ("branch", s("สาขา (ว่าง=สาขาปัจจุบัน)"))], &[]) },
        ToolDef { name: "test", desc: "หาและรันเทสต์ของโปรเจกต์อัตโนมัติ (cargo/pytest/npm/make)", params: p_obj(vec![("command", s("คำสั่งเทสต์ระบุเอง (ไม่บังคับ)"))], &[]) },
        ToolDef { name: "lint", desc: "ตรวจโค้ดด้วยลินเตอร์ของโปรเจกต์ (clippy/ruff/eslint ฯลฯ)", params: p_obj(vec![("path", s("เส้นทางเป้าหมาย"))], &[]) },
        ToolDef { name: "format", desc: "จัดรูปแบบโค้ดของโปรเจกต์ (cargo fmt/ruff format/black/prettier)", params: p_obj(vec![("path", s("เส้นทางเป้าหมาย"))], &[]) },
        ToolDef { name: "typecheck", desc: "ตรวจชนิดข้อมูล (cargo check/mypy/tsc --noEmit)", params: p_obj(vec![("path", s("เส้นทางเป้าหมาย"))], &[]) },
        ToolDef { name: "build", desc: "บิลด์โปรเจกต์ (cargo build/npm run build/python -m build/make)", params: p_obj(vec![("command", s("คำสั่งระบุเอง (ไม่บังคับ)"))], &[]) },
        ToolDef { name: "web_search", desc: "ค้นเว็บ คืนผลลัพธ์พร้อมลิงก์และสรุปสั้น ๆ", params: p_obj(vec![("query", s("คำค้น")), ("limit", i("จำนวนผล (สูงสุด 10)"))], &["query"]) },
        ToolDef { name: "web_fetch", desc: "ดึงหน้าเว็บและแปลงเป็นข้อความอ่านง่าย", params: p_obj(vec![("url", s("URL"))], &["url"]) },
        ToolDef { name: "read_docs", desc: "อ่านเอกสารจาก URL หรือไฟล์ในเครื่อง", params: p_obj(vec![("url", s("URL หรือเส้นทางไฟล์"))], &["url"]) },
        ToolDef { name: "todo", desc: "จัดการรายการงาน (action: add|list|done|remove)", params: p_obj(vec![("action", s("add|list|done|remove")), ("text", s("ข้อความงาน")), ("index", i("ลำดับ (1-based) "))], &["action"]) },
        ToolDef { name: "ask_user", desc: "ถามผู้ใช้โดยตรงและรอคำตอบ", params: p_obj(vec![("question", s("คำถาม")), ("options", s("ตัวเลือกคั่นด้วย | (ไม่บังคับ)"))], &["question"]) },
        ToolDef { name: "memory", desc: "จำ/ค้น/ลบข้อมูลระยะยาวของผู้ใช้ (action: remember|recall|search|list|forget)", params: p_obj(vec![("action", s("remember|recall|search|list|forget")), ("text", s("ข้อความที่จะจำ")), ("query", s("คำค้น")), ("id", s("id สำหรับ forget")), ("tags", s("แท็กคั่นด้วย ,"))], &["action"]) },
        ToolDef { name: "subagent", desc: "มอบหมายงานให้ subagent ทำแยกต่างหาก (ใช้สิทธิ์ตามโหมดปัจจุบัน)", params: p_obj(vec![("task", s("งานที่ให้ subagent ทำ"))], &["task"]) },
        ToolDef { name: "install_package", desc: "ติดตั้งแพ็กเกจ (pip/apt/pkg/npm) — ถามผู้ใช้ก่อนเสมอ", params: p_obj(vec![("name", s("ชื่อแพ็กเกจ")), ("manager", s("pip|apt|pkg|npm (ว่าง=เลือกอัตโนมัติ)"))], &["name"]) },
        ToolDef { name: "check_versions", desc: "เช็กเวอร์ชันของแพ็กเกจ/เครื่องมือที่ติดตั้งอยู่", params: p_obj(vec![("names", s("ชื่อ คั่นด้วย ,"))], &["names"]) },
        ToolDef { name: "notify", desc: "ส่งการแจ้งเตือนไปมือถือ (Termux:API)", params: p_obj(vec![("title", s("หัวข้อ")), ("body", s("เนื้อหา"))], &["title"]) },
        ToolDef { name: "clipboard", desc: "อ่าน/เขียนคลิปบอร์ด (action: get|set)", params: p_obj(vec![("action", s("get|set")), ("text", s("ข้อความที่จะวาง"))], &["action"]) },
        ToolDef { name: "battery", desc: "ดูระดับแบตเตอรี่และสถานะชาร์จ (Termux:API หรือ sysfs)", params: p_obj(vec![], &[]) },
        ToolDef { name: "vibrate", desc: "สั่นมือถือ (Termux:API)", params: p_obj(vec![("ms", i("มิลลิวินาที"))], &[]) },
        ToolDef { name: "mcp", desc: "จัดการ MCP servers (action: list ดูเครื่องมือทั้งหมด | call เรียกเครื่องมือของเซิร์ฟเวอร์)", params: p_obj(vec![("action", s("list|call")), ("server", s("ชื่อเซิร์ฟเวอร์")), ("tool", s("ชื่อเครื่องมือของเซิร์ฟเวอร์")), ("arguments", s("JSON arguments เป็นข้อความ"))], &["action"]) },
        ToolDef { name: "skills", desc: "ดู/โหลดสกิล (SKILL.md) เพื่อใช้คำแนะนำเฉพาะทาง (action: list|load)", params: p_obj(vec![("action", s("list|load")), ("name", s("ชื่อสกิล"))], &["action"]) },
    ]
}

pub fn run_capture_timeout_pub(prog: &str, args: &[&str], cwd: &Path, timeout: Duration) -> (i32, String) {
    run_capture_timeout(prog, args, cwd, timeout)
}

const PLAN_TOOLS: &[&str] = &[
    "read", "list", "tree", "grep", "glob", "find_symbol", "find_references",
    "git_status", "git_diff", "git_log", "git_branch", "web_search", "web_fetch",
    "read_docs", "todo", "ask_user", "memory", "subagent", "check_versions",
    "battery", "clipboard", "dataset_search", "skills",
];
const AI_ONLY_TOOLS: &[&str] = &[
    "dataset_search", "dataset_clean", "tokenize", "train", "monitor_training",
    "evaluate", "checkpoint", "quantize", "export_gguf", "upload_hf", "remote_gpu",
];

pub fn allowed_in(name: &str, mode: Mode) -> bool {
    match mode {
        Mode::Plan => PLAN_TOOLS.contains(&name),
        Mode::Vibe => !AI_ONLY_TOOLS.contains(&name),
        Mode::Build => true,
    }
}

/// รายการ tools (รูปแบบภายใน {name,description,parameters}) ตามโหมด + MCP servers ถ้ามี
pub fn tools_for_mode(mode: Mode, mcp_defs: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = registry().iter().filter(|t| allowed_in(t.name, mode))
        .map(|t| json!({"name": t.name, "description": t.desc, "parameters": t.params}))
        .collect();
    if mode != Mode::Plan {
        out.extend(mcp_defs.iter().cloned());
    }
    out
}

pub fn tool_names_for_mode(mode: Mode) -> Vec<String> {
    registry().iter().filter(|t| allowed_in(t.name, mode)).map(|t| t.name.to_string()).collect()
}

// ---------------- arg helpers ----------------
fn gs(args: &Value, k: &str) -> Result<String, String> {
    args.get(k).and_then(|v| v.as_str()).map(|s| s.to_string())
        .ok_or_else(|| format!("ต้องระบุ `{k}`"))
}
fn os(args: &Value, k: &str, def: &str) -> String {
    args.get(k).and_then(|v| v.as_str()).unwrap_or(def).to_string()
}
fn oi(args: &Value, k: &str, def: i64) -> i64 {
    args.get(k).and_then(|v| v.as_i64()).unwrap_or(def)
}
fn ob(args: &Value, k: &str, def: bool) -> bool {
    args.get(k).and_then(|v| v.as_bool()).unwrap_or(def)
}

fn skip_dir(name: &str) -> bool {
    matches!(name, ".git" | "target" | "node_modules" | "__pycache__" | ".venv" | "venv")
}

pub fn walk(dir: &Path, max: usize, out: &mut Vec<PathBuf>) {
    if out.len() >= max {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !skip_dir(&name) {
                walk(&p, max, out);
            }
        } else {
            out.push(p);
            if out.len() >= max {
                return;
            }
        }
    }
}

fn glob_to_regex(pat: &str) -> String {
    let mut r = String::from("^");
    let chars: Vec<char> = pat.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' {
            if i + 1 < chars.len() && chars[i + 1] == '*' {
                r.push_str(".*");
                i += 2;
                if i < chars.len() && chars[i] == '/' { i += 1; }
            } else {
                r.push_str("[^/]*");
                i += 1;
            }
        } else if chars[i] == '?' {
            r.push_str("[^/]");
            i += 1;
        } else {
            r.push_str(&regex::escape(&chars[i].to_string()));
            i += 1;
        }
    }
    r.push('$');
    r
}

fn is_binary(path: &Path) -> bool {
    if let Ok(mut f) = fs::File::open(path) {
        let mut buf = [0u8; 4096];
        if let Ok(n) = f.read(&mut buf) {
            return buf[..n].contains(&0);
        }
    }
    false
}

// ---------------- dispatch ----------------
pub fn execute(ctx: &Ctx, name: &str, args: &Value) -> Result<String, String> {
    if !allowed_in(name, ctx.mode) && !name.starts_with("mcp__") {
        return Ok(format!(
            "⛔ เครื่องมือ `{name}` ไม่ได้รับอนุญาตในโหมด {} (ต้องสลับโหมดก่อน)",
            ctx.mode.name()
        ));
    }
    let r = dispatch(ctx, name, args);
    match r {
        Ok(s) => Ok(ctx.cfg.redact(&trunc(&s, 30000))),
        Err(e) => Ok(format!("ผิดพลาด: {}", ctx.cfg.redact(&e))),
    }
}

fn dispatch(ctx: &Ctx, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "read" => tool_read(ctx, args),
        "write" => tool_write(ctx, args),
        "edit" => tool_edit(ctx, args),
        "patch" => tool_patch(ctx, args),
        "move" => tool_move(ctx, args),
        "delete" => tool_delete(ctx, args),
        "list" => tool_list(ctx, args),
        "tree" => tool_tree(ctx, args),
        "grep" => tool_grep(ctx, args),
        "glob" => tool_glob(ctx, args),
        "find_symbol" => tool_find_symbol(ctx, args),
        "find_references" => tool_find_refs(ctx, args),
        "bash" => tool_bash(ctx, args),
        "run_background" => tool_run_bg(ctx, args),
        "read_logs" => tool_read_logs(ctx, args),
        "kill_process" => tool_kill(ctx, args),
        "git_status" => git(ctx, &["status", "--porcelain=v1", "-b"]),
        "git_diff" => {
            let mut a = vec!["diff"];
            if ob(args, "staged", false) { a.push("--staged"); }
            let p = os(args, "path", "");
            if !p.is_empty() { a.push("--"); a.push(Box::leak(p.into_boxed_str()) as &str); }
            git(ctx, &a)
        }
        "git_commit" => tool_git_commit(ctx, args),
        "git_log" => {
            let n = oi(args, "n", 20).clamp(1, 200);
            git(ctx, &["log", &format!("--max-count={n}"), "--oneline", "--no-color"])
        }
        "git_branch" => tool_git_branch(ctx, args),
        "git_undo" => tool_git_undo(ctx, args),
        "git_push" => tool_git_push(ctx, args),
        "test" => tool_test(ctx, args),
        "lint" => tool_lint(ctx, args),
        "format" => tool_format(ctx, args),
        "typecheck" => tool_typecheck(ctx, args),
        "build" => tool_build(ctx, args),
        "web_search" => crate::aix::web_search(ctx, args),
        "web_fetch" => crate::aix::web_fetch(ctx, args),
        "read_docs" => tool_read_docs(ctx, args),
        "todo" => tool_todo(ctx, args),
        "ask_user" => {
            let q = gs(args, "question")?;
            let opts = os(args, "options", "");
            let prompt = if opts.is_empty() { q } else { format!("{q} (ตัวเลือก: {})", opts.replace('|', ", ")) };
            let ans = (ctx.ask)(&prompt);
            if ans.trim().is_empty() { Ok("(ผู้ใช้ไม่ได้ตอบ)".into()) } else { Ok(format!("คำตอบของผู้ใช้: {ans}")) }
        }
        "memory" => tool_memory(ctx, args),
        "subagent" => {
            let task = gs(args, "task")?;
            match &ctx.spawn_subagent {
                Some(f) => f(ctx, task),
                None => Err("subagent ใช้ไม่ได้ในบริบทนี้".into()),
            }
        }
        "install_package" => tool_install(ctx, args),
        "check_versions" => tool_check_versions(ctx, args),
        "notify" => tool_notify(ctx, args),
        "clipboard" => tool_clipboard(ctx, args),
        "battery" => tool_battery(ctx),
        "vibrate" => tool_vibrate(ctx, args),
        "dataset_search" | "dataset_clean" | "tokenize" | "train" | "monitor_training"
        | "evaluate" | "checkpoint" | "quantize" | "export_gguf" | "upload_hf" | "remote_gpu" => {
            crate::ai::execute_ai(ctx, name, args)
        }
        "mcp" => crate::ext::mcp_tool(ctx, args),
        "skills" => crate::ext::skills_tool(ctx, args),
        _ if name.starts_with("mcp__") => crate::ext::mcp_call_tool(ctx, name, args),
        _ => Err(format!("ไม่รู้จักเครื่องมือ `{name}`")),
    }
}

// ---------------- files ----------------
fn tool_read(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let p = resolve(ctx, &gs(args, "path")?);
    if !p.is_file() {
        return Err(format!("ไม่พบไฟล์ {}", p.display()));
    }
    let content = fs::read_to_string(&p).map_err(|e| format!("อ่านไฟล์ไม่ได้: {e}"))?;
    let offset = oi(args, "offset", 1).max(1) as usize;
    let limit = oi(args, "limit", 2000).max(1) as usize;
    let lines: Vec<&str> = content.lines().collect();
    let start = (offset - 1).min(lines.len());
    let slice = &lines[start..(start + limit).min(lines.len())];
    let mut out = format!("--- {} (บรรทัด {}-{} จาก {})\n", p.display(), start + 1, start + slice.len(), lines.len());
    for (i, l) in slice.iter().enumerate() {
        out.push_str(&format!("{:>5}: {}\n", start + i + 1, l));
    }
    Ok(out)
}

fn tool_write(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let p = resolve(ctx, &gs(args, "path")?);
    let content = gs(args, "content")?;
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&p, &content).map_err(|e| format!("เขียนไฟล์ไม่ได้: {e}"))?;
    Ok(format!("เขียน {} ({} ตัวอักษร)", p.display(), content.chars().count()))
}

fn tool_edit(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let p = resolve(ctx, &gs(args, "path")?);
    let old = gs(args, "old_string")?;
    let new = gs(args, "new_string")?;
    let content = fs::read_to_string(&p).map_err(|e| format!("อ่านไฟล์ไม่ได้: {e}"))?;
    let count = content.matches(&old).count();
    if count == 0 {
        return Err("ไม่พบข้อความเดิมในไฟล์ (ต้องตรงเป๊ะ รวมช่องว่าง/บรรทัดใหม่)".into());
    }
    if count > 1 {
        return Err(format!("ข้อความเดิมพบ {count} ครั้ง ต้องระบุมุมให้เฉพาะกว่านี้"));
    }
    fs::write(&p, content.replacen(&old, &new, 1)).map_err(|e| e.to_string())?;
    Ok(format!("แก้ {} เรียบร้อย", p.display()))
}

fn tool_patch(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let p = resolve(ctx, &gs(args, "path")?);
    let patch_text = gs(args, "patch")?;
    let content = fs::read_to_string(&p).map_err(|e| format!("อ่านไฟล์ไม่ได้: {e}"))?;
    let orig: Vec<String> = content.lines().map(|s| s.to_string()).collect();
    let mut result: Vec<String> = Vec::new();
    let mut orig_idx = 0usize; // 0-based ใน orig
    let mut any_hunk = false;
    let lines: Vec<&str> = patch_text.lines().collect();
    let mut li = 0;
    while li < lines.len() {
        let line = lines[li];
        if let Some(rest) = line.strip_prefix("@@") {
            any_hunk = true;
            // @@ -a[,b] +c[,d] @@
            let nums: Vec<&str> = rest.trim().split([' ', ',']).filter(|s| !s.is_empty()).collect();
            if nums.len() < 2 {
                return Err("หัว hunk ของ patch ไม่ถูกต้อง".into());
            }
            let old_start: i64 = nums[0].trim_start_matches('-').parse().map_err(|_| "เลขบรรทัดใน patch ไม่ถูกต้อง")?;
            let target = (old_start - 1).max(0) as usize;
            if target < orig_idx || target > orig.len() {
                return Err("ตำแหน่ง hunk ใน patch ไม่ตรงกับไฟล์".into());
            }
            while orig_idx < target {
                result.push(orig[orig_idx].clone());
                orig_idx += 1;
            }
            li += 1;
            while li < lines.len() && !lines[li].starts_with("@@") {
                let l = lines[li];
                if let Some(ctx_line) = l.strip_prefix(' ') {
                    if orig_idx >= orig.len() || orig[orig_idx] != ctx_line {
                        return Err(format!("บรรทัดบริบทรอบ ๆ ไม่ตรงที่บรรทัด {} ของไฟล์ ไม่ได้แก้", orig_idx + 1));
                    }
                    result.push(ctx_line.to_string());
                    orig_idx += 1;
                } else if let Some(rm) = l.strip_prefix('-') {
                    if l.starts_with("---") { break; }
                    if orig_idx >= orig.len() || orig[orig_idx] != rm {
                        return Err(format!("บรรทัดที่จะลบไม่ตรงที่บรรทัด {} ของไฟล์ ไม่ได้แก้", orig_idx + 1));
                    }
                    orig_idx += 1;
                } else if let Some(add) = l.strip_prefix('+') {
                    if l.starts_with("+++") { break; }
                    result.push(add.to_string());
                } else if l.starts_with('\\') {
                    // \ No newline at end of file — ข้าม
                } else if l.is_empty() {
                    // บรรทัดว่างใน patch ถือเป็นบริบทว่าง
                    if orig_idx < orig.len() && orig[orig_idx].is_empty() {
                        result.push(String::new());
                        orig_idx += 1;
                    }
                }
                li += 1;
            }
        } else {
            li += 1;
        }
    }
    if !any_hunk {
        return Err("ไม่พบ hunk (@@ ...) ใน patch".into());
    }
    while orig_idx < orig.len() {
        result.push(orig[orig_idx].clone());
        orig_idx += 1;
    }
    let mut out = result.join("\n");
    if content.ends_with('\n') || content.is_empty() {
        out.push('\n');
    }
    fs::write(&p, out).map_err(|e| e.to_string())?;
    Ok(format!("ใช้ patch กับ {} แล้ว", p.display()))
}

fn tool_move(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let src = resolve(ctx, &gs(args, "src")?);
    let dst = resolve(ctx, &gs(args, "dst")?);
    if !src.exists() {
        return Err(format!("ไม่พบต้นทาง {}", src.display()));
    }
    if dst.exists() && !ctx.confirm_prompt(&format!("ปลายทาง {} มีอยู่แล้ว เขียนทับ?", dst.display())) {
        return Ok(ctx.denied("การย้าย/เขียนทับไฟล์"));
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::rename(&src, &dst).or_else(|_| {
        // ข้ามไดรฟ์/ไฟล์ระบบเดียวกันไม่ได้ ใช้ copy+delete
        if src.is_dir() {
            copy_dir(&src, &dst)?;
            fs::remove_dir_all(&src).map_err(|e| e.to_string())
        } else {
            fs::copy(&src, &dst).map(|_| ()).map_err(|e| e.to_string())?;
            fs::remove_file(&src).map_err(|e| e.to_string())
        }
    }).map_err(|e| format!("ย้ายไฟล์ไม่ได้: {e}"))?;
    Ok(format!("ย้าย {} -> {} แล้ว", src.display(), dst.display()))
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for e in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
        let p = e.path();
        let d = dst.join(e.file_name());
        if p.is_dir() { copy_dir(&p, &d)?; } else { fs::copy(&p, &d).map_err(|e| e.to_string())?; }
    }
    Ok(())
}

fn tool_delete(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let p = resolve(ctx, &gs(args, "path")?);
    if !p.exists() {
        return Err(format!("ไม่พบ {}", p.display()));
    }
    if !ctx.confirm_prompt(&format!("ลบ {} {} ? กระทำนี้ย้อนกลับไม่ได้ง่าย ๆ", if p.is_dir() { "โฟลเดอร์" } else { "ไฟล์" }, p.display())) {
        return Ok(ctx.denied(&format!("การลบ {}", p.display())));
    }
    if p.is_dir() {
        fs::remove_dir_all(&p).map_err(|e| format!("ลบโฟลเดอร์ไม่ได้: {e}"))?;
    } else {
        fs::remove_file(&p).map_err(|e| format!("ลบไฟล์ไม่ได้: {e}"))?;
    }
    Ok(format!("ลบ {} แล้ว", p.display()))
}

fn tool_list(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let dir = resolve(ctx, &os(args, "path", "."));
    if !dir.is_dir() {
        return Err(format!("ไม่ใช่โฟลเดอร์: {}", dir.display()));
    }
    let show_all = ob(args, "all", false);
    let mut entries: Vec<PathBuf> = fs::read_dir(&dir).map_err(|e| e.to_string())?
        .flatten().map(|e| e.path()).filter(|p| {
            show_all || !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false)
        }).collect();
    entries.sort();
    let mut out = format!("{} ({} รายการ)\n", dir.display(), entries.len());
    for p in entries {
        let kind = if p.is_dir() { "📁" } else { "📄" };
        let size = if p.is_file() { p.metadata().map(|m| m.len()).unwrap_or(0) } else { 0 };
        out.push_str(&format!("{kind} {} ({size} bytes)\n", p.file_name().unwrap().to_string_lossy()));
    }
    Ok(out)
}

fn tree_rec(dir: &Path, depth: usize, max_depth: usize, out: &mut String, budget: &mut usize) {
    if depth > max_depth || *budget == 0 {
        return;
    }
    let mut entries: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(r) => r.flatten().map(|e| e.path()).collect(),
        Err(_) => return,
    };
    entries.sort();
    for p in entries {
        if *budget == 0 { return; }
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if name.starts_with('.') || skip_dir(&name) && depth == 0 && name == "target" {
            continue;
        }
        *budget -= 1;
        out.push_str(&format!("{}{}{}\n", "  ".repeat(depth), if p.is_dir() { "📁 " } else { "" }, name));
        if p.is_dir() {
            tree_rec(&p, depth + 1, max_depth, out, budget);
        }
    }
}

fn tool_tree(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let dir = resolve(ctx, &os(args, "path", "."));
    let max_depth = oi(args, "max_depth", 3).clamp(1, 10) as usize;
    let mut out = format!("{}\n", dir.display());
    let mut budget = 2000usize;
    tree_rec(&dir, 0, max_depth, &mut out, &mut budget);
    Ok(out)
}

// ---------------- search ----------------
fn collect_files(ctx: &Ctx, args: &Value, max: usize) -> Vec<PathBuf> {
    let start = resolve(ctx, &os(args, "path", "."));
    let mut out = Vec::new();
    if start.is_file() {
        out.push(start);
    } else {
        walk(&start, max, &mut out);
    }
    out
}

fn tool_grep(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let pat = gs(args, "pattern")?;
    let re = Regex::new(&pat).map_err(|e| format!("regex ไม่ถูกต้อง: {e}"))?;
    let include = os(args, "include", "");
    let mut hits = Vec::new();
    for f in collect_files(ctx, args, 5000) {
        if !include.is_empty() {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            if !crate::config::glob_match(&include, &name) { continue; }
        }
        if f.metadata().map(|m| m.len()).unwrap_or(0) > 2_000_000 || is_binary(&f) { continue; }
        if let Ok(content) = fs::read_to_string(&f) {
            for (i, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                    if hits.len() >= 200 { break; }
                }
            }
        }
        if hits.len() >= 200 { break; }
    }
    if hits.is_empty() {
        Ok("ไม่พบผลลัพธ์".into())
    } else {
        Ok(hits.join("\n"))
    }
}

fn tool_glob(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let pat = gs(args, "pattern")?;
    let re = Regex::new(&glob_to_regex(&pat)).map_err(|e| format!("glob ไม่ถูกต้อง: {e}"))?;
    let start = resolve(ctx, &os(args, "path", "."));
    let mut files = Vec::new();
    if start.is_dir() { walk(&start, 10000, &mut files); }
    let mut hits: Vec<String> = files.iter()
        .filter(|f| {
            let rel = f.strip_prefix(&start).unwrap_or(f).to_string_lossy().to_string();
            re.is_match(&rel) || re.is_match(&f.to_string_lossy())
        })
        .map(|f| f.display().to_string()).collect();
    hits.sort();
    hits.truncate(500);
    if hits.is_empty() { Ok("ไม่พบไฟล์".into()) } else { Ok(hits.join("\n")) }
}

pub fn symbol_regex(name: &str) -> Regex {
    let n = regex::escape(name);
    Regex::new(&format!(
        r"(?m)(?:^|\s)(?:pub(?:\([^)]*\))?\s+)?(?:fn|func|def|function|class|interface|struct|enum|trait|type|const|let|var|public|private|protected|static|async|def?\s+{}\b|{}\s*[:=]\s*(?:fn|func))",
        n, n
    )).unwrap_or_else(|_| Regex::new(&n).unwrap())
}

fn tool_find_symbol(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let name = gs(args, "name")?;
    let n = regex::escape(&name);
    let re = Regex::new(&format!(
        r"(?:fn|func|def|function|class|interface|struct|enum|trait|type|impl|const|let|var)\s+(?:\w+\s+)?{}\b|{}\s*=\s*(?:fn|function|\(|\[|class)\b|^{}\s*\(",
        n, n, n
    )).map_err(|e| e.to_string())?;
    let mut hits = Vec::new();
    for f in collect_files(ctx, args, 5000) {
        if is_binary(&f) { continue; }
        if let Ok(content) = fs::read_to_string(&f) {
            for (i, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                    if hits.len() >= 100 { break; }
                }
            }
        }
        if hits.len() >= 100 { break; }
    }
    if hits.is_empty() { Ok(format!("ไม่พบนิยามของ `{name}`")) } else { Ok(hits.join("\n")) }
}

fn tool_find_refs(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let name = gs(args, "name")?;
    let re = Regex::new(&format!(r"\b{}\b", regex::escape(&name))).map_err(|e| e.to_string())?;
    let mut hits = Vec::new();
    for f in collect_files(ctx, args, 5000) {
        if is_binary(&f) { continue; }
        if let Ok(content) = fs::read_to_string(&f) {
            for (i, line) in content.lines().enumerate() {
                if re.is_match(line) {
                    hits.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                    if hits.len() >= 200 { break; }
                }
            }
        }
        if hits.len() >= 200 { break; }
    }
    if hits.is_empty() { Ok(format!("ไม่พบการอ้างถึง `{name}`")) } else { Ok(hits.join("\n")) }
}

// ---------------- terminal ----------------
fn shell_prog() -> String {
    std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "sh".into())
}

fn tool_bash(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let cmd = gs(args, "command")?;
    if ctx.mode == Mode::Plan && !is_readonly_command(&cmd) {
        return Ok(format!("⛔ โหมด Plan รันคำสั่งที่เปลี่ยนแปลงระบบไม่ได้: `{cmd}` (ใช้คำสั่งอ่านอย่างเดียว หรือสลับไป Vibe coding)"));
    }
    if let Some(why) = dangerous_reason(&cmd) {
        if !ctx.confirm_prompt(&format!("คำสั่งอาจอันตราย ({why}):\n{cmd}\nอนุญาตให้รัน?")) {
            return Ok(ctx.denied(&format!("การรัน `{cmd}`")));
        }
    }
    let timeout = oi(args, "timeout", 120).clamp(1, 600) as u64;
    let (code, out) = run_capture_timeout(&shell_prog(), &["-c", &cmd], &ctx.cwd, Duration::from_secs(timeout));
    Ok(format!("[exit {code}] {cmd}\n{}", trunc(&out, 20000)))
}

fn tool_run_bg(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let cmd = gs(args, "command")?;
    let label = os(args, "label", &cmd.chars().take(60).collect::<String>());
    if ctx.mode == Mode::Plan {
        return Ok("⛔ โหมด Plan รันงานเบื้องหลังไม่ได้ (อาจเปลี่ยนแปลงระบบ)".into());
    }
    if let Some(why) = dangerous_reason(&cmd) {
        if !ctx.confirm_prompt(&format!("คำสั่งเบื้องหลังอาจอันตราย ({why}):\n{cmd}\nอนุญาต?")) {
            return Ok(ctx.denied(&format!("การรันพื้นหลัง `{cmd}`")));
        }
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let id = format!("bg-{}-{}", crate::store::Store::new(ctx.store.path().to_path_buf()).new_session_id(), nanos % 100000);
    let id = id.replace("s-", "bg-");
    let log_path = ctx.store.bg_log_path(&id);
    let log_file = fs::OpenOptions::new().create(true).write(true).truncate(true).open(&log_path)
        .map_err(|e| format!("เปิดไฟล์ log ไม่ได้: {e}"))?;
    let log_out = log_file.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(&shell_prog()).args(["-c", &cmd]).current_dir(&ctx.cwd)
        .stdin(Stdio::null()).stdout(Stdio::from(log_out)).stderr(Stdio::from(log_file))
        .spawn().map_err(|e| format!("เริ่มงานเบื้องหลังไม่ได้: {e}"))?;
    let pid = child.id();
    ctx.store.job_put(&json!({
        "id": id, "label": label, "command": cmd, "pid": pid,
        "log": log_path.display().to_string(), "status": "running",
        "started": crate::now_secs_pub()
    }));
    let _ = child.try_wait();
    std::mem::forget(child); // ปล่อยให้รันต่อ ไม่ฆ่าเมื่อ drop (Child drop ไม่ฆ่าอยู่แล้ว แต่กันไว้ชัด ๆ)
    Ok(format!("เริ่มงาน {id} (pid {pid}) แล้ว ดู log ด้วย read_logs job_id={id}"))
}

fn pid_alive(pid: u64) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
        || Command::new("kill").args(["-0", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false)
}

fn tool_read_logs(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let tail = oi(args, "tail", 100).clamp(1, 5000) as usize;
    let jid = os(args, "job_id", "");
    let path_s = os(args, "path", "");
    let path = if !path_s.is_empty() {
        resolve(ctx, &path_s)
    } else if !jid.is_empty() {
        match ctx.store.job_get(&jid) {
            Some(rec) => PathBuf::from(rec.get("log").and_then(|v| v.as_str()).unwrap_or("")),
            None => return Err(format!("ไม่พบงาน {jid}")),
        }
    } else {
        // งานล่าสุด
        let all = ctx.store.jobs_all();
        let latest = all.as_object().and_then(|o| o.values().max_by_key(|r| r.get("started").and_then(|v| v.as_u64()).unwrap_or(0)));
        match latest {
            Some(rec) => PathBuf::from(rec.get("log").and_then(|v| v.as_str()).unwrap_or("")),
            None => return Err("ยังไม่มีงานเบื้องหลัง และไม่ได้ระบุ path".into()),
        }
    };
    let content = fs::read_to_string(&path).map_err(|e| format!("อ่าน log ไม่ได้: {e}"))?;
    let lines: Vec<&str> = content.lines().collect();
    let start = lines.len().saturating_sub(tail);
    let mut status_line = String::new();
    if !jid.is_empty() {
        if let Some(rec) = ctx.store.job_get(&jid) {
            let pid = rec.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
            let st = if pid > 0 && pid_alive(pid) { "running" } else { "finished" };
            status_line = format!("[งาน {jid} สถานะตาม pid: {st}]\n");
        }
    }
    Ok(format!("{status_line}{}", lines[start..].join("\n")))
}

fn tool_kill(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let jid = gs(args, "job_id")?;
    let rec = ctx.store.job_get(&jid).ok_or_else(|| format!("ไม่พบงาน {jid}"))?;
    let pid = rec.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
    if pid == 0 {
        return Err("งานนี้ไม่มี pid".into());
    }
    if !pid_alive(pid) {
        return Ok(format!("งาน {jid} (pid {pid}) จบไปแล้ว"));
    }
    let st = Command::new("kill").args(["-TERM", &pid.to_string()]).status();
    match st {
        Ok(s) if s.success() => Ok(format!("ส่ง SIGTERM ให้งาน {jid} (pid {pid}) แล้ว")),
        _ => Err(format!("หยุดงาน {jid} ไม่ได้ (อาจไม่มีสิทธิ์)")),
    }
}

// ---------------- git ----------------
fn git(ctx: &Ctx, args: &[&str]) -> Result<String, String> {
    let (code, out) = run_capture("git", args, &ctx.cwd, 60);
    if code != 0 && (out.contains("not a git repository") || out.contains("ไม่ใช่")) {
        return Ok(format!("โฟลเดอร์นี้ยังไม่ใช่ git repo ({})", ctx.cwd.display()));
    }
    Ok(format!("[exit {code}]\n{}", trunc(&out, 20000)))
}

fn tool_git_commit(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let msg = gs(args, "message")?;
    if ob(args, "add_all", false) {
        let (c, o) = run_capture("git", &["add", "-A"], &ctx.cwd, 60);
        if c != 0 { return Ok(format!("git add ไม่สำเร็จ: {o}")); }
    }
    let (code, out) = run_capture("git", &["commit", "-m", &msg], &ctx.cwd, 120);
    Ok(format!("[exit {code}]\n{}", trunc(&out, 8000)))
}

fn tool_git_branch(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    let bname = os(args, "name", "");
    match action.as_str() {
        "list" => git(ctx, &["branch", "-a"]),
        "create" => {
            if ctx.mode == Mode::Plan { return Ok("⛔ โหมด Plan สร้างสาขาไม่ได้".into()); }
            if bname.is_empty() { return Err("ต้องระบุ name".into()); }
            git(ctx, &["branch", &bname])
        }
        "switch" => {
            if ctx.mode == Mode::Plan { return Ok("⛔ โหมด Plan สลับสาขาไม่ได้".into()); }
            if bname.is_empty() { return Err("ต้องระบุ name".into()); }
            git(ctx, &["switch", &bname])
        }
        "delete" => {
            if ctx.mode == Mode::Plan { return Ok("⛔ โหมด Plan ลบสาขาไม่ได้".into()); }
            if bname.is_empty() { return Err("ต้องระบุ name".into()); }
            if !ctx.confirm_prompt(&format!("ลบสาขา `{bname}` ?")) { return Ok(ctx.denied("การลบสาขา")); }
            git(ctx, &["branch", "-d", &bname])
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (list|create|switch|delete)")),
    }
}

fn tool_git_undo(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    match action.as_str() {
        "last_commit" => {
            if !ctx.confirm_prompt("ถอย commit ล่าสุดออก (soft reset — ไฟล์ยังอยู่ แต่ต้อง commit ใหม่) อนุญาต?") {
                return Ok(ctx.denied("การ undo commit"));
            }
            git(ctx, &["reset", "--soft", "HEAD~1"])
        }
        "restore_file" => {
            let p = gs(args, "path")?;
            if !ctx.confirm_prompt(&format!("ทิ้งการแก้ในไฟล์ {p} กลับเป็นเวอร์ชันใน commit? (แก้ที่ยังไม่ commit หายหมด)")) {
                return Ok(ctx.denied("การ restore ไฟล์"));
            }
            git(ctx, &["checkout", "--", &p])
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (last_commit|restore_file)")),
    }
}

fn tool_git_push(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let remote = os(args, "remote", "origin");
    let branch = os(args, "branch", "");
    let prompt = if branch.is_empty() {
        format!("push ไป remote `{remote}` ?")
    } else {
        format!("push สาขา `{branch}` ไป remote `{remote}` ?")
    };
    if !ctx.confirm_prompt(&prompt) {
        return Ok(ctx.denied("การ push"));
    }
    if branch.is_empty() {
        git(ctx, &["push", &remote])
    } else {
        git(ctx, &["push", &remote, &branch])
    }
}

// ---------------- checks ----------------
fn exists_at(ctx: &Ctx, name: &str) -> bool {
    ctx.cwd.join(name).exists()
}

fn summary_line(prog_label: &str, code: i32, out: &str) -> String {
    format!("[{prog_label} exit {code}]\n{}", trunc(out, 20000))
}

fn tool_test(ctx: &Ctx, args: &Value) -> Result<String, String> {
    if let Some(c) = args.get("command").and_then(|v| v.as_str()) {
        if !c.is_empty() {
            return tool_bash(ctx, &json!({"command": c, "timeout": 900}));
        }
    }
    let (prog, a): (&str, Vec<&str>) = if exists_at(ctx, "Cargo.toml") {
        ("cargo", vec!["test"])
    } else if exists_at(ctx, "package.json") {
        ("npm", vec!["test"])
    } else if command_exists("pytest") || exists_at(ctx, "pytest.ini") || exists_at(ctx, "tests") {
        let py = if command_exists("python3") { "python3" } else { "python" };
        let has_pytest_mod = run_capture(py, &["-c", "import pytest"], &ctx.cwd, 15).0 == 0;
        if command_exists("pytest") {
            ("pytest", vec!["."])
        } else if has_pytest_mod {
            (py, vec!["-m", "pytest", "."])
        } else {
            let start_dir = if exists_at(ctx, "tests") { "tests" } else { "." };
            (py, vec!["-m", "unittest", "discover", "-s", start_dir, "-v"])
        }
    } else if exists_at(ctx, "Makefile") {
        ("make", vec!["test"])
    } else {
        return Ok("ไม่พบวิธีรันเทสต์อัตโนมัติ (ไม่มี Cargo.toml/package.json/pytest/Makefile) — ระบุคำสั่งเองในพารามิเตอร์ command".into());
    };
    let (code, out) = run_capture_timeout(prog, &a, &ctx.cwd, Duration::from_secs(900));
    Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out))
}

fn tool_lint(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let path = os(args, "path", ".");
    let cand: Vec<(&str, Vec<String>)> = if exists_at(ctx, "Cargo.toml") {
        vec![("cargo", vec!["clippy".into()])]
    } else if exists_at(ctx, "package.json") {
        vec![("eslint", vec![".".into()]), ("npx", vec!["eslint".into(), ".".into()])]
    } else if command_exists("ruff") {
        vec![("ruff", vec!["check".into(), path.clone()])]
    } else if command_exists("flake8") {
        vec![("flake8", vec![path.clone()])]
    } else if command_exists("pylint") {
        vec![("pylint", vec![path.clone()])]
    } else {
        vec![]
    };
    for (prog, a) in &cand {
        if command_exists(prog) {
            let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
            let (code, out) = run_capture_timeout(prog, &refs, &ctx.cwd, Duration::from_secs(600));
            return Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out));
        }
    }
    // ไม่มีลินเตอร์จริง: ใช้ py_compile เช็กไวยากรณ์ และบอกชัดว่าไม่ใช่ lint เต็มรูปแบบ
    let mut files = Vec::new();
    walk(&resolve(ctx, &path), 2000, &mut files);
    let py: Vec<PathBuf> = files.into_iter().filter(|f| f.extension().map(|e| e == "py").unwrap_or(false)).collect();
    if py.is_empty() {
        return Ok("ไม่พบลินเตอร์ที่ติดตั้งอยู่ (ลอง cargo clippy / ruff / eslint) และไม่พบไฟล์ .py ให้ตรวจไวยากรณ์".into());
    }
    let strs: Vec<&str> = py.iter().map(|p| p.to_str().unwrap_or("")).collect();
    let mut a: Vec<&str> = vec!["-m", "py_compile"];
    a.extend(strs.iter().cloned());
    let (code, out) = run_capture("python3", &a, &ctx.cwd, 120);
    Ok(format!("[ตรวจไวยากรณ์เท่านั้น — ไม่มีลินเตอร์ติดตั้งอยู่] exit {code}\n{}", trunc(&out, 8000)))
}

fn tool_format(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let path = os(args, "path", ".");
    let cand: Vec<(&str, Vec<String>)> = if exists_at(ctx, "Cargo.toml") {
        vec![("cargo", vec!["fmt".into()])]
    } else if command_exists("ruff") {
        vec![("ruff", vec!["format".into(), path.clone()])]
    } else if command_exists("black") {
        vec![("black", vec![path.clone()])]
    } else if exists_at(ctx, "package.json") && command_exists("prettier") {
        vec![("prettier", vec!["--write".into(), path.clone()])]
    } else {
        vec![]
    };
    for (prog, a) in &cand {
        if command_exists(prog) {
            let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
            let (code, out) = run_capture_timeout(prog, &refs, &ctx.cwd, Duration::from_secs(600));
            return Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out));
        }
    }
    Ok("ไม่มีตัวจัดรูปแบบที่ติดตั้งอยู่สำหรับโปรเจกต์นี้ (cargo fmt / ruff format / black / prettier) — ไม่ได้แก้ไฟล์ใด ๆ".into())
}

fn tool_typecheck(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let path = os(args, "path", ".");
    let cand: Vec<(&str, Vec<String>)> = if exists_at(ctx, "Cargo.toml") {
        vec![("cargo", vec!["check".into()])]
    } else if exists_at(ctx, "tsconfig.json") && command_exists("tsc") {
        vec![("tsc", vec!["--noEmit".into()])]
    } else if command_exists("mypy") {
        vec![("mypy", vec![path.clone()])]
    } else if command_exists("pyright") {
        vec![("pyright", vec![path.clone()])]
    } else {
        vec![]
    };
    for (prog, a) in &cand {
        if command_exists(prog) {
            let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
            let (code, out) = run_capture_timeout(prog, &refs, &ctx.cwd, Duration::from_secs(900));
            return Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out));
        }
    }
    Ok("ไม่พบตัวตรวจชนิดข้อมูล (cargo check / mypy / pyright / tsc) — ติดตั้งก่อนจึงจะตรวจได้".into())
}

fn tool_build(ctx: &Ctx, args: &Value) -> Result<String, String> {
    if let Some(c) = args.get("command").and_then(|v| v.as_str()) {
        if !c.is_empty() {
            return tool_bash(ctx, &json!({"command": c, "timeout": 1200}));
        }
    }
    let (prog, a): (&str, Vec<&str>) = if exists_at(ctx, "Cargo.toml") {
        ("cargo", vec!["build"])
    } else if exists_at(ctx, "package.json") {
        ("npm", vec!["run", "build"])
    } else if exists_at(ctx, "pyproject.toml") {
        ("python3", vec!["-m", "build"])
    } else if exists_at(ctx, "Makefile") {
        ("make", vec!["build"])
    } else if exists_at(ctx, "setup.py") {
        ("python3", vec!["setup.py", "build"])
    } else {
        return Ok("ไม่พบวิธีบิลด์อัตโนมัติ (ไม่มี Cargo.toml/package.json/pyproject.toml/Makefile) — ระบุคำสั่งเองในพารามิเตอร์ command".into());
    };
    let (code, out) = run_capture_timeout(prog, &a, &ctx.cwd, Duration::from_secs(1200));
    Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out))
}

// ---------------- web local ----------------
fn tool_read_docs(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let u = gs(args, "url")?;
    let p = resolve(ctx, &u);
    if p.is_file() {
        let c = fs::read_to_string(&p).map_err(|e| e.to_string())?;
        return Ok(trunc(&c, 30000));
    }
    crate::aix::web_fetch(ctx, &json!({"url": u}))
}

// ---------------- todo/memory ----------------
fn tool_todo(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    let mut items = ctx.store.todos_get(&ctx.session);
    match action.as_str() {
        "add" => {
            let text = gs(args, "text")?;
            let id = format!("t{}", items.len() + 1);
            items.push(json!({"id": id, "text": text, "done": false}));
            ctx.store.todos_set(&ctx.session, &items);
            Ok(format!("เพิ่มงานแล้ว (ทั้งหมด {} งาน)", items.len()))
        }
        "list" => {
            if items.is_empty() { return Ok("ยังไม่มีรายการงาน".into()); }
            let mut out = String::new();
            for (idx, it) in items.iter().enumerate() {
                let done = it.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
                out.push_str(&format!("{}. [{}] {}\n", idx + 1, if done { "x" } else { " " },
                    it.get("text").and_then(|v| v.as_str()).unwrap_or("")));
            }
            Ok(out)
        }
        "done" => {
            let idx = oi(args, "index", 0);
            if idx < 1 || idx as usize > items.len() { return Err("ลำดับงานไม่ถูกต้อง".into()); }
            items[(idx - 1) as usize]["done"] = json!(true);
            ctx.store.todos_set(&ctx.session, &items);
            Ok(format!("ทำเครื่องหมายงานข้อ {} เสร็จแล้ว", idx))
        }
        "remove" => {
            let idx = oi(args, "index", 0);
            if idx < 1 || idx as usize > items.len() { return Err("ลำดับงานไม่ถูกต้อง".into()); }
            items.remove((idx - 1) as usize);
            ctx.store.todos_set(&ctx.session, &items);
            Ok("ลบงานแล้ว".into())
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (add|list|done|remove)")),
    }
}

fn tool_memory(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    match action.as_str() {
        "remember" => {
            let text = gs(args, "text")?;
            let tags: Vec<String> = os(args, "tags", "").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            let e = ctx.store.memory_add(&text, &tags);
            Ok(format!("จำไว้แล้ว id={} : {}", e.get("id").unwrap(), text))
        }
        "list" | "recall" => {
            let items = ctx.store.memory_list();
            if items.is_empty() { return Ok("ยังไม่มีข้อมูลที่จำไว้".into()); }
            Ok(items.iter().map(|m| format!("- [{}] {} (แท็ก: {})",
                m.get("id").and_then(|v| v.as_str()).unwrap_or(""),
                m.get("text").and_then(|v| v.as_str()).unwrap_or(""),
                m.get("tags").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default())).collect::<Vec<_>>().join("\n"))
        }
        "search" => {
            let q = gs(args, "query")?;
            let hits = ctx.store.memory_search(&q);
            if hits.is_empty() { return Ok(format!("ไม่พบความจำที่เกี่ยวกับ `{q}`")); }
            Ok(hits.iter().map(|m| format!("- [{}] {}", m.get("id").and_then(|v| v.as_str()).unwrap_or(""), m.get("text").and_then(|v| v.as_str()).unwrap_or(""))).collect::<Vec<_>>().join("\n"))
        }
        "forget" => {
            let id = gs(args, "id")?;
            if ctx.store.memory_delete(&id) { Ok(format!("ลบความจำ {id} แล้ว")) } else { Err(format!("ไม่พบความจำ id={id}")) }
        }
        _ => Err(format!("action ไม่รู้จัก: {action}")),
    }
}

// ---------------- packages ----------------
fn tool_install(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let name = gs(args, "name")?;
    let mut mgr = os(args, "manager", "");
    if mgr.is_empty() {
        mgr = if name.starts_with('@') || name.contains('/') { "npm" } else { "pip" }.into();
    }
    if !ctx.confirm_prompt(&format!("ติดตั้งแพ็กเกจ `{name}` ด้วย {mgr} ? (ใช้ข้อมูลเน็ต/พื้นที่ และอาจมีค่าใช้จ่ายเน็ต)")) {
        return Ok(ctx.denied(&format!("การติดตั้ง {name}")));
    }
    let (prog, a): (String, Vec<String>) = match mgr.as_str() {
        "pip" => ("pip3".into(), vec!["install".into(), name.clone()]),
        "npm" => ("npm".into(), vec!["install".into(), "-g".into(), name.clone()]),
        "apt" => ("apt-get".into(), vec!["install".into(), "-y".into(), name.clone()]),
        "pkg" => ("pkg".into(), vec!["install".into(), "-y".into(), name.clone()]),
        other => return Err(format!("manager ไม่รู้จัก: {other} (pip|apt|pkg|npm)")),
    };
    if !command_exists(&prog) {
        return Err(format!("ไม่พบคำสั่ง `{prog}` ในเครื่องนี้ ติดตั้งเครื่องมือแพ็กเกจก่อน"));
    }
    let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
    let (code, out) = run_capture_timeout(&prog, &refs, &ctx.cwd, Duration::from_secs(1200));
    Ok(summary_line(&format!("{prog} {}", a.join(" ")), code, &out))
}

fn tool_check_versions(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let names = gs(args, "names")?;
    let mut out = String::new();
    for raw in names.split(',') {
        let n = raw.trim();
        if n.is_empty() { continue; }
        // ลอง pip show ก่อน (แพ็กเกจ Python) แล้วค่อยลอง <name> --version
        let (code, o) = run_capture("pip3", &["show", n], &ctx.cwd, 30);
        if code == 0 {
            let ver = o.lines().find(|l| l.starts_with("Version:")).unwrap_or("?").trim();
            out.push_str(&format!("{n}: ติดตั้งอยู่ ({ver})\n"));
            continue;
        }
        if command_exists(n) {
            let (_, vo) = run_capture(n, &["--version"], &ctx.cwd, 15);
            let first = vo.lines().next().unwrap_or("").trim();
            out.push_str(&format!("{}: {}\n", n, if first.is_empty() { "พบคำสั่ง (ไม่มีเวอร์ชัน)" } else { first }));
        } else {
            out.push_str(&format!("{n}: ไม่พบในเครื่องนี้\n"));
        }
    }
    Ok(out)
}

// ---------------- Termux:API ----------------
fn tool_notify(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let title = gs(args, "title")?;
    let body = os(args, "body", "");
    if !command_exists("termux-notification") {
        return Err("เครื่องนี้ไม่มี Termux:API (termux-notification) — ใน Termux ติดตั้งแอป Termux:API + แพ็กเกจ termux-api ก่อน".into());
    }
    let mut a = vec!["-t", &title];
    let (code, out) = {
        let mut av: Vec<String> = vec!["-t".into(), title.clone()];
        if !body.is_empty() { av.push("-c".into()); av.push(body.clone()); }
        let refs: Vec<&str> = av.iter().map(|s| s.as_str()).collect();
        a = vec![];
        let _ = a;
        run_capture("termux-notification", &refs, &ctx.cwd, 30)
    };
    if code == 0 { Ok("ส่งการแจ้งเตือนแล้ว".into()) } else { Err(format!("ส่งแจ้งเตือนไม่สำเร็จ: {out}")) }
}

fn tool_clipboard(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    match action.as_str() {
        "get" => {
            for (prog, a) in [("termux-clipboard-get", vec![]), ("pbpaste", vec![]), ("wl-paste", vec![]),
                              ("xclip", vec!["-selection", "clipboard", "-o"]), ("xsel", vec!["--clipboard", "--output"])] {
                if command_exists(prog) {
                    let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
                    let (code, out) = run_capture(prog, &refs, &ctx.cwd, 15);
                    if code == 0 { return Ok(format!("คลิปบอร์ด: {out}")); }
                }
            }
            Err("ไม่พบตัวอ่านคลิปบอร์ด (ลองติดตั้ง termux-api บน Termux)".into())
        }
        "set" => {
            if ctx.mode == Mode::Plan { return Ok("⛔ โหมด Plan เปลี่ยนคลิปบอร์ดไม่ได้".into()); }
            let text = gs(args, "text")?;
            for (prog, a) in [("termux-clipboard-set", vec![]), ("pbcopy", vec![]), ("wl-copy", vec![]),
                              ("xclip", vec!["-selection", "clipboard", "-i"]), ("xsel", vec!["--clipboard", "--input"])] {
                if command_exists(prog) {
                    let refs: Vec<&str> = a.iter().map(|s| &s[..]).collect();
                    let mut child = match Command::new(prog).args(&refs).current_dir(&ctx.cwd)
                        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
                        Ok(c) => c,
                        Err(_) => continue,
                    };
                    if let Some(mut si) = child.stdin.take() {
                        let _ = si.write_all(text.as_bytes());
                    }
                    if let Ok(st) = child.wait() {
                        if st.success() { return Ok("วางลงคลิปบอร์ดแล้ว".into()); }
                    }
                }
            }
            Err("ไม่พบตัวเขียนคลิปบอร์ด (ลองติดตั้ง termux-api บน Termux)".into())
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (get|set)")),
    }
}

fn tool_battery(ctx: &Ctx) -> Result<String, String> {
    if command_exists("termux-battery-status") {
        let (code, out) = run_capture("termux-battery-status", &[], &ctx.cwd, 20);
        if code == 0 { return Ok(out); }
    }
    // sysfs fallback (Linux ทั่วไปรวม proot)
    let base = Path::new("/sys/class/power_supply");
    if let Ok(rd) = fs::read_dir(base) {
        for e in rd.flatten() {
            let d = e.path();
            let cap = fs::read_to_string(d.join("capacity")).unwrap_or_default();
            let st = fs::read_to_string(d.join("status")).unwrap_or_default();
            if !cap.trim().is_empty() {
                return Ok(format!("แบตเตอรี่: {}% ({}) [จาก sysfs {}]", cap.trim(), st.trim(), d.display()));
            }
        }
    }
    Err("อ่านแบตเตอรี่ไม่ได้ (ไม่มี termux-api และไม่พบ sysfs power_supply)".into())
}

fn tool_vibrate(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let ms = oi(args, "ms", 500).clamp(10, 10000);
    if !command_exists("termux-vibrate") {
        return Err("เครื่องนี้ไม่มี termux-vibrate — ใน Termux ติดตั้ง termux-api ก่อน".into());
    }
    let (code, out) = run_capture("termux-vibrate", &["-d", &ms.to_string()], &ctx.cwd, 20);
    if code == 0 { Ok(format!("สั่น {ms} มิลลิวินาทีแล้ว")) } else { Err(format!("สั่นไม่สำเร็จ: {out}")) }
}

// แชร์ให้โมดูลอื่นใช้
pub fn read_text_file(p: &Path) -> Result<String, String> {
    fs::read_to_string(p).map_err(|e| format!("อ่าน {} ไม่ได้: {e}", p.display()))
}

pub fn used_names() -> HashSet<String> {
    registry().iter().map(|t| t.name.to_string()).collect()
}
