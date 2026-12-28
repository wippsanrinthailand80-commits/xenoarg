use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// ที่เก็บข้อมูลในเครื่อง: sessions (แชตหลัก .jsonl, แชต subagent .xg), memory, todos, บันทึกงานเบื้องหลัง
pub struct Store {
    pub dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        let _ = fs::create_dir_all(dir.join("sessions"));
        let _ = fs::create_dir_all(dir.join("bg_logs"));
        let _ = fs::create_dir_all(dir.join("checkpoints"));
        Store { dir }
    }

    pub fn new_session_id(&self) -> String {
        let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("s-{}-{}", now_secs(), n % 1_000_000_000)
    }

    /// สกุลไฟล์ประจำ session: แชตของ subagent (id มี "-sub") ใช้ .xg โดยเฉพาะ แชตหลักใช้ .jsonl
    fn session_ext(id: &str) -> &'static str {
        if id.contains("-sub") { "xg" } else { "jsonl" }
    }

    fn session_path(&self, id: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
        self.dir.join("sessions").join(format!("{safe}.{}", Self::session_ext(id)))
    }

    fn session_path_with_ext(&self, id: &str, ext: &str) -> PathBuf {
        let safe: String = id.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect();
        self.dir.join("sessions").join(format!("{safe}.{ext}"))
    }

    pub fn append_message(&self, session: &str, msg: &Value) {
        let p = self.session_path(session);
        if let Ok(mut line) = serde_json::to_string(msg) {
            line.push('\n');
            use std::io::Write;
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
                let _ = f.write_all(line.as_bytes());
            }
        }
    }

    pub fn load_session(&self, session: &str) -> Vec<Value> {
        // ลองสกุลประจำตัวก่อน แล้วถอยไปอีกสกุลเผื่อไฟล์เก่าก่อนเปลี่ยน .xg
        let primary = self.session_path(session);
        let p = if primary.exists() {
            primary
        } else {
            let alt_ext = if Self::session_ext(session) == "xg" { "jsonl" } else { "xg" };
            let alt = self.session_path_with_ext(session, alt_ext);
            if alt.exists() { alt } else { primary }
        };
        fs::read_to_string(&p)
            .map(|s| s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
            .unwrap_or_default()
    }

    pub fn list_sessions(&self) -> Vec<Value> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(self.dir.join("sessions")) {
            for e in rd.flatten() {
                let path = e.path();
                if path.extension().map(|x| x == "jsonl" || x == "xg").unwrap_or(false) {
                    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                    let msgs = self.load_session(&id);
                    let title = msgs.iter()
                        .find(|m| m.get("role").and_then(|v| v.as_str()) == Some("user"))
                        .and_then(|m| m.get("content").and_then(|v| v.as_str()))
                        .map(|s| s.chars().take(60).collect::<String>())
                        .unwrap_or_default();
                    let updated = path.metadata().and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs()).unwrap_or(0);
                    out.push(json!({"id": id, "title": title, "messages": msgs.len(), "updated": updated}));
                }
            }
        }
        out.sort_by_key(|v| std::cmp::Reverse(v.get("updated").and_then(|x| x.as_u64()).unwrap_or(0)));
        out
    }

    // ---------- memory ----------
    fn memory_path(&self) -> PathBuf {
        self.dir.join("memory.json")
    }
    pub fn memory_list(&self) -> Vec<Value> {
        fs::read_to_string(self.memory_path())
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .unwrap_or_default()
    }
    fn save_memory(&self, items: &[Value]) {
        let _ = fs::write(self.memory_path(), serde_json::to_string_pretty(items).unwrap_or_default());
    }
    pub fn memory_add(&self, text: &str, tags: &[String]) -> Value {
        let mut items = self.memory_list();
        let id = format!("m-{}", now_secs() * 1000 + (items.len() as u64));
        let entry = json!({"id": id, "text": text, "tags": tags, "created": now_secs()});
        items.push(entry.clone());
        self.save_memory(&items);
        entry
    }
    pub fn memory_search(&self, q: &str) -> Vec<Value> {
        let ql = q.to_lowercase();
        self.memory_list().into_iter()
            .filter(|m| m.get("text").and_then(|v| v.as_str()).map(|t| t.to_lowercase().contains(&ql)).unwrap_or(false)
                || m.get("tags").and_then(|v| v.as_array()).map(|a| a.iter().any(|t| t.as_str().map(|s| s.to_lowercase().contains(&ql)).unwrap_or(false))).unwrap_or(false))
            .collect()
    }
    pub fn memory_delete(&self, id: &str) -> bool {
        let items = self.memory_list();
        let kept: Vec<Value> = items.iter().filter(|m| m.get("id").and_then(|v| v.as_str()) != Some(id)).cloned().collect();
        let removed = kept.len() != items.len();
        if removed {
            self.save_memory(&kept);
        }
        removed
    }

    // ---------- todos ----------
    fn todos_path(&self) -> PathBuf {
        self.dir.join("todos.json")
    }
    fn todos_all(&self) -> Value {
        fs::read_to_string(self.todos_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    }
    pub fn todos_get(&self, session: &str) -> Vec<Value> {
        self.todos_all().get(session).and_then(|v| v.as_array()).cloned().unwrap_or_default()
    }
    pub fn todos_set(&self, session: &str, items: &[Value]) {
        let mut all = self.todos_all();
        if let Some(o) = all.as_object_mut() {
            o.insert(session.to_string(), json!(items));
        }
        let _ = fs::write(self.todos_path(), serde_json::to_string_pretty(&all).unwrap_or_default());
    }

    // ---------- background jobs ----------
    fn jobs_path(&self) -> PathBuf {
        self.dir.join("bg_jobs.json")
    }
    pub fn jobs_all(&self) -> Value {
        fs::read_to_string(self.jobs_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| json!({}))
    }
    pub fn job_put(&self, rec: &Value) {
        let mut all = self.jobs_all();
        if let (Some(o), Some(id)) = (all.as_object_mut(), rec.get("id").and_then(|v| v.as_str())) {
            o.insert(id.to_string(), rec.clone());
        }
        let _ = fs::write(self.jobs_path(), serde_json::to_string_pretty(&all).unwrap_or_default());
    }
    pub fn job_get(&self, id: &str) -> Option<Value> {
        self.jobs_all().get(id).cloned()
    }
    pub fn bg_log_path(&self, id: &str) -> PathBuf {
        self.dir.join("bg_logs").join(format!("{id}.log"))
    }
    pub fn checkpoints_dir(&self) -> PathBuf {
        self.dir.join("checkpoints")
    }
    pub fn path(&self) -> &Path {
        &self.dir
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn tmp_store(tag: &str) -> (Store, PathBuf) {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("xenoarg-test-{}-{tag}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (Store::new(dir.clone()), dir)
    }

    #[test]
    fn session_roundtrip_and_memory() {
        let (st, dir) = tmp_store("sess");
        let id = st.new_session_id();
        st.append_message(&id, &json!({"role":"user","content":"hello"}));
        st.append_message(&id, &json!({"role":"assistant","content":"hi"}));
        let msgs = st.load_session(&id);
        assert_eq!(msgs.len(), 2);
        let list = st.list_sessions();
        assert!(list.iter().any(|s| s.get("id").and_then(|v| v.as_str()) == Some(id.as_str())));

        // แชตหลักอยู่ไฟล์ .jsonl ส่วนแชต subagent ต้องอยู่ไฟล์ .xg โดยเฉพาะ
        assert!(dir.join("sessions").join(format!("{id}.jsonl")).is_file());
        let sub_id = format!("{id}-sub123");
        st.append_message(&sub_id, &json!({"role": "user", "content": "งานย่อย"}));
        assert!(dir.join("sessions").join(format!("{sub_id}.xg")).is_file(), "ไฟล์ subagent ต้องใช้สกุล .xg");
        assert_eq!(st.load_session(&sub_id).len(), 1);
        assert!(st.list_sessions().iter().any(|s| s.get("id").and_then(|v| v.as_str()) == Some(sub_id.as_str())));
        // ไฟล์เก่าสกุล .jsonl ของ subagent (ก่อนเปลี่ยน .xg) ยังอ่านได้
        let legacy_id = format!("{id}-sub777");
        fs::write(dir.join("sessions").join(format!("{legacy_id}.jsonl")), "{\"role\":\"user\",\"content\":\"เก่า\"}\n").unwrap();
        let legacy = st.load_session(&legacy_id);
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].get("content").and_then(|v| v.as_str()), Some("เก่า"));

        let e = st.memory_add("ผู้ใช้ชอบภาษาไทยง่าย ๆ", &["preference".into()]);
        assert!(st.memory_search("ภาษาไทย").len() == 1);
        assert!(st.memory_delete(e.get("id").unwrap().as_str().unwrap()));
        assert_eq!(st.memory_list().len(), 0);

        st.todos_set(&id, &[json!({"id":"t1","text":"งานแรก","done":false})]);
        assert_eq!(st.todos_get(&id).len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
