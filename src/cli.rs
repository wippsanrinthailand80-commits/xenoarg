use crate::agent::{self, ChatOpts, EventSink, Runtime};
use crate::config::AppConfig;
use crate::permissions::Mode;
use crate::provider::HttpProvider;
use crate::store::Store;
use crate::tools::Ctx;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub fn load_runtime() -> Result<(Arc<AppConfig>, Arc<Runtime>), String> {
    let cfg = Arc::new(AppConfig::load()?);
    let store = Arc::new(Store::new(cfg.dir.clone()));
    Ok((cfg.clone(), Arc::new(agent::Runtime::new(cfg, store))))
}

fn cli_confirm(prompt: &str) -> bool {
    eprint!("{prompt} [y/N] ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return false;
    }
    let t = line.trim().to_lowercase();
    t == "y" || t == "yes" || t == "ตกลง" || t == "ok"
}

fn cli_ask(question: &str) -> String {
    eprint!("{question}\n> ");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    if std::io::stdin().read_line(&mut line).is_err() {
        return String::new();
    }
    line.trim().to_string()
}

pub fn make_ctx(cfg: Arc<AppConfig>, store: Arc<Store>, mode: Mode, session: String, cancel: Arc<AtomicBool>) -> Ctx {
    Ctx {
        cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        mode,
        store,
        cfg,
        confirm: Arc::new(cli_confirm),
        ask: Arc::new(cli_ask),
        cancel,
        session,
        depth: 0,
        spawn_subagent: None,
    }
}

fn print_sink() -> EventSink {
    Arc::new(|ev: Value| {
        match ev.get("type").and_then(|v| v.as_str()) {
            Some("token") => {
                print!("{}", ev.get("text").and_then(|v| v.as_str()).unwrap_or(""));
                let _ = std::io::stdout().flush();
            }
            Some("tool_start") => {
                eprintln!("\n[เครื่องมือ] {} {}", ev.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    ev.get("args").map(|a| a.to_string()).unwrap_or_default());
            }
            Some("tool_result") => {
                eprintln!("[ผลเครื่องมือ {}] {}", ev.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                    ev.get("result").and_then(|v| v.as_str()).unwrap_or("").lines().next().unwrap_or(""));
            }
            Some("step") => {
                eprintln!("[รอบ {}/{} {}:{} โหมด {}]", ev.get("step").and_then(|v| v.as_u64()).unwrap_or(0),
                    ev.get("max_steps").and_then(|v| v.as_u64()).unwrap_or(0),
                    ev.get("provider").and_then(|v| v.as_str()).unwrap_or(""),
                    ev.get("model").and_then(|v| v.as_str()).unwrap_or(""),
                    ev.get("mode").and_then(|v| v.as_str()).unwrap_or(""));
            }
            Some("error") => {
                eprintln!("\n[ผิดพลาด] {}", ev.get("message").and_then(|v| v.as_str()).unwrap_or(""));
            }
            _ => {}
        }
    })
}

struct ChatArgs {
    provider: Option<String>,
    model: String,
    effort: String,
    mode: Mode,
    session: Option<String>,
    message: String,
}

fn parse_chat_args(args: &[String]) -> Result<ChatArgs, String> {
    let mut out = ChatArgs {
        provider: None, model: String::new(), effort: "medium".into(),
        mode: Mode::Vibe, session: None, message: String::new(),
    };
    let mut msg_parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let mut take = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            args.get(*i).cloned().ok_or_else(|| format!("ค่าหายหลัง {a}"))
        };
        match a.as_str() {
            "--provider" => out.provider = Some(take(&mut i)?),
            "--model" => out.model = take(&mut i)?,
            "--effort" => out.effort = take(&mut i)?,
            "--session" => out.session = Some(take(&mut i)?),
            "--mode" => {
                let m = take(&mut i)?;
                out.mode = Mode::parse(&m).ok_or_else(|| format!("โหมดไม่รู้จัก: {m} (plan|vibe|build)"))?;
            }
            _ => msg_parts.push(a.clone()),
        }
        i += 1;
    }
    out.message = msg_parts.join(" ");
    Ok(out)
}

pub fn run_chat_cli(args: &[String]) -> i32 {
    let parsed = match parse_chat_args(args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    if parsed.message.trim().is_empty() {
        eprintln!("ต้องใส่ข้อความสั่งงาน เช่น xenoarg chat \"แก้ไฟล์ main.rs ให้รองรับ...\"");
        return 2;
    }
    let (cfg, runtime) = match load_runtime() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let session = parsed.session.clone().unwrap_or_else(|| runtime.store.new_session_id());
    let ctx = make_ctx(cfg.clone(), runtime.store.clone(), parsed.mode, session.clone(),
        Arc::new(AtomicBool::new(false)));
    let history = runtime.store.load_session(&session);
    let opts = ChatOpts {
        mode: parsed.mode,
        provider_name: parsed.provider.clone(),
        model: parsed.model.clone(),
        effort: parsed.effort.clone(),
        max_steps: cfg.setting_u64("max_steps", 25) as usize,
        session: session.clone(),
        lang: cfg.setting_str("default_lang", "th"),
        subagent: false,
    };
    match agent::run_chat(&runtime, &ctx, &history, &parsed.message, &opts, &print_sink()) {
        Ok(_) => {
            println!("\n[session {session}]");
            0
        }
        Err(e) => {
            if e != "cancelled" {
                eprintln!("จบด้วยการผิดพลาด: {e}");
            }
            1
        }
    }
}

pub fn run_doctor(ping: bool) -> i32 {
    let (cfg, runtime) = match load_runtime() {
        Ok(v) => v,
        Err(e) => {
            println!("โหลด config ไม่ได้: {e}");
            return 1;
        }
    };
    let info = agent::doctor_info(&runtime);
    println!("{}", serde_json::to_string_pretty(&info).unwrap_or_default());
    if ping {
        if let Some(p) = cfg.provider(None) {
            let prov = HttpProvider::new(p.clone());
            match prov.list_models() {
                Ok(models) => println!("ping {} สำเร็จ: พบ {} โมเดล ({})", p.name, models.len(), models.iter().take(5).cloned().collect::<Vec<_>>().join(", ")),
                Err(e) => println!("ping {} ไม่สำเร็จ: {}", p.name, cfg.redact(&e)),
            }
        }
    }
    0
}

pub fn run_tools(mode_s: Option<&str>) -> i32 {
    let mode = mode_s.and_then(Mode::parse).unwrap_or(Mode::Vibe);
    println!("เครื่องมือในโหมด {} ({} รายการ):", mode.name(), crate::tools::tool_names_for_mode(mode).len());
    for n in crate::tools::tool_names_for_mode(mode) {
        println!("  {n}");
    }
    0
}

pub fn run_providers() -> i32 {
    let (cfg, _) = match load_runtime() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    for p in cfg.providers() {
        println!("{} ({}) {} key={} effort={}", p.name, p.kind, p.base_url,
            if p.api_key.is_some() { "มี (ไม่แสดง)" } else { "ไม่มี" },
            if p.supports_effort { "รองรับ" } else { "ไม่รองรับ" });
    }
    println!("ตั้งค่า API key ที่ secrets.json (chmod 0600) ใน {} หรือผ่าน env var — Xenoarg ไม่แสดง key บนจอ", cfg.dir.display());
    0
}

pub fn run_models(provider_name: Option<&str>) -> i32 {
    let (cfg, _) = match load_runtime() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let p = match cfg.provider(provider_name) {
        Some(p) => p,
        None => {
            eprintln!("ไม่พบ provider `{}`", provider_name.unwrap_or(""));
            return 1;
        }
    };
    let prov = HttpProvider::new(p.clone());
    match prov.list_models() {
        Ok(models) => {
            println!("โมเดลของ {} ({} รายการ):", p.name, models.len());
            for m in &models {
                let closed = crate::provider::is_closed_model(&p, m);
                let eff = crate::provider::supports_effort(&p, m);
                println!("  {m} [{}] [effort: {}]", if closed { "โมเดลปิด" } else { "โมเดลเปิด" }, if eff { "รองรับ" } else { "ไม่รองรับ" });
            }
            0
        }
        Err(e) => {
            eprintln!("ดึงรายการโมเดลของ {} ไม่สำเร็จ: {}", p.name, cfg.redact(&e));
            1
        }
    }
}

pub fn run_repl() -> i32 {
    let (cfg, runtime) = match load_runtime() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut mode = Mode::parse(&cfg.setting_str("default_mode", "vibe")).unwrap_or(Mode::Vibe);
    let mut session = runtime.store.new_session_id();
    let provider_name = Some(cfg.setting_str("default_provider", ""));
    let (_, model_guess) = agent::resolve_model(&runtime, &provider_name, "").map(|(_, m)| ((), m)).unwrap_or_else(|_| ((), String::new()));
    println!("Xenoarg REPL (สำรองเมื่อไม่มี Node/UI) — พิมพ์ /help ดูคำสั่ง, /quit ออก");
    let stdin = std::io::stdin();
    for raw_line in stdin.lock().lines() {
        let line = match raw_line {
            Ok(l) => l,
            Err(_) => break,
        };
        let line = line.trim().to_string();
        if line.is_empty() {
            continue;
        }
        match line.as_str() {
            "/quit" | "/exit" => break,
            "/help" => {
                println!("คำสั่ง: /mode สลับโหมด | /new สร้างแชตใหม่ | /doctor ข้อมูลระบบ | /tools รายการเครื่องมือ | /quit ออก\nพิมพ์ข้อความธรรมดาเพื่อคุยกับโมเดล (ใน UI เต็มใช้ Tab, ALT+J/M/X/F, Esc, / เมนู)");
                continue;
            }
            "/mode" => {
                mode = mode.next();
                println!("[โหมด: {}]", mode.name());
                continue;
            }
            "/new" => {
                session = runtime.store.new_session_id();
                println!("[แชตใหม่ {session}]");
                continue;
            }
            "/doctor" => {
                println!("{}", serde_json::to_string_pretty(&agent::doctor_info(&runtime)).unwrap());
                continue;
            }
            "/tools" => {
                run_tools(Some(mode.id()));
                continue;
            }
            _ => {}
        }
        println!("[{} | {} | {} | effort {}]", mode.name(),
            provider_name.as_deref().unwrap_or(""), if model_guess.is_empty() { "ไม่ระบุโมเดล" } else { &model_guess },
            cfg.setting_str("default_effort", "medium"));
        let ctx = make_ctx(cfg.clone(), runtime.store.clone(), mode, session.clone(), Arc::new(AtomicBool::new(false)));
        let history = runtime.store.load_session(&session);
        let opts = ChatOpts {
            mode,
            provider_name: provider_name.clone(),
            model: model_guess.clone(),
            effort: cfg.setting_str("default_effort", "medium"),
            max_steps: cfg.setting_u64("max_steps", 25) as usize,
            session: session.clone(),
            lang: cfg.setting_str("default_lang", "th"),
            subagent: false,
        };
        match agent::run_chat(&runtime, &ctx, &history, &line, &opts, &print_sink()) {
            Ok(_) => println!(),
            Err(e) => eprintln!("ผิดพลาด: {e}"),
        }
    }
    0
}

pub fn usage() -> &'static str {
    "Xenoarg 1.0.0 — coding agent สำหรับมือถือ (Termux/proot)\n\n\
USAGE:\n  xenoarg                       เปิด UI เต็ม (TypeScript) หรือ REPL สำรอง\n  \
xenoarg chat [ตัวเลือก] <ข้อความ>   คุย/สั่งงานแบบไม่เปิด UI (ใช้ในสคริปต์ได้)\n  \
xenoarg repl                        REPL สำรองในตัว\n  \
xenoarg doctor [--ping]             ตรวจระบบ/การตั้งค่า (ไม่แสดง API key)\n  \
xenoarg providers                   รายการ provider (ไม่แสดง key)\n  \
xenoarg models [provider]           รายการโมเดลจาก provider จริง\n  \
xenoarg tools [--mode plan|vibe|build]  รายการเครื่องมือตามโหมด\n  \
xenoarg serve                       JSON-RPC สำหรับ UI (ปกติ UI เรียกเอง)\n  \
xenoarg --version | --help\n\n\
ตัวเลือกของ chat: --mode plan|vibe|build --provider ชื่อprovider --model ชื่อโมเดล --effort low|medium|high --session <id>\n\n\
ใน UI เต็ม: Tab สลับโหมด, Home/End เลื่อนแชต, Esc หยุด, / เมนูคำสั่ง,\n\
ALT+J เลือก provider, ALT+M เลือกโมเดล, ALT+X ปรับ effort, ALT+F ส่งงานให้ subagent"
}

pub fn version_value() -> Value {
    json!({"name": "Xenoarg", "version": env!("CARGO_PKG_VERSION")})
}
