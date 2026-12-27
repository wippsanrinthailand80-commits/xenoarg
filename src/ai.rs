use crate::aix::percent_encode;
use crate::permissions::dangerous_reason;
use crate::tools::{command_exists, resolve, run_capture, trunc, Ctx};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

fn read_input_text(ctx: &Ctx, args: &Value) -> Result<String, String> {
    if let Some(t) = args.get("text").and_then(|v| v.as_str()) {
        return Ok(t.to_string());
    }
    let p = resolve(ctx, &gs(args, "input")?);
    fs::read_to_string(&p).map_err(|e| format!("อ่าน {} ไม่ได้: {e}", p.display()))
}

pub fn execute_ai(ctx: &Ctx, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "dataset_search" => dataset_search(ctx, args),
        "dataset_clean" => dataset_clean(ctx, args),
        "tokenize" => tokenize(ctx, args),
        "train" => train(ctx, args),
        "monitor_training" => monitor_training(ctx, args),
        "evaluate" => evaluate(ctx, args),
        "checkpoint" => checkpoint(ctx, args),
        "quantize" => quantize(ctx, args),
        "export_gguf" => export_gguf(ctx, args),
        "upload_hf" => upload_hf(ctx, args),
        "remote_gpu" => remote_gpu(ctx, args),
        _ => Err(format!("ไม่รู้จักเครื่องมือ AI `{name}`")),
    }
}

// ---------- dataset_search (Hugging Face Hub API) ----------
fn dataset_search(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let query = gs(args, "query")?;
    let limit = oi(args, "limit", 10).clamp(1, 100);
    let base = ctx.cfg.setting_str("hf_api_base", "https://huggingface.co/api").trim_end_matches('/').to_string();
    let url = format!("{base}/datasets?search={}&limit={limit}&full=false", percent_encode(&query));
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(60)).build();
    let resp = agent.get(&url).set("User-Agent", "Xenoarg/1.0").call()
        .map_err(|e| match e {
            ureq::Error::Status(c, r) => format!("ค้น dataset ไม่สำเร็จ HTTP {c}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
            ureq::Error::Transport(t) => format!("เชื่อมต่อ Hugging Face ไม่ได้: {}", t.message().unwrap_or("unknown error")),
        })?;
    let body: Value = resp.into_json().map_err(|e| format!("อ่านผลค้นหาไม่ได้: {e}"))?;
    let arr = body.as_array().cloned().unwrap_or_default();
    if arr.is_empty() {
        return Ok(format!("ไม่พบ dataset ที่ตรง `{query}` บน Hugging Face"));
    }
    let mut out = format!("dataset สำหรับ `{query}` (ทั้งหมด {} รายการที่แสดง):\n", arr.len());
    for d in &arr {
        let id = d.get("id").and_then(|v| v.as_str()).unwrap_or("?");
        let dl = d.get("downloads").and_then(|v| v.as_u64()).unwrap_or(0);
        let likes = d.get("likes").and_then(|v| v.as_u64()).unwrap_or(0);
        let desc: String = d.get("cardData").and_then(|v| v.get("dataset_info")).map(|_| "").unwrap_or("").chars().take(120).collect();
        let _ = desc;
        out.push_str(&format!("- {id} (downloads {dl}, likes {likes}) https://huggingface.co/datasets/{id}\n"));
    }
    out.push_str("ดาวน์โหลดด้วย: huggingface-cli download <id> หรือผ่าน https://huggingface.co/datasets/<id>");
    Ok(out)
}

// ---------- dataset_clean ----------
fn scrub_pii(text: &str) -> String {
    let mut t = text.to_string();
    let patterns: Vec<Regex> = vec![
        Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap(), // email
        Regex::new(r"\b(?:\d[ -]?){13,19}\b").unwrap(),                            // บัตรเครดิต/เลขยาว
        Regex::new(r"\b0[689]\d{8}\b").unwrap(),                                   // เบอร์มือถือไทย
        Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").unwrap(),                             // SSN แบบสหรัฐฯ
    ];
    for re in &patterns {
        t = re.replace_all(&t, "***").to_string();
    }
    t
}

fn dataset_clean(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let input = resolve(ctx, &gs(args, "input")?);
    if !input.is_file() {
        return Err(format!("ไม่พบไฟล์ข้อมูล {}", input.display()));
    }
    let output = if args.get("output").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false) {
        resolve(ctx, &os(args, "output", ""))
    } else {
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("data");
        let ext = input.extension().and_then(|s| s.to_str()).unwrap_or("txt");
        input.with_file_name(format!("{stem}.cleaned.{ext}"))
    };
    if output.exists() && !ctx.confirm_prompt(&format!("ไฟล์ {} มีอยู่แล้ว เขียนทับ?", output.display())) {
        return Ok(ctx.denied("การเขียนทับไฟล์ข้อมูลที่ทำความสะอาด"));
    }
    let dedupe = ob(args, "dedupe", true);
    let scrub = ob(args, "scrub_pii", true);
    let drop_empty = ob(args, "drop_empty", true);
    let raw = fs::read_to_string(&input).map_err(|e| e.to_string())?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut kept_lines: Vec<String> = Vec::new();
    let (mut total, mut empties, mut dupes, mut scrubbed) = (0usize, 0usize, 0usize, 0usize);
    for line in raw.lines() {
        total += 1;
        // รองรับ jsonl: ถ้าเป็น JSON object ให้ทำความสะอาดฟิลด์ข้อความหลัก
        let is_json = serde_json::from_str::<Value>(line).map(|v| v.is_object()).unwrap_or(false);
        let (plain, mut value_opt) = if is_json {
            let v: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            let txt = ["text", "content", "input", "instruction", "output"]
                .iter().find_map(|k| v.get(*k).and_then(|x| x.as_str()))
                .unwrap_or("").to_string();
            (txt, Some(v))
        } else {
            (line.to_string(), None)
        };
        let mut cleaned = plain.trim().to_string();
        if drop_empty && cleaned.is_empty() {
            empties += 1;
            continue;
        }
        if scrub {
            let before = cleaned.clone();
            cleaned = scrub_pii(&cleaned);
            if cleaned != before { scrubbed += 1; }
        }
        if dedupe {
            let key = cleaned.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            if !seen.insert(key) {
                dupes += 1;
                continue;
            }
        }
        if let Some(v) = value_opt.as_mut() {
            for k in ["text", "content", "input", "instruction", "output"] {
                if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
                    let nv = if scrub { scrub_pii(s) } else { s.to_string() };
                    v[k] = json!(nv.trim());
                }
            }
            kept_lines.push(v.to_string());
        } else {
            kept_lines.push(cleaned);
        }
    }
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let body = kept_lines.join("\n") + "\n";
    fs::write(&output, &body).map_err(|e| e.to_string())?;
    Ok(format!(
        "ทำความสะอาดข้อมูลแล้ว: อินพุต {total} บรรทัด -> เหลือ {} บรรทัด (ตัดว่าง {empties}, ตัดซ้ำ {dupes}, ขัด PII {scrubbed} บรรทัด)\nบันทึกที่ {}",
        kept_lines.len(), output.display()
    ))
}

// ---------- tokenize ----------
/// ตัวตัดคำแบบง่ายและโปร่งใส: คำ (ตัวอักษร/ตัวเลข/_ ติดกัน) เป็นโทเค็น, อักขระอื่นเดี่ยว ๆ เป็นโทเค็น
pub fn tokenize_text(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if !c.is_whitespace() {
                out.push(c.to_string());
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn load_vocab(path: &Path) -> Result<HashMap<String, u32>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("อ่าน vocab ไม่ได้: {e}"))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("ไฟล์ vocab ไม่ใช่ JSON: {e}"))?;
    let mut map = HashMap::new();
    match &v {
        Value::Object(o) => {
            for (k2, id) in o {
                if let Some(i) = id.as_u64() {
                    map.insert(k2.clone(), i as u32);
                }
            }
        }
        Value::Array(a) => {
            for (idx, t) in a.iter().enumerate() {
                if let Some(s) = t.as_str() {
                    map.insert(s.to_string(), idx as u32);
                }
            }
        }
        _ => return Err("รูปแบบ vocab ไม่ถูกต้อง (ต้องเป็น object token->id หรือ array)".into()),
    }
    Ok(map)
}

fn tokenize(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = {
        let a = os(args, "action", "");
        if a.is_empty() { os(args, "mode", "encode") } else { a }
    };
    match action.as_str() {
        "train" => {
            let text = read_input_text(ctx, args)?;
            let out_path = resolve(ctx, &os(args, "output", "vocab.json"));
            let min_count = oi(args, "min_count", 1).max(1) as u64;
            let mut counts: HashMap<String, u64> = HashMap::new();
            for t in tokenize_text(&text) {
                *counts.entry(t).or_insert(0) += 1;
            }
            let mut pairs: Vec<(String, u64)> = counts.into_iter().filter(|(_, c)| *c >= min_count).collect();
            pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let mut vocab = serde_json::Map::new();
            vocab.insert("<unk>".to_string(), json!(0));
            for (idx, (tok, _)) in pairs.iter().enumerate() {
                vocab.insert(tok.clone(), json!(idx + 1));
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(&out_path, serde_json::to_string_pretty(&Value::Object(vocab)).unwrap())
                .map_err(|e| e.to_string())?;
            Ok(format!("สร้าง vocab {} โทเค็น (รวม <unk>) บันทึกที่ {}", pairs.len() + 1, out_path.display()))
        }
        "encode" => {
            let text = read_input_text(ctx, args)?;
            let vocab_path = resolve(ctx, &gs(args, "vocab_path")?);
            let vocab = load_vocab(&vocab_path)?;
            let unk = vocab.get("<unk>").copied().unwrap_or(0);
            let ids: Vec<u32> = tokenize_text(&text).iter().map(|t| vocab.get(t).copied().unwrap_or(unk)).collect();
            if let Some(out_p) = args.get("output").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                let op = resolve(ctx, out_p);
                if let Some(parent) = op.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
                fs::write(&op, serde_json::to_string(&ids).unwrap()).map_err(|e| e.to_string())?;
                Ok(format!("แปลงเป็น {} ids บันทึกที่ {}", ids.len(), op.display()))
            } else {
                let shown: Vec<u32> = ids.iter().take(1000).cloned().collect();
                Ok(format!("[{} ids{}] {}", ids.len(), if ids.len() > 1000 { " (แสดง 1000 แรก)" } else { "" }, serde_json::to_string(&shown).unwrap_or_default()))
            }
        }
        "decode" => {
            let vocab_path = resolve(ctx, &gs(args, "vocab_path")?);
            let vocab = load_vocab(&vocab_path)?;
            let mut rev: HashMap<u32, String> = HashMap::new();
            for (t, id) in &vocab {
                rev.insert(*id, t.clone());
            }
            let ids_str = os(args, "ids", "");
            let ids: Vec<u32> = if let Ok(v) = serde_json::from_str::<Vec<Value>>(&ids_str) {
                v.iter().filter_map(|x| x.as_u64().map(|n| n as u32)).collect()
            } else {
                ids_str.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<u32>().ok()).collect()
            };
            let mut out = String::new();
            for id in &ids {
                let tok = rev.get(id).map(|s| s.as_str()).unwrap_or("<unk>");
                if tok == "<unk>" {
                    out.push_str("?");
                } else if tok.chars().count() == 1 && !tok.chars().next().unwrap().is_alphanumeric() {
                    out.push_str(tok);
                } else {
                    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                        out.push(' ');
                    }
                    out.push_str(tok);
                }
            }
            Ok(format!("ถอดรหัสได้ {} ids: {}", ids.len(), out))
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (train|encode|decode)")),
    }
}

// ---------- train (char n-gram ในตัว / สคริปต์ของผู้ใช้แบบเบื้องหลัง) ----------
fn spawn_bg(ctx: &Ctx, label: &str, cmd: &str) -> Result<String, String> {
    // ใช้กลไกเดียวกับ run_background ผ่านการเรียก tools โดยตรงแบบเบา ๆ
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let id = format!("bg-{}-{}", crate::now_secs_pub(), nanos % 100000);
    let log_path = ctx.store.bg_log_path(&id);
    let log_file = fs::OpenOptions::new().create(true).write(true).truncate(true).open(&log_path)
        .map_err(|e| format!("เปิดไฟล์ log ไม่ได้: {e}"))?;
    let log_err = log_file.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new("sh").args(["-c", cmd]).current_dir(&ctx.cwd)
        .stdin(Stdio::null()).stdout(Stdio::from(log_err)).stderr(Stdio::from(log_file))
        .spawn().map_err(|e| format!("เริ่มงานไม่ได้: {e}"))?;
    let pid = child.id();
    ctx.store.job_put(&json!({"id": id, "label": label, "command": cmd, "pid": pid,
        "log": log_path.display().to_string(), "status": "running", "started": crate::now_secs_pub()}));
    Ok(format!("เริ่มงานฝึก {} (job_id={id}, pid {pid}) ติดตามด้วย monitor_training/log อ่าน log ด้วย read_logs\nlog: {}", label, log_path.display()))
}

fn train_ngram(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let text = read_input_text(ctx, args)?;
    let out_path = if args.get("output").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false) {
        resolve(ctx, &os(args, "output", ""))
    } else if args.get("model_path").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false) {
        resolve(ctx, &os(args, "model_path", ""))
    } else {
        ctx.cwd.join("model-char-ngram.json")
    };
    let order = oi(args, "order", 3).clamp(1, 5) as usize;
    let pad: String = " ".repeat(order.saturating_sub(1));
    let padded = format!("{pad}{text}");
    let chars: Vec<char> = padded.chars().collect();
    let mut counts: HashMap<String, HashMap<char, u64>> = HashMap::new();
    let mut vocab_set: HashSet<char> = HashSet::new();
    for c in chars.iter() { vocab_set.insert(*c); }
    for i in order - 1..chars.len() {
        let ctx_str: String = chars[i + 1 - order..i].iter().collect();
        *counts.entry(ctx_str).or_default().entry(chars[i]).or_insert(0) += 1;
    }
    let mut vocab: Vec<char> = vocab_set.into_iter().collect();
    vocab.sort();
    let model = json!({
        "format": "xenoarg-char-ngram-v1",
        "order": order,
        "vocab": vocab.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
        "counts": Value::Object(counts.iter().map(|(k2, m)| (k2.clone(), Value::Object(m.iter().map(|(c, n)| (c.to_string(), json!(*n))).collect::<serde_json::Map<String, Value>>()))).collect::<serde_json::Map<_, _>>()),
        "chars_trained": text.chars().count(),
        "contexts": counts.len(),
    });
    if let Some(parent) = out_path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    fs::write(&out_path, serde_json::to_string(&model).unwrap()).map_err(|e| e.to_string())?;
    Ok(format!(
        "ฝึกโมเดลตัวอักษร n-gram (order {order}) จาก {} ตัวอักษร ได้ {} บริบท / vocab {} ตัว บันทึกที่ {}\nนี่คือโมเดลภาษาตัวจิ๋วแบบสถิติสำหรับสาธิตไปป์ไลน์ ไม่ใช่ LLM — งานเทรนจริงให้ใช้ backend=script หรือ remote_gpu",
        text.chars().count(), counts.len(), vocab.len(), out_path.display()
    ))
}

fn train(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let backend = os(args, "backend", "ngram");
    match backend.as_str() {
        "ngram" => train_ngram(ctx, args),
        "script" => {
            let cmd = gs(args, "command")?;
            if let Some(why) = dangerous_reason(&cmd) {
                if !ctx.confirm_prompt(&format!("คำสั่งเทรนอาจอันตราย ({why}):\n{cmd}\nอนุญาต?")) {
                    return Ok(ctx.denied("การเริ่มเทรน"));
                }
            }
            if !ctx.confirm_prompt(&format!("เริ่มเทรนด้วยคำสั่งนี้บนเครื่องนี้? (ใช้เวลา/CPU อาจนาน):\n{cmd}")) {
                return Ok(ctx.denied("การเริ่มเทรน"));
            }
            spawn_bg(ctx, "train-script", &cmd)
        }
        _ => Err(format!("backend ไม่รู้จัก: {backend} (ngram|script) — งานเทรนหนักบน GPU ใช้ remote_gpu")),
    }
}

fn monitor_training(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let jid = os(args, "job_id", "");
    let log_path: PathBuf = if !os(args, "log_path", "").is_empty() {
        resolve(ctx, &os(args, "log_path", ""))
    } else if !jid.is_empty() {
        match ctx.store.job_get(&jid) {
            Some(r) => PathBuf::from(r.get("log").and_then(|v| v.as_str()).unwrap_or("")),
            None => return Err(format!("ไม่พบงาน {jid}")),
        }
    } else if !os(args, "dir", "").is_empty() {
        resolve(ctx, &os(args, "dir", "")).join("train.log")
    } else {
        return Err("ต้องระบุ job_id หรือ log_path หรือ dir".into());
    };
    let content = fs::read_to_string(&log_path).map_err(|e| format!("อ่าน log เทรนไม่ได้: {e}"))?;
    let loss_lines: Vec<&str> = content.lines().filter(|l| {
        let ll = l.to_lowercase();
        ll.contains("loss") || ll.contains("epoch") || ll.contains("accuracy") || ll.contains("error")
    }).collect();
    let mut status = "ไม่ทราบสถานะ (อ่านจากไฟล์ log อย่างเดียว)".to_string();
    if !jid.is_empty() {
        if let Some(r) = ctx.store.job_get(&jid) {
            let pid = r.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
            let alive = pid > 0 && Path::new(&format!("/proc/{pid}")).exists();
            status = if alive { format!("กำลังรันอยู่ (pid {pid})") } else { "โปรเซสจบแล้ว (ดู log ว่าจบสำเร็จหรือไม่)".into() };
        }
    }
    let tail_start = loss_lines.len().saturating_sub(20);
    let mut out = format!("สถานะ: {status}\nไฟล์ log: {}\n", log_path.display());
    if loss_lines.is_empty() {
        out.push_str("ไม่พบ บรรทัด loss/epoch ใน log (สคริปต์เทรนอาจพิมพ์รูปแบบอื่น)\n");
    } else {
        out.push_str(&format!("บรรทัดวัดผลล่าสุด {} บรรทัด:\n", loss_lines.len() - tail_start));
        for l in &loss_lines[tail_start..] {
            out.push_str(&format!("{}\n", trunc(l, 200)));
        }
    }
    let lines: Vec<&str> = content.lines().collect();
    let st = lines.len().saturating_sub(20);
    out.push_str("log ท้ายไฟล์:\n");
    out.push_str(&lines[st..].join("\n"));
    Ok(trunc(&out, 15000))
}

// ---------- evaluate ----------
fn load_ngram(path: &Path) -> Result<Value, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("อ่านโมเดลไม่ได้: {e}"))?;
    let v: Value = serde_json::from_str(&raw).map_err(|e| format!("ไฟล์โมเดลไม่ใช่ JSON: {e}"))?;
    if v.get("format").and_then(|x| x.as_str()) != Some("xenoarg-char-ngram-v1") {
        return Err("evaluate รองรับเฉพาะโมเดล xenoarg-char-ngram-v1 ในเวอร์ชันนี้ (โมเดล HF/PyTorch ให้ประเมินด้วยสคริปต์ของผู้ใช้ผ่าน bash/train backend=script)".into());
    }
    Ok(v)
}

fn evaluate(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let mpath = resolve(ctx, &gs(args, "model_path")?);
    let model = load_ngram(&mpath)?;
    let order = model.get("order").and_then(|v| v.as_u64()).unwrap_or(3) as usize;
    let vocab: Vec<String> = model.get("vocab").and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    let counts_obj = model.get("counts").and_then(|v| v.as_object()).cloned().unwrap_or_default();
    let input = read_input_text(ctx, args)?;
    let pad: String = " ".repeat(order.saturating_sub(1));
    let padded = format!("{pad}{input}");
    let chars: Vec<char> = padded.chars().collect();
    let vsize = (vocab.len().max(1)) as f64;
    let alpha = 0.1f64;
    let mut logp_sum = 0f64;
    let mut n = 0usize;
    let mut correct_top1 = 0usize;
    for i in order - 1..chars.len() {
        let ctx_str: String = chars[i + 1 - order..i].iter().collect();
        let target = chars[i].to_string();
        let dist = counts_obj.get(&ctx_str);
        let (mut total, mut tcount, mut best, mut bestc) = (0f64, 0f64, String::new(), -1f64);
        if let Some(d) = dist.and_then(|x| x.as_object()) {
            for (ch, c) in d {
                let cv = c.as_u64().unwrap_or(0) as f64;
                total += cv;
                if ch == &target { tcount = cv; }
                if cv > bestc { bestc = cv; best = ch.clone(); }
            }
        }
        let p = (tcount + alpha) / (total + alpha * vsize);
        logp_sum += p.ln();
        if best == target { correct_top1 += 1; }
        n += 1;
    }
    if n == 0 {
        return Err("ข้อความสำหรับประเมินสั้นเกินไป".into());
    }
    let avg_nll = -logp_sum / n as f64;
    let ppl = avg_nll.exp();
    // สร้างตัวอย่างแบบ greedy ต่อจากหัวข้อความเพื่อเห็นว่าโมเดลเรียนรู้อะไร
    let seed: String = chars.iter().rev().take(order - 1).rev().collect();
    let mut ctx_str = format!("{}{}", pad, seed);
    if ctx_str.chars().count() > order - 1 {
        ctx_str = ctx_str.chars().rev().take(order - 1).collect::<String>().chars().rev().collect();
    }
    let mut gen = ctx_str.clone();
    for _ in 0..200 {
        let key: String = gen.chars().rev().take(order - 1).collect::<String>().chars().rev().collect();
        let best = counts_obj.get(&key).and_then(|d| d.as_object())
            .and_then(|d| d.iter().max_by_key(|(_, c)| c.as_u64().unwrap_or(0)))
            .map(|(ch, _)| ch.clone()).unwrap_or_else(|| " ".into());
        gen.push_str(&best);
    }
    Ok(format!(
        "ประเมินโมเดล {} บน {} ตัวอักษร: perplexity={ppl:.2} (ยิ่งต่ำยิ่งดี), ถัดไปถูกตัวแรกสุด {correct_top1}/{n} ({:.1}%)\nตัวอย่างที่โมเดลสร้างต่อ (greedy 200 ตัวอักษร):\n{}",
        mpath.display(), n, correct_top1 as f64 * 100.0 / n as f64, &gen.chars().skip(order.saturating_sub(1)).collect::<String>()
    ))
}

// ---------- checkpoint ----------
fn checkpoint(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    let dir = ctx.store.checkpoints_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    match action.as_str() {
        "save" => {
            let src = resolve(ctx, &gs(args, "path")?);
            if !src.is_file() { return Err(format!("ไม่พบไฟล์ {}", src.display())); }
            let name = if !os(args, "name", "").is_empty() {
                os(args, "name", "")
            } else {
                format!("{}-{}", src.file_stem().and_then(|s| s.to_str()).unwrap_or("model"), crate::now_secs_pub())
            };
            let ext = src.extension().and_then(|s| s.to_str()).unwrap_or("bin");
            let mut dst_name = name.clone();
            if !dst_name.ends_with(&format!(".{ext}")) { dst_name.push_str(&format!(".{ext}")); }
            let dst = dir.join(&dst_name);
            if dst.exists() && !ctx.confirm_prompt(&format!("checkpoint {} มีอยู่แล้ว เขียนทับ?", dst.display())) {
                return Ok(ctx.denied("การบันทึก checkpoint"));
            }
            fs::copy(&src, &dst).map_err(|e| format!("บันทึก checkpoint ไม่ได้: {e}"))?;
            let size = fs::metadata(&dst).map(|m| m.len()).unwrap_or(0);
            Ok(format!("บันทึก checkpoint `{dst_name}` ({size} bytes) ที่ {}", dst.display()))
        }
        "list" => {
            let mut ents: Vec<PathBuf> = fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
            ents.sort();
            if ents.is_empty() { return Ok("ยังไม่มี checkpoint".into()); }
            let mut out = String::new();
            for p in ents {
                let size = p.metadata().map(|m| m.len()).unwrap_or(0);
                out.push_str(&format!("- {} ({size} bytes)\n", p.file_name().unwrap().to_string_lossy()));
            }
            Ok(out)
        }
        "load" => {
            let key = gs(args, "name")?;
            let cand = dir.join(&key);
            let path = if cand.is_file() { cand } else { resolve(ctx, &key) };
            if !path.is_file() { return Err(format!("ไม่พบ checkpoint `{key}`")); }
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            // ถ้าเป็น JSON โมเดล ให้สรุปเมตาดาต้า
            let mut extra = String::new();
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(fmt) = v.get("format").and_then(|x| x.as_str()) {
                        extra = format!(" รูปแบบ: {fmt}");
                        if let Some(o) = v.get("order") { extra.push_str(&format!(", order {o}")); }
                        if let Some(c) = v.get("chars_trained") { extra.push_str(&format!(", ฝึกจาก {c} ตัวอักษร")); }
                    }
                }
            }
            Ok(format!("checkpoint `{}` ({size} bytes){extra}\n(เส้นทาง: {})", path.display(), path.display()))
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (save|list|load)")),
    }
}

// ---------- quantize ----------
fn quantize(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let input = resolve(ctx, &gs(args, "input")?);
    if !input.is_file() { return Err(format!("ไม่พบไฟล์ {}", input.display())); }
    let bits = oi(args, "bits", 8).clamp(2, 16) as u32;
    let output = if !os(args, "output", "").is_empty() {
        resolve(ctx, &os(args, "output", ""))
    } else {
        input.with_extension(format!("q{bits}.json"))
    };
    let raw = fs::read_to_string(&input).unwrap_or_default();
    if let Ok(v) = serde_json::from_str::<Value>(&raw) {
        if v.get("format").and_then(|x| x.as_str()) == Some("xenoarg-char-ngram-v1") {
            let maxv = v.get("counts").and_then(|x| x.as_object())
                .map(|o| o.values().filter_map(|d| d.as_object()).flat_map(|d| d.values()).filter_map(|c| c.as_u64()).max().unwrap_or(1))
                .unwrap_or(1) as f64;
            let qmax = ((1u64 << bits) - 1) as f64;
            let scale = maxv / qmax;
            let qcounts: serde_json::Map<String, Value> = v.get("counts").and_then(|x| x.as_object())
                .map(|o| o.iter().map(|(k2, d)| {
                    let qd: serde_json::Map<String, Value> = d.as_object().map(|dd| dd.iter().map(|(ch, c)| {
                        (ch.clone(), json!(((c.as_u64().unwrap_or(0) as f64) / scale).round() as u64))
                    }).collect()).unwrap_or_default();
                    (k2.clone(), Value::Object(qd))
                }).collect()).unwrap_or_default();
            let model = json!({
                "format": "xenoarg-char-ngram-v1-quantized",
                "source_format": "xenoarg-char-ngram-v1",
                "order": v.get("order").cloned().unwrap_or(json!(3)),
                "vocab": v.get("vocab").cloned().unwrap_or(json!([])),
                "bits": bits, "scale": scale, "counts": Value::Object(qcounts),
                "note": "ค่านับถูกหารด้วย scale แล้วปัดเศษเก็บเป็นจำนวนเต็ม คูณกลับด้วย scale เพื่อคืนค่าโดยประมาณ",
            });
            if let Some(parent) = output.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
            fs::write(&output, serde_json::to_string(&model).unwrap()).map_err(|e| e.to_string())?;
            let before = fs::metadata(&input).map(|m| m.len()).unwrap_or(0);
            let after = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
            return Ok(format!("quantize เป็น {bits} บิตแล้ว: {before} -> {after} bytes ({:.1}%) บันทึกที่ {}\nหมายเหตุ: เป็นการลดขนาดไฟล์ JSON ของโมเดล n-gram ในตัว สำหรับไฟล์ GGUF ให้ใช้ llama-quantize ของ llama.cpp", after as f64 * 100.0 / (before.max(1) as f64), output.display()));
        }
    }
    // ไฟล์ทั่วไป (เช่น GGUF): ต้องมี llama-quantize
    let qtype = match bits { 4 => "Q4_K_M", 8 => "Q8_0", _ => "Q8_0" };
    let bin = ["llama-quantize", "main-quantize"].into_iter().find(|b| command_exists(b));
    match bin {
        Some(b) => {
            let (code, out) = run_capture(b, &[input.to_str().unwrap_or(""), output.to_str().unwrap_or(""), qtype], &ctx.cwd, 3600);
            if code == 0 && output.is_file() {
                Ok(format!("quantize ด้วย {b} ({qtype}) เสร็จ -> {}", output.display()))
            } else {
                Err(format!("{b} รันไม่สำเร็จ (exit {code}): {}", trunc(&out, 2000)))
            }
        }
        None => Err("ไฟล์นี้ไม่ใช่โมเดล n-gram ในตัว และไม่พบ llama-quantize ของ llama.cpp — ติดตั้ง llama.cpp หรือระบุไฟล์โมเดล xenoarg-char-ngram-v1".into()),
    }
}

// ---------- export_gguf ----------
fn export_gguf(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let input = resolve(ctx, &gs(args, "input")?);
    if !input.exists() { return Err(format!("ไม่พบต้นทาง {}", input.display())); }
    let output = if !os(args, "output", "").is_empty() {
        resolve(ctx, &os(args, "output", ""))
    } else {
        let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
        ctx.cwd.join(format!("{stem}.gguf"))
    };
    let converter = {
        let a = os(args, "converter", "");
        if !a.is_empty() { a }
        else if let Ok(v) = std::env::var("XENOARG_GGUF_CONVERTER") { v }
        else { ctx.cfg.setting_str("gguf_converter", "") }
    };
    if converter.trim().is_empty() {
        return Err("ยังไม่ได้ตั้งตัวแปลง GGUF — ตั้งค่า gguf_converter ใน config.json หรือ env XENOARG_GGUF_CONVERTER ให้ชี้สคริปต์แปลงของ llama.cpp (convert_hf_to_gguf.py) หรือระบุพารามิเตอร์ converter ที่มีตัวแทน {input} และ {output}".into());
    }
    if let Some(why) = dangerous_reason(&converter) {
        if !ctx.confirm_prompt(&format!("ตัวแปลงมีส่วนอันตราย ({why}) อนุญาต?")) {
            return Ok(ctx.denied("การแปลง GGUF"));
        }
    }
    let cmd = converter.replace("{input}", &input.display().to_string())
        .replace("{output}", &output.display().to_string());
    let (code, out) = crate::tools::run_capture_timeout_pub("sh", &["-c", &cmd], &ctx.cwd, std::time::Duration::from_secs(3600));
    if code != 0 {
        return Err(format!("ตัวแปลงรันไม่สำเร็จ (exit {code}): {}", trunc(&out, 3000)));
    }
    if !output.is_file() {
        return Err("ตัวแปลงจบโดยไม่มีไฟล์ผลลัพธ์ — ตรวจสอบคำสั่ง converter อีกครั้ง".into());
    }
    let mut magic = [0u8; 4];
    if let Ok(mut f) = fs::File::open(&output) {
        use std::io::Read;
        let _ = f.read_exact(&mut magic);
    }
    let size = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err("ไฟล์ GGUF ที่ได้มีขนาด 0 ไบต์ — แปลงไม่สำเร็จ".into());
    }
    let magic_str = String::from_utf8_lossy(&magic).to_string();
    if magic_str != "GGUF" {
        return Ok(format!("สร้างไฟล์ {} ({size} bytes) แล้ว แต่หัวไฟล์ไม่ใช่ GGUF ({magic_str:?}) — ตรวจตัวแปลงอีกครั้ง", output.display()));
    }
    Ok(format!("ส่งออก GGUF สำเร็จ: {} ({size} bytes, หัวไฟล์ GGUF ถูกต้อง)", output.display()))
}

// ---------- upload_hf ----------
fn upload_hf(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let path = resolve(ctx, &gs(args, "path")?);
    if !path.exists() { return Err(format!("ไม่พบ {}", path.display())); }
    let repo = gs(args, "repo_id")?;
    if !repo.contains('/') {
        return Err("repo_id ต้องอยู่ในรูป <user-or-org>/<model-name>".into());
    }
    let private = ob(args, "private", false);
    if !ctx.confirm_prompt(&format!("อัปโหลด {} ขึ้น Hugging Face repo `{repo}`{} ?\n(ไฟล์จะเผยแพร่ตามการตั้งค่า repo)", path.display(), if private { " (private)" } else { " (public)" })) {
        return Ok(ctx.denied("การอัปโหลดขึ้น Hugging Face"));
    }
    let token = ["HF_TOKEN", "HUGGING_FACE_HUB_TOKEN", "HUGGINGFACE_TOKEN"].iter()
        .find_map(|k| std::env::var(k).ok()).filter(|s| !s.is_empty());
    let (prog, mut a): (String, Vec<String>) = if command_exists("hf") {
        ("hf".into(), vec!["upload".into(), repo.clone(), path.display().to_string()])
    } else if command_exists("huggingface-cli") {
        ("huggingface-cli".into(), vec!["upload".into(), repo.clone(), path.display().to_string()])
    } else {
        return Err("ไม่พบคำสั่ง `hf`/`huggingface-cli` — ติดตั้งด้วย: pip install -U huggingface_hub แล้วล็อกอิน (hf auth login) โดย token อยู่ใน env HF_TOKEN เท่านั้น (Xenoarg ไม่แสดง token)".into());
    };
    let _ = private; // hf upload ไม่มี flag private โดยตรงในทุกเวอร์ชัน ใช้การตั้งค่า repo ผ่านเว็บแทน
    let mut cmd = Command::new(&prog);
    cmd.args(&a).current_dir(&ctx.cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(t) = &token {
        cmd.env("HF_TOKEN", t);
    }
    a.clear();
    match cmd.output() {
        Ok(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).to_string();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            if o.status.success() {
                Ok(format!("อัปโหลดขึ้น {repo} สำเร็จ\n{}", trunc(&s, 3000)))
            } else {
                Err(format!("อัปโหลดไม่สำเร็จ (exit {:?}): {}", o.status.code(), trunc(&s, 3000)))
            }
        }
        Err(e) => Err(format!("รัน {prog} ไม่ได้: {e}")),
    }
}

// ---------- remote_gpu (ssh) ----------
fn ssh_base(ctx: &Ctx, args: &Value) -> Result<(String, Vec<String>, String), String> {
    let host = gs(args, "host")?;
    let remote_dir = os(args, "remote_dir", "~/xenoarg-work");
    let mut a: Vec<String> = Vec::new();
    if let Some(p) = args.get("port").and_then(|v| v.as_u64()) {
        a.push("-p".into());
        a.push(p.to_string());
    }
    let _ = ctx;
    Ok((host, a, remote_dir))
}

fn run_ssh(host: &str, pre_args: &[String], remote_cmd: &str, cwd: &Path) -> (i32, String) {
    let mut a: Vec<&str> = pre_args.iter().map(|s| s.as_str()).collect();
    a.push(host);
    a.push(remote_cmd);
    run_capture("ssh", &a, cwd, 3600)
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn remote_gpu(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let action = gs(args, "action")?;
    if !command_exists("ssh") {
        return Err("ไม่พบคำสั่ง ssh ในเครื่องนี้ — ติดตั้ง openssh ก่อนใช้ GPU ระยะไกล".into());
    }
    let (host, pre, remote_dir) = ssh_base(ctx, args)?;
    match action.as_str() {
        "run" => {
            let command = gs(args, "command")?;
            if !ctx.confirm_prompt(&format!("รันงานบน GPU ระยะไกล {host} ใน {remote_dir}:\n{command}\nงานระยะไกลอาจมีค่าใช้จ่าย/กินเครดิตที่คุณต้องรับผิดชอบ อนุญาต?")) {
                return Ok(ctx.denied("การรันงาน GPU ระยะไกล"));
            }
            let remote_cmd = format!("mkdir -p {remote_dir} && cd {remote_dir} && (nohup sh -c {} > train.log 2>&1 & echo $! > train.pid; echo STARTED)", sh_quote(&command));
            let (code, out) = run_ssh(&host, &pre, &remote_cmd, &ctx.cwd);
            if code == 0 {
                Ok(format!("เริ่มงานบน {host} แล้ว (log ปลายทาง: {remote_dir}/train.log)\nเอาท์พุต ssh: {}", trunc(&out, 2000)))
            } else {
                Err(format!("เริ่มงานบน {host} ไม่สำเร็จ (exit {code}): {}", trunc(&out, 3000)))
            }
        }
        "status" => {
            let remote_cmd = format!("cd {remote_dir} 2>/dev/null && {{ echo ---files---; ls -la; echo ---pid---; cat train.pid 2>/dev/null; echo ---log-tail---; tail -n 60 train.log 2>/dev/null; }}");
            let (code, out) = run_ssh(&host, &pre, &remote_cmd, &ctx.cwd);
            if code == 0 {
                Ok(format!("สถานะงานบน {host}:\n{}", trunc(&out, 12000)))
            } else {
                Err(format!("เช็กสถานะบน {host} ไม่ได้ (exit {code}): {}", trunc(&out, 2000)))
            }
        }
        "stop" => {
            let pattern = os(args, "pattern", "python.*train");
            if !ctx.confirm_prompt(&format!("หยุดโปรเซสที่ตรง `{pattern}` บน {host} ?")) {
                return Ok(ctx.denied("การหยุดงานระยะไกล"));
            }
            let remote_cmd = format!("cd {remote_dir} 2>/dev/null; if [ -f train.pid ]; then kill $(cat train.pid) 2>/dev/null && echo killed-by-pid; fi; pkill -f {} && echo killed-by-pattern || echo not-running", sh_quote(&pattern));
            let (code, out) = run_ssh(&host, &pre, &remote_cmd, &ctx.cwd);
            Ok(format!("[exit {code}] {}\n{}", host, trunc(&out, 3000)))
        }
        _ => Err(format!("action ไม่รู้จัก: {action} (run|status|stop)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_roundtrip_basics() {
        let toks = tokenize_text("hello world, สวัสดี 123!");
        assert!(toks.contains(&"hello".to_string()));
        assert!(toks.contains(&",".to_string()));
        assert!(toks.contains(&"123".to_string()));
        // โทเค็นภาษาไทย: ตัวอักษรไทยเป็น alphanumeric จึงติดกันเป็นคำเดียว (ไม่มีช่องว่างในประโยค)
        assert!(toks.iter().any(|t| t.contains('ส')));
    }

    #[test]
    fn pii_scrub() {
        assert_eq!(scrub_pii("เมล a@b.com โทร 0812345678"), "เมล *** โทร ***");
        assert!(scrub_pii("ใช้ได้ปกติ").contains("ปกติ"));
    }
}
