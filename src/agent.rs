use crate::config::AppConfig;
use crate::ext;
use crate::permissions::Mode;
use crate::provider::{HttpProvider, ToolCall};
use crate::store::Store;
use crate::tools::{self, Ctx};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

pub type EventSink = Arc<dyn Fn(Value) + Send + Sync>;

pub const CLOSED_WARNING: &str = "คุณกำลังใช้โมเดลปิด บริษัทส่วนใหญ่ห้ามนำคำตอบไปเทรนโมเดลแข่ง บัญชีอาจถูกลงโทษ การกดรับทราบไม่ใช่การได้รับอนุญาต โปรดอ่านเงื่อนไขของผู้ให้บริการ";

/// ตัวจำกัดจำนวน subagent พร้อมกัน (ค่าเริ่มต้น 2 ตั้งค่าได้)
pub struct SubagentGate {
    active: Mutex<usize>,
    cond: Condvar,
    max: usize,
}

impl SubagentGate {
    pub fn new(max: usize) -> SubagentGate {
        SubagentGate { active: Mutex::new(0), cond: Condvar::new(), max: max.max(1) }
    }
    pub fn acquire(&self) {
        let mut a = self.active.lock().unwrap();
        while *a >= self.max {
            a = self.cond.wait(a).unwrap();
        }
        *a += 1;
    }
    pub fn release(&self) {
        let mut a = self.active.lock().unwrap();
        *a = a.saturating_sub(1);
        self.cond.notify_all();
    }
    pub fn active_count(&self) -> usize {
        *self.active.lock().unwrap()
    }
    pub fn max(&self) -> usize {
        self.max
    }
}

pub struct Runtime {
    pub cfg: Arc<AppConfig>,
    pub store: Arc<Store>,
    pub gate: Arc<SubagentGate>,
}

impl Runtime {
    pub fn new(cfg: Arc<AppConfig>, store: Arc<Store>) -> Runtime {
        let max = cfg.setting_u64("max_subagents", 2) as usize;
        Runtime { gate: Arc::new(SubagentGate::new(max)), cfg, store }
    }
}

#[derive(Clone)]
pub struct ChatOpts {
    pub mode: Mode,
    pub provider_name: Option<String>,
    pub model: String,
    pub effort: String,
    pub max_steps: usize,
    pub session: String,
    pub lang: String,
    pub subagent: bool,
}

pub fn resolve_model(runtime: &Runtime, provider_name: &Option<String>, requested: &str) -> Result<(crate::config::ProviderCfg, String), String> {
    let cfgp = runtime.cfg.provider(provider_name.as_deref())
        .ok_or_else(|| "ยังไม่มี provider ใน config (ดูคำสั่ง `xenoarg providers`)".to_string())?;
    if !requested.trim().is_empty() {
        return Ok((cfgp, requested.to_string()));
    }
    if let Some(d) = cfgp.default_model.clone() {
        return Ok((cfgp, d));
    }
    // ลองถาม provider ตรง ๆ เอาตัวแรก (เคส Ollama ในเครื่องที่ยังไม่ได้ตั้งโมเดล)
    let prov = HttpProvider::new(cfgp.clone());
    match prov.list_models() {
        Ok(models) if !models.is_empty() => Ok((cfgp, models[0].clone())),
        _ => Err(format!("ยังไม่ได้ระบุโมเดลของ provider `{}` และตั้งค่า default_model ไว้ ให้ระบุด้วย --model หรือกด ALT+M ใน UI", cfgp.name)),
    }
}

/// คำสั่งภาษาให้โมเดลตอบตามภาษาที่ผู้ใช้เลือกใน UI (/lang)
pub fn language_instruction(lang: &str) -> &'static str {
    if lang.to_lowercase().starts_with("en") {
        "ตอบเป็นภาษาอังกฤษง่าย ๆ (Respond in simple English). ชื่อคำสั่ง/โค้ด/เส้นทางไฟล์คงเดิมตามต้นฉบับ"
    } else {
        "ตอบเป็นภาษาไทยง่าย ๆ ชื่อคำสั่ง/โค้ด/เส้นทางไฟล์คงเดิมตามต้นฉบับ"
    }
}

fn system_prompt(runtime: &Runtime, ctx: &Ctx, opts: &ChatOpts) -> String {
    let who = if opts.subagent {
        "คุณคือ subagent ของ Xenoarg ทำงานที่ได้รับมอบหมายให้จบแล้วสรุปผลสั้น ๆ กลับไปหา agent หลัก"
    } else {
        "คุณคือ Xenoarg ผู้ช่วยเขียนโปรแกรมบนมือถือของผู้ใช้ ใช้เครื่องมือที่มีให้ทำงานจริงและรายงานผลทดสอบ"
    };
    let mut p = format!("{}\n{}\n{}\n", who, language_instruction(&opts.lang), opts.mode.prompt_rules());
    p.push_str("กฎเหล็ก: ห้ามอ้างว่าทำสิ่งที่ไม่ได้ทำจริงกับเครื่องมือ ให้เรียกเครื่องมือแล้วอ่านผลก่อนสรุป งานที่แตะไฟล์ให้ทำทีละขั้นตอนและตรวจผลด้วยเครื่องมืออ่าน/ทดสอบ\n");
    let idx = ext::skill_index_text(ctx);
    if !idx.is_empty() {
        p.push_str(&idx);
    }
    let _ = runtime;
    p
}

/// แยก tool calls จากข้อความ (สำรองโมเดลที่ไม่รองรับ native tool calling)
pub fn parse_text_tool_calls(text: &str) -> (String, Vec<ToolCall>) {
    let mut clean = String::new();
    let mut calls: Vec<ToolCall> = Vec::new();
    let mut rest = text;
    loop {
        match rest.find("```") {
            None => {
                clean.push_str(rest);
                break;
            }
            Some(start) => {
                clean.push_str(&rest[..start]);
                let after = &rest[start + 3..];
                match after.find("```") {
                    None => {
                        clean.push_str(&rest[start..]);
                        break;
                    }
                    Some(end_rel) => {
                        let block = &after[..end_rel];
                        let parsed = parse_block_json(block);
                        match parsed {
                            Some(block_calls) if !block_calls.is_empty() => {
                                calls.extend(block_calls);
                            }
                            _ => {
                                clean.push_str("```");
                                clean.push_str(block);
                                clean.push_str("```");
                            }
                        }
                        rest = &after[end_rel + 3..];
                    }
                }
            }
        }
    }
    // JSON เปล่า ๆ ทั้งข้อความ {tool_calls:[...]}
    if calls.is_empty() {
        if let Ok(v) = serde_json::from_str::<Value>(text.trim()) {
            if let Some(cs) = extract_calls(&v) {
                if !cs.is_empty() {
                    return (String::new(), cs);
                }
            }
        }
    }
    (clean, calls)
}

fn parse_block_json(block: &str) -> Option<Vec<ToolCall>> {
    let trimmed = block.trim().trim_start_matches("json").trim().trim_start_matches("tool").trim();
    let v: Value = serde_json::from_str(trimmed).ok()?;
    extract_calls(&v)
}

fn extract_calls(v: &Value) -> Option<Vec<ToolCall>> {
    if let Some(tcs) = v.get("tool_calls").and_then(|x| x.as_array()) {
        let mut out = Vec::new();
        for (i, tc) in tcs.iter().enumerate() {
            let name = tc.get("name").and_then(|x| x.as_str())
                .or_else(|| tc.pointer("/function/name").and_then(|x| x.as_str()))
                .unwrap_or("").to_string();
            if name.is_empty() { continue; }
            let args = tc.get("arguments").cloned()
                .or_else(|| tc.get("args").cloned())
                .or_else(|| tc.pointer("/function/arguments").cloned())
                .unwrap_or_else(|| json!({}));
            let args = if let Some(s) = args.as_str() {
                serde_json::from_str(s).unwrap_or_else(|_| json!({}))
            } else { args };
            out.push(ToolCall { id: format!("text-{i}"), name, args });
        }
        return Some(out);
    }
    if let Some(name) = v.get("tool").and_then(|x| x.as_str()).or_else(|| v.get("name").and_then(|x| x.as_str())) {
        let args = v.get("arguments").cloned().or_else(|| v.get("args").cloned()).unwrap_or_else(|| json!({}));
        let args = if let Some(s) = args.as_str() { serde_json::from_str(s).unwrap_or_else(|_| json!({})) } else { args };
        return Some(vec![ToolCall { id: "text-0".into(), name: name.to_string(), args }]);
    }
    None
}

pub fn internal_calls_json(calls: &[ToolCall]) -> Value {
    json!(calls.iter().map(|c| json!({"id": c.id, "name": c.name, "args": c.args})).collect::<Vec<_>>())
}

/// รันวงจรแชตหนึ่งรอบจนจบ (ส่งอีเวนต์ token/tool ระหว่างทางผ่าน sink)
pub fn run_chat(
    runtime: &Runtime,
    base_ctx: &Ctx,
    history: &[Value],
    user_text: &str,
    opts: &ChatOpts,
    sink: &EventSink,
) -> Result<String, String> {
    let (pcfg, model) = resolve_model(runtime, &opts.provider_name, &opts.model)?;
    let provider = HttpProvider::new(pcfg.clone());

    let mut ctx = base_ctx.clone();
    ctx.mode = opts.mode;
    ctx.session = opts.session.clone();

    // โหลดเครื่องมือ MCP ตามโหมด (Plan ไม่โหลดเครื่องมือภายนอก)
    let mcp_defs: Vec<Value> = if opts.mode == Mode::Plan {
        Vec::new()
    } else {
        ext::dynamic_mcp_defs(&ctx)
    };
    let mut tool_defs = tools::tools_for_mode(opts.mode, &mcp_defs);
    for d in tool_defs.iter_mut() {
        if let Some(o) = d.as_object_mut() {
            o.remove("_mcp_server");
            o.remove("_mcp_tool");
        }
    }

    // subagent spawner (ใช้สิทธิ์ตาม ctx ปัจจุบัน = โหมดปัจจุบัน)
    let rt = runtime.clone_runtime();
    ctx.spawn_subagent = Some(Arc::new(move |c: &Ctx, task: String| {
        spawn_subagent_task(&rt, c, task)
    }));

    let store = &runtime.store;
    let user_msg = json!({"role": "user", "content": user_text});
    store.append_message(&opts.session, &user_msg);

    let mut msgs: Vec<Value> = Vec::new();
    msgs.push(json!({"role": "system", "content": system_prompt(runtime, &ctx, opts)}));
    for h in history {
        let role = h.get("role").and_then(|v| v.as_str()).unwrap_or("");
        if ["user", "assistant", "tool"].contains(&role) {
            msgs.push(h.clone());
        }
    }
    msgs.push(user_msg.clone());

    let mut step = 0usize;
    loop {
        if ctx.cancel.load(Ordering::Relaxed) {
            sink(json!({"type": "error", "message": "หยุดโดยผู้ใช้ (Esc)"}));
            return Err("cancelled".into());
        }
        if step >= opts.max_steps {
            let msg = format!("หยุดวงจรเอง: ครบ {} รอบ (max_steps) แล้ว ผู้ใช้อาจสั่งงานต่อได้ในแชตเดิม", opts.max_steps);
            sink(json!({"type": "error", "message": msg.clone()}));
            return Err(msg);
        }
        step += 1;
        sink(json!({"type": "step", "step": step, "max_steps": opts.max_steps,
            "provider": pcfg.name, "model": model, "mode": opts.mode.name()}));

        let sink2 = sink.clone();
        let mut on_delta = move |t: &str| {
            sink2(json!({"type": "token", "text": t}));
        };
        let reply = provider.chat(&model, &msgs, &tool_defs, &opts.effort, &ctx.cancel, &mut on_delta);
        let reply = match reply {
            Ok(r) => r,
            Err(e) => {
                if e == "cancelled" {
                    sink(json!({"type": "error", "message": "หยุดโดยผู้ใช้ (Esc)"}));
                    return Err("cancelled".into());
                }
                let msg = runtime.cfg.redact(&format!("เรียกโมเดล {}:{} ไม่สำเร็จ: {}", pcfg.name, model, e));
                sink(json!({"type": "error", "message": msg.clone()}));
                return Err(msg);
            }
        };

        let (clean_text, mut calls) = if reply.tool_calls.is_empty() {
            let (c, cs) = parse_text_tool_calls(&reply.text);
            (c, cs)
        } else {
            (reply.text.clone(), reply.tool_calls.clone())
        };

        if calls.is_empty() {
            let final_text = clean_text.trim().to_string();
            let amsg = json!({"role": "assistant", "content": final_text});
            store.append_message(&opts.session, &amsg);
            sink(json!({"type": "done", "text": final_text, "session_id": opts.session}));
            return Ok(final_text);
        }

        let amsg = json!({"role": "assistant", "content": clean_text, "tool_calls": internal_calls_json(&calls)});
        store.append_message(&opts.session, &amsg);
        msgs.push(amsg);
        // ตัดข้อความยาวใน assistant ที่ส่งกลับโมเดลในรอบถัดไปไม่ให้บวม (เก็บ text สั้น ๆ ไว้)
        // (msgs ใช้ amsg ด้านบนอยู่แล้ว)

        // รันเครื่องมือทีละตัว ส่งผลกลับเป็นข้อความ tool
        let call_list: Vec<ToolCall> = std::mem::take(&mut calls);
        for call in &call_list {
            if ctx.cancel.load(Ordering::Relaxed) {
                sink(json!({"type": "error", "message": "หยุดโดยผู้ใช้ (Esc)"}));
                return Err("cancelled".into());
            }
            sink(json!({"type": "tool_start", "name": call.name, "args": call.args}));
            // ป้องกัน subagent ซ้อนชั้นเกินไป
            let result = if call.name == "subagent" && ctx.depth >= 2 {
                "⛔ subagent เรียก subagent ซ้อนเกิน 2 ชั้นไม่ได้".to_string()
            } else {
                tools::execute(&ctx, &call.name, &call.args).unwrap_or_else(|e| format!("ผิดพลาด: {e}"))
            };
            sink(json!({"type": "tool_result", "name": call.name,
                "result": tools::trunc(&result, 4000)}));
            let tmsg = json!({"role": "tool", "tool_call_id": call.id, "name": call.name, "content": result});
            store.append_message(&opts.session, &tmsg);
            msgs.push(tmsg);
        }
    }
}

impl Runtime {
    pub fn clone_runtime(&self) -> Runtime {
        Runtime { cfg: self.cfg.clone(), store: self.store.clone(), gate: self.gate.clone() }
    }
}

/// สั่งงาน subagent: รันแชตใหม่แบบแยก ใช้โหมดปัจจุบันจาก ctx พ่อ จับอีเวนต์ส่งต่อแบบมีป้าย
pub fn spawn_subagent_task(runtime: &Runtime, parent: &Ctx, task: String) -> Result<String, String> {
    if parent.depth >= 2 {
        return Ok("⛔ subagent เรียก subagent ซ้อนเกิน 2 ชั้นไม่ได้".into());
    }
    runtime.gate.acquire();
    let result = (|| {
        let session = format!("{}-sub{}", parent.session, crate::now_secs_pub());
        let mut sub_ctx = parent.clone();
        sub_ctx.depth = parent.depth + 1;
        sub_ctx.session = session.clone();
        let opts = ChatOpts {
            mode: parent.mode,
            provider_name: None,
            model: String::new(),
            effort: runtime.cfg.setting_str("default_effort", "medium"),
            max_steps: (parent.cfg.setting_u64("max_steps", 25) as usize).min(25),
            session: session.clone(),
            lang: runtime.cfg.setting_str("default_lang", "th"),
            subagent: true,
        };
        // อีเวนต์ของ subagent ถูกกลืนไว้เป็นสรุป จะส่ง tool_start ของพ่อผ่าน callback พ่ออยู่แล้ว
        let sink: EventSink = Arc::new(|_| {});
        match crate::agent::run_chat(runtime, &sub_ctx, &[], &task, &opts, &sink) {
            Ok(text) => Ok(format!("[subagent เสร็จ] งาน: {task}\nผลสรุป: {text}")),
            Err(e) => Ok(format!("[subagent จบไม่สมบูรณ์] งาน: {task}\nข้อผิดพลาด: {e}")),
        }
    })();
    runtime.gate.release();
    result
}

pub fn doctor_info(runtime: &Runtime) -> Value {
    let cfg = &runtime.cfg;
    let providers: Vec<Value> = cfg.providers().iter().map(|p| json!({
        "name": p.name, "type": p.kind, "base_url": p.base_url,
        "has_key": p.api_key.is_some(), "supports_effort": p.supports_effort,
        "default_model": p.default_model,
    })).collect();
    json!({
        "name": "Xenoarg",
        "version": env!("CARGO_PKG_VERSION"),
        "home": cfg.dir.display().to_string(),
        "config_file": cfg.dir.join("config.json").display().to_string(),
        "secrets_file": cfg.dir.join("secrets.json").display().to_string(),
        "default_provider": cfg.setting_str("default_provider", ""),
        "default_mode": cfg.setting_str("default_mode", "vibe"),
        "default_effort": cfg.setting_str("default_effort", "medium"),
        "max_steps": cfg.setting_u64("max_steps", 25),
        "max_subagents": cfg.setting_u64("max_subagents", 2),
        "providers": providers,
        "tools_by_mode": {
            "plan": crate::tools::tool_names_for_mode(Mode::Plan),
            "vibe": crate::tools::tool_names_for_mode(Mode::Vibe),
            "build": crate::tools::tool_names_for_mode(Mode::Build),
        },
        "sessions": runtime.store.list_sessions().len(),
        "memory_items": runtime.store.memory_list().len(),
        "note": "doctor นี้ไม่ได้ทดสอบการเชื่อมต่อเครือข่าย — ใช้ `xenoarg models <provider>` เพื่อทดสอบจริง (key ไม่ถูกแสดง)"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fenced_tool_json() {
        let text = "เดี๋ยวอ่านให้\n```json\n{\"tool_calls\":[{\"name\":\"read\",\"arguments\":{\"path\":\"a.txt\"}}]}\n```\nรอแป๊บ";
        let (clean, calls) = parse_text_tool_calls(text);
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "read");
        assert_eq!(calls[0].args.get("path").and_then(|v| v.as_str()), Some("a.txt"));
        assert!(clean.contains("เดี๋ยวอ่านให้"));
        assert!(!clean.contains("tool_calls"));
    }

    #[test]
    fn parse_plain_answer_no_calls() {
        let (clean, calls) = parse_text_tool_calls("ตอบธรรมดา ไม่มีเครื่องมือ");
        assert!(calls.is_empty());
        assert!(clean.contains("ตอบธรรมดา"));
    }

    #[test]
    fn language_instruction_matches_lang() {
        assert!(language_instruction("th").contains("ภาษาไทย"));
        assert!(language_instruction("en").contains("English"));
        assert!(language_instruction("").contains("ภาษาไทย"));
    }

    #[test]
    fn gate_limits_concurrency() {
        let g = SubagentGate::new(2);
        g.acquire();
        g.acquire();
        assert_eq!(g.active_count(), 2);
        g.release();
        assert_eq!(g.active_count(), 1);
        g.release();
        assert_eq!(g.active_count(), 0);
    }
}
