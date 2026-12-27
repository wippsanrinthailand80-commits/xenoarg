use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// ค่าเริ่มต้นของ effort ตามลำดับ
pub const EFFORTS: [&str; 3] = ["low", "medium", "high"];

/// จับคู่ wildcard แบบ * (glob)
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '*' || p[pi] == '?') {
            if p[pi] == '?' {
                pi += 1;
                ti += 1;
            } else {
                star = pi;
                mark = ti;
                pi += 1;
            }
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn xenoarg_home() -> PathBuf {
    if let Ok(v) = std::env::var("XENOARG_HOME") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home).join(".xenoarg");
        }
    }
    PathBuf::from(".xenoarg")
}

fn chmod600(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

pub fn default_config() -> Value {
    json!({
        "default_provider": "ollama",
        "default_mode": "vibe",
        "default_effort": "medium",
        "max_steps": 25,
        "max_subagents": 2,
        "timeout_secs": 180,
        "hf_api_base": "https://huggingface.co/api",
        "web_search_url": "https://html.duckduckgo.com/html/?q={query}",
        "mcp_servers": [],
        "skills_dirs": [],
        "providers": [
            {"name": "ollama", "type": "ollama", "base_url": "http://localhost:11434", "supports_effort": false},
            {"name": "openai", "type": "openai", "base_url": "https://api.openai.com/v1", "api_key_env": "OPENAI_API_KEY", "supports_effort": true},
            {"name": "anthropic", "type": "anthropic", "base_url": "https://api.anthropic.com/v1", "api_key_env": "ANTHROPIC_API_KEY", "supports_effort": true},
            {"name": "google", "type": "google", "base_url": "https://generativelanguage.googleapis.com/v1beta", "api_key_env": "GOOGLE_API_KEY", "supports_effort": true},
            {"name": "custom", "type": "custom", "base_url": "http://localhost:8000/v1", "api_key_env": "CUSTOM_API_KEY", "supports_effort": false}
        ]
    })
}

#[derive(Clone)]
pub struct ProviderCfg {
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub supports_effort: bool,
    pub effort_models: Vec<String>,
    pub effort_unsupported: Vec<String>,
    pub open_models: Vec<String>,
    pub closed_models: Vec<String>,
    pub extra_headers: BTreeMap<String, String>,
    pub default_model: Option<String>,
}

// ห้ามพิมพ์ api_key ออก Debug/log เด็ดขาด
impl std::fmt::Debug for ProviderCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderCfg")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "***"))
            .field("supports_effort", &self.supports_effort)
            .finish()
    }
}

fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

pub struct AppConfig {
    pub dir: PathBuf,
    pub raw: Value,
    pub secrets: Value,
}

impl AppConfig {
    pub fn load() -> Result<AppConfig, String> {
        let dir = xenoarg_home();
        fs::create_dir_all(&dir).map_err(|e| format!("สร้างโฟลเดอร์ตั้งค่าไม่ได้: {e}"))?;
        let cfg_path = dir.join("config.json");
        let sec_path = dir.join("secrets.json");
        if !cfg_path.exists() {
            fs::write(&cfg_path, serde_json::to_string_pretty(&default_config()).unwrap())
                .map_err(|e| e.to_string())?;
        }
        if !sec_path.exists() {
            fs::write(&sec_path, "{}").map_err(|e| e.to_string())?;
            chmod600(&sec_path);
        }
        let raw: Value = fs::read_to_string(&cfg_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| default_config());
        let secrets: Value = fs::read_to_string(&sec_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}));
        chmod600(&sec_path);
        Ok(AppConfig { dir, raw, secrets })
    }

    pub fn save(&self) -> Result<(), String> {
        // กันพลาด: ถอดคีย์ api_key ออกจาก config ก่อนบันทึกเสมอ (key อยู่ secrets/env เท่านั้น)
        let mut raw = self.raw.clone();
        if let Some(arr) = raw.get_mut("providers").and_then(|v| v.as_array_mut()) {
            for p in arr.iter_mut() {
                if let Some(o) = p.as_object_mut() {
                    o.remove("api_key");
                }
            }
        }
        let p = self.dir.join("config.json");
        fs::write(&p, serde_json::to_string_pretty(&raw).unwrap()).map_err(|e| e.to_string())?;
        let sp = self.dir.join("secrets.json");
        fs::write(&sp, serde_json::to_string_pretty(&self.secrets).unwrap())
            .map_err(|e| e.to_string())?;
        chmod600(&sp);
        Ok(())
    }

    pub fn set_secret(&mut self, provider: &str, key: &str) -> Result<(), String> {
        if let Some(o) = self.secrets.as_object_mut() {
            o.insert(provider.to_string(), json!(key));
        }
        self.save()
    }

    pub fn setting_str(&self, key: &str, def: &str) -> String {
        self.raw.get(key).and_then(|v| v.as_str()).unwrap_or(def).to_string()
    }
    pub fn setting_u64(&self, key: &str, def: u64) -> u64 {
        self.raw.get(key).and_then(|v| v.as_u64()).unwrap_or(def)
    }
    pub fn setting_bool(&self, key: &str, def: bool) -> bool {
        self.raw.get(key).and_then(|v| v.as_bool()).unwrap_or(def)
    }

    fn resolve_key(&self, name: &str, p: &Value) -> Option<String> {
        if let Some(env_name) = p.get("api_key_env").and_then(|v| v.as_str()) {
            if let Ok(v) = std::env::var(env_name) {
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
        // env สำรองตามชนิด provider
        let kind = p.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let fallbacks: &[&str] = match kind {
            "openai" | "custom" => &["OPENAI_API_KEY"],
            "anthropic" => &["ANTHROPIC_API_KEY"],
            "google" => &["GOOGLE_API_KEY", "GEMINI_API_KEY"],
            _ => &[],
        };
        for e in fallbacks {
            if let Ok(v) = std::env::var(e) {
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
        self.secrets.get(name).and_then(|v| v.as_str()).map(|s| s.to_string())
    }

    pub fn providers(&self) -> Vec<ProviderCfg> {
        let arr = self.raw.get("providers").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        arr.iter()
            .filter_map(|p| {
                let name = p.get("name")?.as_str()?.to_string();
                let kind = p.get("type").and_then(|v| v.as_str()).unwrap_or("custom").to_string();
                let mut headers = BTreeMap::new();
                if let Some(o) = p.get("headers").and_then(|v| v.as_object()) {
                    for (k2, v2) in o {
                        if let Some(s) = v2.as_str() {
                            headers.insert(k2.clone(), s.to_string());
                        }
                    }
                }
                Some(ProviderCfg {
                    api_key: self.resolve_key(&name, p),
                    name,
                    kind,
                    base_url: p.get("base_url").and_then(|v| v.as_str()).unwrap_or("").trim_end_matches('/').to_string(),
                    supports_effort: p.get("supports_effort").and_then(|v| v.as_bool()).unwrap_or(false),
                    effort_models: str_list(p.get("effort_models").unwrap_or(&Value::Null)),
                    effort_unsupported: str_list(p.get("effort_unsupported").unwrap_or(&Value::Null)),
                    open_models: str_list(p.get("open_models").unwrap_or(&Value::Null)),
                    closed_models: str_list(p.get("closed_models").unwrap_or(&Value::Null)),
                    extra_headers: headers,
                    default_model: p.get("default_model").and_then(|v| v.as_str()).map(|s| s.to_string()),
                })
            })
            .collect()
    }

    pub fn provider(&self, name: Option<&str>) -> Option<ProviderCfg> {
        let list = self.providers();
        if let Some(n) = name {
            if let Some(p) = list.iter().find(|p| p.name == n) {
                return Some(p.clone());
            }
        }
        let def = self.setting_str("default_provider", "");
        list.iter().find(|p| p.name == def).cloned().or_else(|| list.into_iter().next())
    }

    /// ค่าทุกตัวที่ถือเป็นความลับ (ใช้ redact ก่อนแสดงผลทุกครั้ง)
    pub fn secret_values(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(o) = self.secrets.as_object() {
            for v in o.values() {
                if let Some(s) = v.as_str() {
                    if s.len() >= 4 {
                        out.push(s.to_string());
                    }
                }
            }
        }
        for e in ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GOOGLE_API_KEY", "GEMINI_API_KEY", "CUSTOM_API_KEY", "HF_TOKEN", "HUGGING_FACE_HUB_TOKEN"] {
            if let Ok(v) = std::env::var(e) {
                if v.len() >= 4 {
                    out.push(v);
                }
            }
        }
        for p in self.providers() {
            if let Some(k) = &p.api_key {
                if k.len() >= 4 {
                    out.push(k.clone());
                }
            }
        }
        out
    }

    pub fn redact(&self, text: &str) -> String {
        let mut t = text.to_string();
        for s in self.secret_values() {
            t = t.replace(&s, "***");
        }
        // รูปแบบคีย์ที่พบบ่อย แม้ไม่ได้อยู่ในรายการ
        for prefix in ["sk-ant-", "sk-", "AIza", "hf_"] {
            let mut idx = 0;
            while let Some(pos) = t[idx..].find(prefix) {
                let start = idx + pos;
                let mut end = start + prefix.len();
                let chars: Vec<char> = t[end..].chars().collect();
                let mut n = 0;
                for c in chars {
                    if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                        n += c.len_utf8();
                    } else {
                        break;
                    }
                }
                end += n;
                if end > start + prefix.len() {
                    t.replace_range(start..end, "***");
                }
                idx = start + 3;
                if idx >= t.len() {
                    break;
                }
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_works() {
        assert!(glob_match("gpt-*", "gpt-4o"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("llama3*", "llama3.1:8b"));
        assert!(!glob_match("gpt-*", "claude-3"));
        assert!(glob_match("a?c", "abc"));
    }

    #[test]
    fn debug_never_shows_key() {
        let p = ProviderCfg {
            name: "x".into(), kind: "openai".into(), base_url: "http://x".into(),
            api_key: Some("sk-secretvalue123".into()), supports_effort: true,
            effort_models: vec![], effort_unsupported: vec![], open_models: vec![],
            closed_models: vec![], extra_headers: BTreeMap::new(), default_model: None,
        };
        let dbg = format!("{:?}", p);
        assert!(!dbg.contains("secretvalue"), "key leaked in Debug: {dbg}");
        assert!(dbg.contains("***"));
    }

    #[test]
    fn default_config_has_all_provider_kinds() {
        let c = default_config();
        let kinds: Vec<&str> = c["providers"].as_array().unwrap().iter()
            .filter_map(|p| p.get("type").and_then(|v| v.as_str())).collect();
        for k in ["ollama", "openai", "anthropic", "google", "custom"] {
            assert!(kinds.contains(&k), "missing {k}");
        }
    }
}
