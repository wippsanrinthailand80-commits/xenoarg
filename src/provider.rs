use crate::config::{glob_match, ProviderCfg};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
}

const OPEN_PREFIXES: &[&str] = &[
    "llama", "mistral", "mixtral", "qwen", "gemma", "phi-", "phi3", "phi4",
    "deepseek-r", "deepseek-llm", "deepseek-coder", "falcon", "vicuna", "yi-",
    "zephyr", "openchat", "dolphin", "starling", "command-r", "solar", "tinyllama",
];
const CLOSED_PREFIXES: &[&str] = &[
    "gpt-", "claude", "gemini", "grok", "chatgpt", "o1", "o3", "o4",
];

/// โมเดลรองรับการปรับ effort ไหม (config กำหนดเป็นหลัก)
pub fn supports_effort(cfg: &ProviderCfg, model: &str) -> bool {
    if !cfg.supports_effort {
        return false;
    }
    if cfg.effort_unsupported.iter().any(|p| glob_match(p, model)) {
        return false;
    }
    if !cfg.effort_models.is_empty() {
        return cfg.effort_models.iter().any(|p| glob_match(p, model));
    }
    true
}

/// โมเดลเป็นโมเดลปิดไหม: รายการใน config ชนะเสมอ ไม่ระบุใช้ heuristic จากชื่อ
pub fn is_closed_model(cfg: &ProviderCfg, model: &str) -> bool {
    if cfg.closed_models.iter().any(|p| glob_match(p, model)) {
        return true;
    }
    if cfg.open_models.iter().any(|p| glob_match(p, model)) {
        return false;
    }
    let m = model.rsplit('/').next().unwrap_or(model).to_lowercase();
    if OPEN_PREFIXES.iter().any(|p| m.starts_with(p)) {
        return false;
    }
    if CLOSED_PREFIXES.iter().any(|p| m.starts_with(p)) {
        return true;
    }
    // ไม่รู้จักชื่อ: Ollama ในเครื่องถือเป็นเปิด ค่าย API อื่นถือเป็นปิด (เตือนไว้ก่อนปลอดภัยกว่า)
    cfg.kind != "ollama"
}

fn effort_budget(effort: &str) -> u32 {
    match effort {
        "low" => 1024,
        "high" => 16384,
        _ => 4096,
    }
}

fn make_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(600))
        .timeout_write(Duration::from_secs(60))
        .build()
}

pub struct HttpProvider {
    pub cfg: ProviderCfg,
}

impl HttpProvider {
    pub fn new(cfg: ProviderCfg) -> HttpProvider {
        HttpProvider { cfg }
    }

    fn apply_auth(&self, req: ureq::Request) -> ureq::Request {
        let mut r = req;
        for (k, v) in &self.cfg.extra_headers {
            r = r.set(k, v);
        }
        if let Some(key) = &self.cfg.api_key {
            r = match self.cfg.kind.as_str() {
                "anthropic" => r.set("x-api-key", key).set("anthropic-version", "2023-06-01"),
                "google" => r.set("x-goog-api-key", key),
                "ollama" => r,
                _ => r.set("Authorization", &format!("Bearer {key}")),
            };
        } else if self.cfg.kind == "anthropic" {
            r = r.set("anthropic-version", "2023-06-01");
        }
        r
    }

    fn err_text(&self, e: ureq::Error) -> String {
        match e {
            ureq::Error::Status(code, resp) => {
                let body = resp.into_string().unwrap_or_default();
                let body: String = body.chars().take(500).collect();
                format!("HTTP {code}: {body}")
            }
            ureq::Error::Transport(t) => format!("เชื่อมต่อไม่ได้: {}", t.message().unwrap_or("unknown error")),
        }
    }

    pub fn list_models(&self) -> Result<Vec<String>, String> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let url = match self.cfg.kind.as_str() {
            "ollama" => format!("{base}/api/tags"),
            "anthropic" => format!("{base}/models"),
            "google" => format!("{base}/models"),
            _ => format!("{base}/models"),
        };
        let resp = self.apply_auth(make_agent().get(&url)).call().map_err(|e| self.err_text(e))?;
        let body: Value = resp.into_json().map_err(|e| format!("อ่านคำตอบรายการโมเดลไม่ได้: {e}"))?;
        let mut out = Vec::new();
        match self.cfg.kind.as_str() {
            "ollama" => {
                if let Some(a) = body.get("models").and_then(|v| v.as_array()) {
                    for m in a {
                        if let Some(n) = m.get("name").and_then(|v| v.as_str()) { out.push(n.to_string()); }
                    }
                }
            }
            "google" => {
                if let Some(a) = body.get("models").and_then(|v| v.as_array()) {
                    for m in a {
                        if let Some(n) = m.get("name").and_then(|v| v.as_str()) {
                            out.push(n.trim_start_matches("models/").to_string());
                        }
                    }
                }
            }
            _ => {
                if let Some(a) = body.get("data").and_then(|v| v.as_array()) {
                    for m in a {
                        if let Some(n) = m.get("id").and_then(|v| v.as_str()) { out.push(n.to_string()); }
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn chat(
        &self,
        model: &str,
        msgs: &[Value],
        tools: &[Value],
        effort: &str,
        cancel: &AtomicBool,
        on_delta: &mut dyn FnMut(&str),
    ) -> Result<Reply, String> {
        match self.cfg.kind.as_str() {
            "ollama" => self.chat_ollama(model, msgs, tools, effort, cancel, on_delta),
            "anthropic" => self.chat_anthropic(model, msgs, tools, effort, cancel, on_delta),
            "google" => self.chat_google(model, msgs, tools, effort, cancel, on_delta),
            _ => self.chat_openai(model, msgs, tools, effort, cancel, on_delta),
        }
    }

    // ---------- OpenAI-compatible ----------
    fn openai_messages(&self, msgs: &[Value]) -> Vec<Value> {
        msgs.iter().map(|m| {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            match role {
                "assistant" => {
                    let mut o = json!({"role": "assistant", "content": m.get("content").cloned().unwrap_or_else(|| json!(""))});
                    if let Some(tcs) = m.get("tool_calls").and_then(|v| v.as_array()) {
                        if !tcs.is_empty() {
                            o["tool_calls"] = json!(tcs.iter().map(|tc| json!({
                                "id": tc.get("id").cloned().unwrap_or_else(|| json!("call_x")),
                                "type": "function",
                                "function": {"name": tc.get("name").cloned().unwrap_or_else(|| json!("")),
                                             "arguments": tc.get("args").map(|a| a.to_string()).unwrap_or_else(|| "{}".into())}
                            })).collect::<Vec<_>>());
                        }
                    }
                    o
                }
                "tool" => json!({"role": "tool",
                    "tool_call_id": m.get("tool_call_id").cloned().unwrap_or_else(|| json!("call_x")),
                    "content": m.get("content").cloned().unwrap_or_else(|| json!(""))}),
                _ => json!({"role": role, "content": m.get("content").cloned().unwrap_or_else(|| json!(""))}),
            }
        }).collect()
    }

    fn chat_openai(&self, model: &str, msgs: &[Value], tools: &[Value], effort: &str, cancel: &AtomicBool, on_delta: &mut dyn FnMut(&str)) -> Result<Reply, String> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let mut body = json!({"model": model, "stream": true, "messages": self.openai_messages(msgs)});
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|t| json!({"type":"function","function":{
                "name": t.get("name").cloned().unwrap_or_else(|| json!("")),
                "description": t.get("description").cloned().unwrap_or_else(|| json!("")),
                "parameters": t.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"}))}})).collect::<Vec<_>>());
        }
        if supports_effort(&self.cfg, model) {
            body["reasoning_effort"] = json!(effort);
        }
        let resp = self.apply_auth(make_agent().post(&format!("{base}/chat/completions"))).send_json(body)
            .map_err(|e| self.err_text(e))?;
        let reader = BufReader::new(resp.into_reader());
        let mut text = String::new();
        let mut calls: BTreeMap<usize, (String, String, String)> = BTreeMap::new(); // id,name,args_json
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
            let line = match line { Ok(l) => l, Err(e) => return Err(format!("อ่าน stream ไม่ได้: {e}")) };
            let data = match line.strip_prefix("data:") { Some(d) => d.trim(), None => continue };
            if data == "[DONE]" { break; }
            let v: Value = match serde_json::from_str(data) { Ok(v) => v, Err(_) => continue };
            if let Some(delta) = v.pointer("/choices/0/delta") {
                if let Some(c) = delta.get("content").and_then(|x| x.as_str()) {
                    text.push_str(c);
                    on_delta(c);
                }
                if let Some(tcs) = delta.get("tool_calls").and_then(|x| x.as_array()) {
                    for tc in tcs {
                        let idx = tc.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                        let e = calls.entry(idx).or_insert_with(|| ("".into(), "".into(), "".into()));
                        if let Some(id) = tc.get("id").and_then(|x| x.as_str()) { if !id.is_empty() { e.0 = id.to_string(); } }
                        if let Some(f) = tc.get("function") {
                            if let Some(n) = f.get("name").and_then(|x| x.as_str()) { if !n.is_empty() { e.1 = n.to_string(); } }
                            if let Some(a) = f.get("arguments").and_then(|x| x.as_str()) { e.2.push_str(a); }
                        }
                    }
                }
            }
        }
        let tool_calls = calls.into_values().map(|(id, name, args)| ToolCall {
            id: if id.is_empty() { "call_x".into() } else { id }, name,
            args: serde_json::from_str(&args).unwrap_or_else(|_| json!({})),
        }).collect();
        Ok(Reply { text, tool_calls })
    }

    // ---------- Ollama ----------
    fn chat_ollama(&self, model: &str, msgs: &[Value], tools: &[Value], effort: &str, cancel: &AtomicBool, on_delta: &mut dyn FnMut(&str)) -> Result<Reply, String> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let omsgs: Vec<Value> = msgs.iter().map(|m| {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            if role == "tool" {
                let name = m.get("name").cloned().unwrap_or_else(|| json!("tool"));
                return json!({"role":"user","content": format!("[ผลลัพธ์ของเครื่องมือ {}]\n{}", name,
                    m.get("content").and_then(|v| v.as_str()).unwrap_or(""))});
            }
            let mut o = json!({"role": role, "content": m.get("content").cloned().unwrap_or_else(|| json!(""))});
            if let Some(tcs) = m.get("tool_calls").and_then(|v| v.as_array()) {
                if !tcs.is_empty() {
                    o["tool_calls"] = json!(tcs.iter().map(|tc| json!({"function":{
                        "name": tc.get("name").cloned().unwrap_or_else(|| json!("")),
                        "arguments": tc.get("args").cloned().unwrap_or_else(|| json!({}))}})).collect::<Vec<_>>());
                }
            }
            o
        }).collect();
        let mut body = json!({"model": model, "messages": omsgs, "stream": true});
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|t| json!({"type":"function","function":{
                "name": t.get("name").cloned().unwrap_or_else(|| json!("")),
                "description": t.get("description").cloned().unwrap_or_else(|| json!("")),
                "parameters": t.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"}))}})).collect::<Vec<_>>());
        }
        if supports_effort(&self.cfg, model) && effort == "high" {
            body["think"] = json!(true);
        }
        let resp = self.apply_auth(make_agent().post(&format!("{base}/api/chat"))).send_json(body)
            .map_err(|e| self.err_text(e))?;
        let reader = BufReader::new(resp.into_reader());
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
            let line = match line { Ok(l) => l, Err(e) => return Err(format!("อ่าน stream ไม่ได้: {e}")) };
            if line.trim().is_empty() { continue; }
            let v: Value = match serde_json::from_str(&line) { Ok(v) => v, Err(_) => continue };
            if let Some(c) = v.pointer("/message/content").and_then(|x| x.as_str()) {
                text.push_str(c);
                on_delta(c);
            }
            if let Some(a) = v.pointer("/message/tool_calls").and_then(|x| x.as_array()) {
                for tc in a {
                    let name = tc.pointer("/function/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                    let args = tc.pointer("/function/arguments").cloned().unwrap_or_else(|| json!({}));
                    tool_calls.push(ToolCall { id: format!("ollama-{}", tool_calls.len()), name, args });
                }
            }
            if v.get("done").and_then(|x| x.as_bool()) == Some(true) { break; }
        }
        Ok(Reply { text, tool_calls })
    }

    // ---------- Anthropic ----------
    fn chat_anthropic(&self, model: &str, msgs: &[Value], tools: &[Value], effort: &str, cancel: &AtomicBool, on_delta: &mut dyn FnMut(&str)) -> Result<Reply, String> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let mut system = String::new();
        let mut amsgs: Vec<Value> = Vec::new();
        for m in msgs {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            match role {
                "system" => system.push_str(m.get("content").and_then(|v| v.as_str()).unwrap_or("")),
                "assistant" => {
                    let mut blocks = Vec::new();
                    let txt = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
                    if !txt.is_empty() { blocks.push(json!({"type":"text","text":txt})); }
                    if let Some(tcs) = m.get("tool_calls").and_then(|v| v.as_array()) {
                        for tc in tcs {
                            blocks.push(json!({"type":"tool_use",
                                "id": tc.get("id").cloned().unwrap_or_else(|| json!("tu_x")),
                                "name": tc.get("name").cloned().unwrap_or_else(|| json!("")),
                                "input": tc.get("args").cloned().unwrap_or_else(|| json!({}))}));
                        }
                    }
                    amsgs.push(json!({"role":"assistant","content":blocks}));
                }
                "tool" => {
                    amsgs.push(json!({"role":"user","content":[{"type":"tool_result",
                        "tool_use_id": m.get("tool_call_id").cloned().unwrap_or_else(|| json!("tu_x")),
                        "content": m.get("content").cloned().unwrap_or_else(|| json!(""))}]}));
                }
                _ => amsgs.push(json!({"role":"user","content":m.get("content").cloned().unwrap_or_else(|| json!(""))})),
            }
        }
        let mut body = json!({"model": model, "messages": amsgs, "stream": true, "max_tokens": 4096});
        if !system.is_empty() { body["system"] = json!(system); }
        if !tools.is_empty() {
            body["tools"] = json!(tools.iter().map(|t| json!({
                "name": t.get("name").cloned().unwrap_or_else(|| json!("")),
                "description": t.get("description").cloned().unwrap_or_else(|| json!("")),
                "input_schema": t.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"}))})).collect::<Vec<_>>());
        }
        if supports_effort(&self.cfg, model) {
            let b = effort_budget(effort);
            body["thinking"] = json!({"type":"enabled","budget_tokens":b});
            body["max_tokens"] = json!(b + 4096);
        }
        let resp = self.apply_auth(make_agent().post(&format!("{base}/messages"))).send_json(body)
            .map_err(|e| self.err_text(e))?;
        let reader = BufReader::new(resp.into_reader());
        let mut text = String::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        let mut cur: Option<(String, String, String)> = None; // id,name,partial json
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
            let line = match line { Ok(l) => l, Err(e) => return Err(format!("อ่าน stream ไม่ได้: {e}")) };
            let data = match line.strip_prefix("data:") { Some(d) => d.trim(), None => continue };
            if data == "[DONE]" { break; }
            let v: Value = match serde_json::from_str(data) { Ok(v) => v, Err(_) => continue };
            match v.get("type").and_then(|x| x.as_str()).unwrap_or("") {
                "content_block_start" => {
                    if let Some(cb) = v.get("content_block") {
                        if cb.get("type").and_then(|x| x.as_str()) == Some("tool_use") {
                            cur = Some((
                                cb.get("id").and_then(|x| x.as_str()).unwrap_or("").into(),
                                cb.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                                cb.get("input").map(|x| x.to_string()).unwrap_or_default(),
                            ));
                        }
                    }
                }
                "content_block_delta" => {
                    if let Some(d) = v.get("delta") {
                        if let Some(t) = d.get("text").and_then(|x| x.as_str()) {
                            text.push_str(t); on_delta(t);
                        }
                        if let Some(pj) = d.get("partial_json").and_then(|x| x.as_str()) {
                            if let Some(c) = cur.as_mut() { c.2.push_str(pj); }
                        }
                    }
                }
                "content_block_stop" => {
                    if let Some((id, name, partial)) = cur.take() {
                        let args: Value = serde_json::from_str(&partial).unwrap_or_else(|_| json!({}));
                        tool_calls.push(ToolCall { id: if id.is_empty() { "tu_x".into() } else { id }, name, args });
                    }
                }
                _ => {}
            }
        }
        Ok(Reply { text, tool_calls })
    }

    // ---------- Google ----------
    fn chat_google(&self, model: &str, msgs: &[Value], tools: &[Value], effort: &str, cancel: &AtomicBool, on_delta: &mut dyn FnMut(&str)) -> Result<Reply, String> {
        let base = self.cfg.base_url.trim_end_matches('/');
        let mut system = String::new();
        let mut contents: Vec<Value> = Vec::new();
        for m in msgs {
            let role = m.get("role").and_then(|v| v.as_str()).unwrap_or("user");
            match role {
                "system" => system.push_str(m.get("content").and_then(|v| v.as_str()).unwrap_or("")),
                "assistant" => {
                    let mut parts = Vec::new();
                    let txt = m.get("content").and_then(|v| v.as_str()).unwrap_or("");
                    if !txt.is_empty() { parts.push(json!({"text":txt})); }
                    if let Some(tcs) = m.get("tool_calls").and_then(|v| v.as_array()) {
                        for tc in tcs {
                            parts.push(json!({"functionCall":{
                                "name": tc.get("name").cloned().unwrap_or_else(|| json!("")),
                                "args": tc.get("args").cloned().unwrap_or_else(|| json!({}))}}));
                        }
                    }
                    contents.push(json!({"role":"model","parts":parts}));
                }
                "tool" => {
                    contents.push(json!({"role":"user","parts":[{"functionResponse":{
                        "name": m.get("name").cloned().unwrap_or_else(|| json!("tool")),
                        "response": {"result": m.get("content").cloned().unwrap_or_else(|| json!(""))}}}]}));
                }
                _ => contents.push(json!({"role":"user","parts":[{"text": m.get("content").cloned().unwrap_or_else(|| json!(""))}]})),
            }
        }
        let mut body = json!({"contents": contents});
        if !system.is_empty() {
            body["systemInstruction"] = json!({"parts":[{"text":system}]});
        }
        if !tools.is_empty() {
            body["tools"] = json!([{"functionDeclarations": tools.iter().map(|t| json!({
                "name": t.get("name").cloned().unwrap_or_else(|| json!("")),
                "description": t.get("description").cloned().unwrap_or_else(|| json!("")),
                "parameters": t.get("parameters").cloned().unwrap_or_else(|| json!({"type":"object"}))})).collect::<Vec<_>>()}]);
        }
        if supports_effort(&self.cfg, model) {
            body["generationConfig"] = json!({"thinkingConfig":{"thinkingBudget": effort_budget(effort)}});
        }
        let url = format!("{base}/models/{model}:streamGenerateContent?alt=sse");
        let resp = self.apply_auth(make_agent().post(&url)).send_json(body).map_err(|e| self.err_text(e))?;
        let reader = BufReader::new(resp.into_reader());
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for line in reader.lines() {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
            let line = match line { Ok(l) => l, Err(e) => return Err(format!("อ่าน stream ไม่ได้: {e}")) };
            let data = match line.strip_prefix("data:") { Some(d) => d.trim(), None => continue };
            if data.is_empty() { continue; }
            let v: Value = match serde_json::from_str(data) { Ok(v) => v, Err(_) => continue };
            if let Some(parts) = v.pointer("/candidates/0/content/parts").and_then(|x| x.as_array()) {
                for p in parts {
                    if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                        text.push_str(t); on_delta(t);
                    }
                    if let Some(fc) = p.get("functionCall") {
                        let name = fc.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                        let args = fc.get("args").cloned().unwrap_or_else(|| json!({}));
                        tool_calls.push(ToolCall { id: format!("g-{}", tool_calls.len()), name, args });
                    }
                }
            }
        }
        Ok(Reply { text, tool_calls })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProviderCfg;
    use std::collections::BTreeMap;

    fn cfg(kind: &str, supports: bool) -> ProviderCfg {
        ProviderCfg {
            name: "t".into(), kind: kind.into(), base_url: "http://127.0.0.1:9".into(),
            api_key: None, supports_effort: supports, effort_models: vec![],
            effort_unsupported: vec![], open_models: vec![], closed_models: vec![],
            extra_headers: BTreeMap::new(), default_model: None,
        }
    }

    #[test]
    fn closed_heuristic() {
        let g = cfg("google", true);
        assert!(is_closed_model(&g, "gemini-2.0-flash"));
        assert!(!is_closed_model(&g, "gemma-3-27b"));
        let o = cfg("ollama", false);
        assert!(!is_closed_model(&o, "llama3.1:8b"));
        assert!(!is_closed_model(&o, "qwen2.5:7b"));
        let oa = cfg("openai", true);
        assert!(is_closed_model(&oa, "gpt-4o"));
        assert!(!is_closed_model(&oa, "llama-3.1-405b"));
    }

    #[test]
    fn explicit_lists_win() {
        let mut c = cfg("openai", true);
        c.closed_models = vec!["my-open-*".into()];
        c.open_models = vec!["gpt-oss-*".into()];
        assert!(is_closed_model(&c, "my-open-1"));
        assert!(!is_closed_model(&c, "gpt-oss-20b"));
    }

    #[test]
    fn effort_support_rules() {
        let c = cfg("openai", true);
        assert!(supports_effort(&c, "o3-mini"));
        let n = cfg("ollama", false);
        assert!(!supports_effort(&n, "llama3.1"));
        let mut l = cfg("anthropic", true);
        l.effort_models = vec!["claude-sonnet-*".into()];
        assert!(supports_effort(&l, "claude-sonnet-4"));
        assert!(!supports_effort(&l, "claude-haiku-3"));
        l.effort_unsupported = vec!["claude-sonnet-4".into()];
        assert!(!supports_effort(&l, "claude-sonnet-4"));
    }
}
