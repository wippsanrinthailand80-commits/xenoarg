use crate::agent::{self, ChatOpts, EventSink, Runtime};
use crate::config::AppConfig;
use crate::permissions::Mode;
use crate::provider::{is_closed_model, supports_effort, HttpProvider};
use crate::store::Store;
use crate::tools::Ctx;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};

struct PendingMap(pub Mutex<HashMap<String, mpsc::Sender<Value>>>);

fn uid(prefix: &str) -> String {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos()).unwrap_or(0);
    format!("{prefix}-{}-{}", std::process::id(), n)
}

pub fn run() -> i32 {
    let cfg = match AppConfig::load() {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("โหลด config ไม่ได้: {e}");
            return 1;
        }
    };
    let store = Arc::new(Store::new(cfg.dir.clone()));
    let runtime = Arc::new(agent::Runtime::new(cfg.clone(), store.clone()));

    let (line_tx, line_rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let reader = BufReader::new(stdin.lock());
        for line in reader.lines() {
            match line {
                Ok(l) => {
                    if line_tx.send(l).is_err() { break; }
                }
                Err(_) => break,
            }
        }
    });

    let pending = Arc::new(PendingMap(Mutex::new(HashMap::new())));
    let (ev_tx, ev_rx) = mpsc::channel::<Value>();
    let current_cancel: Arc<Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>> =
        Arc::new(Mutex::new(None));
    let mut chat_active = false;

    let out = std::io::stdout();
    let mut writer = std::io::BufWriter::new(out.lock());

    loop {
        // ส่งอีเวนต์ที่ค้างอยู่ทั้งหมดก่อน
        loop {
            match ev_rx.try_recv() {
                Ok(ev) => {
                    let is_final = matches!(ev.get("type").and_then(|v| v.as_str()), Some("done") | Some("error"));
                    if is_final {
                        chat_active = false;
                        *current_cancel.lock().unwrap() = None;
                    }
                    let _ = writeln!(writer, "{}", ev.to_string());
                    let _ = writer.flush();
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    return 0;
                }
            }
        }

        match line_rx.recv_timeout(std::time::Duration::from_millis(30)) {
            Ok(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                let v: Value = match serde_json::from_str(&line) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = writeln!(writer, "{}", json!({"error": format!("JSON ไม่ถูกต้อง: {e}")}));
                        let _ = writer.flush();
                        continue;
                    }
                };
                // ตอบคำถาม confirm/ask ที่ค้างอยู่?
                if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                    let got = {
                        let mut map = pending.0.lock().unwrap();
                        map.remove(id)
                    };
                    if let Some(tx) = got {
                        let result = v.get("result").cloned().unwrap_or(Value::Null);
                        let _ = tx.send(result);
                        continue;
                    }
                }
                if let Some(id) = v.get("id").and_then(|x| x.as_str()) {
                    if v.get("method").is_none() {
                        // คำตอบที่ไม่มีคำถามค้างอยู่ — ข้าม
                        let _ = id;
                        continue;
                    }
                }
                let id = v.get("id").cloned().unwrap_or(Value::Null);
                let method = v.get("method").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let params = v.get("params").cloned().unwrap_or_else(|| json!({}));

                match method.as_str() {
                    "shutdown" => {
                        let _ = writeln!(writer, "{}", json!({"id": id, "result": {"ok": true}}));
                        let _ = writer.flush();
                        return 0;
                    }
                    "ping" => {
                        reply(&mut writer, &id, json!({"ok": true, "name": "Xenoarg", "version": env!("CARGO_PKG_VERSION")}));
                    }
                    "state" => {
                        reply(&mut writer, &id, state_value(&runtime, &params));
                    }
                    "validate_selection" => {
                        reply(&mut writer, &id, validate_value(&runtime, &params));
                    }
                    "list_models" => {
                        let name = params.get("provider").and_then(|x| x.as_str()).map(|s| s.to_string());
                        match runtime.cfg.provider(name.as_deref()) {
                            Some(pcfg) => {
                                let prov = HttpProvider::new(pcfg.clone());
                                match prov.list_models() {
                                    Ok(models) => reply(&mut writer, &id, json!({"provider": pcfg.name, "models": models})),
                                    Err(e) => reply_err(&mut writer, &id, runtime.cfg.redact(&e)),
                                }
                            }
                            None => reply_err(&mut writer, &id, format!("ไม่พบ provider `{}`", name.unwrap_or_default())),
                        }
                    }
                    "subagents" => {
                        let sessions: Vec<Value> = store.list_sessions().into_iter()
                            .filter(|s| s.get("id").and_then(|v| v.as_str()).map(|id| id.contains("-sub")).unwrap_or(false))
                            .collect();
                        reply(&mut writer, &id, json!({
                            "active": runtime.gate.active_count(),
                            "max": runtime.gate.max(),
                            "sessions": sessions,
                        }));
                    }
                    "tools" => {
                        let mode_s = params.get("mode").and_then(|x| x.as_str()).unwrap_or("vibe");
                        let mode = Mode::parse(mode_s).unwrap_or(Mode::Vibe);
                        reply(&mut writer, &id, json!({"mode": mode.id(), "tools": crate::tools::tool_names_for_mode(mode)}));
                    }
                    "new_session" => {
                        let sid = store.new_session_id();
                        reply(&mut writer, &id, json!({"session_id": sid}));
                    }
                    "list_sessions" => {
                        reply(&mut writer, &id, json!({"sessions": store.list_sessions()}));
                    }
                    "doctor" => {
                        reply(&mut writer, &id, agent::doctor_info(&runtime));
                    }
                    "cancel" => {
                        if let Some(c) = current_cancel.lock().unwrap().as_ref() {
                            c.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        reply(&mut writer, &id, json!({"ok": true}));
                    }
                    "chat" => {
                        if chat_active {
                            reply_err(&mut writer, &id, "กำลังทำงานอยู่ ส่ง Esc เพื่อหยุดก่อน หรือรอให้จบ".into());
                            continue;
                        }
                        let message = params.get("message").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        if message.trim().is_empty() {
                            reply_err(&mut writer, &id, "ข้อความว่างเปล่า".into());
                            continue;
                        }
                        chat_active = true;
                        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        *current_cancel.lock().unwrap() = Some(cancel.clone());
                        reply(&mut writer, &id, json!({"started": true}));
                        spawn_chat(runtime.clone(), store.clone(), params, message, cancel, ev_tx.clone(), pending.clone());
                    }
                    _ => reply_err(&mut writer, &id, format!("ไม่รู้จัก method `{method}`")),
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return 0,
        }
    }
}

fn reply<W: Write>(w: &mut W, id: &Value, result: Value) {
    let _ = writeln!(w, "{}", json!({"id": id, "result": result}));
    let _ = w.flush();
}
fn reply_err<W: Write>(w: &mut W, id: &Value, msg: String) {
    let _ = writeln!(w, "{}", json!({"id": id, "error": msg}));
    let _ = w.flush();
}

fn state_value(runtime: &Runtime, params: &Value) -> Value {
    let cfg = &runtime.cfg;
    let providers: Vec<Value> = cfg.providers().iter().map(|p| json!({
        "name": p.name, "type": p.kind, "base_url": p.base_url,
        "has_key": p.api_key.is_some(), "supports_effort": p.supports_effort,
        "default_model": p.default_model,
    })).collect();
    let provider_name = params.get("provider").and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| cfg.setting_str("default_provider", ""));
    let pcfg = cfg.provider(Some(&provider_name));
    let model = params.get("model").and_then(|v| v.as_str()).map(|s| s.to_string())
        .unwrap_or_else(|| pcfg.as_ref().and_then(|p| p.default_model.clone()).unwrap_or_default());
    json!({
        "name": "Xenoarg",
        "version": env!("CARGO_PKG_VERSION"),
        "providers": providers,
        "provider": provider_name,
        "model": model,
        "mode": params.get("mode").and_then(|v| v.as_str()).unwrap_or_else(|| match cfg.setting_str("default_mode", "vibe").as_str() {
            "plan" => "plan", "build" => "build", _ => "vibe",
        }),
        "effort": params.get("effort").and_then(|v| v.as_str()).unwrap_or_else(|| cfg.setting_str("default_effort", "medium").leak_str()),
        "lang": params.get("lang").and_then(|v| v.as_str()).unwrap_or_else(|| match cfg.setting_str("default_lang", "th").as_str() { "en" => "en", _ => "th" }),
        "efforts": crate::config::EFFORTS,
        "modes": Mode::all().iter().map(|m| json!({"id": m.id(), "name": m.name()})).collect::<Vec<_>>(),
        "max_steps": cfg.setting_u64("max_steps", 25),
        "max_subagents": cfg.setting_u64("max_subagents", 2),
        "home": cfg.dir.display().to_string(),
    })
}

fn validate_value(runtime: &Runtime, params: &Value) -> Value {
    let mode_s = params.get("mode").and_then(|v| v.as_str()).unwrap_or("vibe");
    let mode = Mode::parse(mode_s).unwrap_or(Mode::Vibe);
    let pname = params.get("provider").and_then(|v| v.as_str()).unwrap_or("");
    let model = params.get("model").and_then(|v| v.as_str()).unwrap_or("");
    let pcfg = runtime.cfg.provider(Some(pname));
    let (closed, effort_ok) = match &pcfg {
        Some(p) => (is_closed_model(p, model), supports_effort(p, model)),
        None => (false, false),
    };
    let warn_closed = mode == Mode::Build && closed && !model.is_empty();
    json!({
        "mode": mode.id(),
        "provider": pname,
        "model": model,
        "closed_model": closed,
        "show_closed_warning": warn_closed,
        "effort_supported": effort_ok,
        "warning_text": if warn_closed { agent::CLOSED_WARNING } else { "" },
    })
}

fn spawn_chat(
    runtime: Arc<Runtime>,
    store: Arc<Store>,
    params: Value,
    message: String,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    ev_tx: mpsc::Sender<Value>,
    pending: Arc<PendingMap>,
) {
    std::thread::spawn(move || {
        let mode_s = params.get("mode").and_then(|v| v.as_str()).unwrap_or("vibe").to_string();
        let mode = Mode::parse(&mode_s).unwrap_or(Mode::Vibe);
        let provider_name = params.get("provider").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_string());
        let model = params.get("model").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let effort = params.get("effort").and_then(|v| v.as_str()).unwrap_or("medium").to_string();
        let is_sub = params.get("subagent").and_then(|v| v.as_bool()).unwrap_or(false);
        let lang_raw = params.get("lang").and_then(|v| v.as_str()).unwrap_or("th");
        let lang = if lang_raw.to_lowercase().starts_with("en") { "en" } else { "th" }.to_string();
        let session = params.get("session_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
            .map(|s| s.to_string()).unwrap_or_else(|| store.new_session_id());
        let max_steps = runtime.cfg.setting_u64("max_steps", 25) as usize;

        // confirm/ask ผ่าน UI: ส่งคำถามออกไปแล้วรอคำตอบตาม id
        let ev_tx_confirm = ev_tx.clone();
        let pending_confirm = pending.clone();
        let confirm: crate::tools::ConfirmFn = Arc::new(move |prompt: &str| -> bool {
            let id = uid("confirm");
            let (tx, rx) = mpsc::channel::<Value>();
            pending_confirm.0.lock().unwrap().insert(id.clone(), tx);
            let _ = ev_tx_confirm.send(json!({"type": "confirm_request", "id": id, "prompt": prompt}));
            match rx.recv_timeout(std::time::Duration::from_secs(600)) {
                Ok(v) => v.get("confirm").and_then(|x| x.as_bool())
                    .or_else(|| v.get("yes").and_then(|x| x.as_bool()))
                    .or_else(|| v.get("answer").and_then(|x| x.as_str()).map(|s| s.trim().eq_ignore_ascii_case("y") || s.trim().eq_ignore_ascii_case("yes")))
                    .unwrap_or(false),
                Err(_) => false,
            }
        });
        let ev_tx_ask = ev_tx.clone();
        let pending_ask = pending.clone();
        let ask: crate::tools::AskFn = Arc::new(move |question: &str| -> String {
            let id = uid("ask");
            let (tx, rx) = mpsc::channel::<Value>();
            pending_ask.0.lock().unwrap().insert(id.clone(), tx);
            let _ = ev_tx_ask.send(json!({"type": "ask_request", "id": id, "question": question}));
            match rx.recv_timeout(std::time::Duration::from_secs(600)) {
                Ok(v) => v.get("answer").and_then(|x| x.as_str())
                    .or_else(|| v.get("text").and_then(|x| x.as_str()))
                    .unwrap_or("").to_string(),
                Err(_) => String::new(),
            }
        });

        let ctx = Ctx {
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            mode,
            store: store.clone(),
            cfg: runtime.cfg.clone(),
            confirm,
            ask,
            cancel: cancel.clone(),
            session: session.clone(),
            depth: if is_sub { 1 } else { 0 },
            spawn_subagent: None,
        };
        let history = store.load_session(&session);
        let opts = ChatOpts {
            mode,
            provider_name,
            model,
            effort,
            max_steps,
            session: session.clone(),
            lang,
            subagent: is_sub,
        };
        let ev_tx_sink = ev_tx.clone();
        let sink: EventSink = Arc::new(move |ev: Value| {
            let _ = ev_tx_sink.send(ev);
        });
        let result = agent::run_chat(&runtime, &ctx, &history, &message, &opts, &sink);
        match result {
            Ok(_) => { /* done ส่งจาก agent แล้ว */ }
            Err(e) => {
                if e != "cancelled" {
                    let _ = ev_tx.send(json!({"type": "error", "message": e, "session_id": session}));
                }
            }
        }
    });
}

trait LeakStr {
    fn leak_str(&self) -> &'static str;
}
impl LeakStr for String {
    fn leak_str(&self) -> &'static str {
        Box::leak(self.clone().into_boxed_str())
    }
}
