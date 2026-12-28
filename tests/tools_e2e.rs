mod common;
use common::*;
use serde_json::{json, Value};
use std::process::Command as Proc;

fn out_text(o: &std::process::Output) -> String {
    format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn run_seq_mode(home: &std::path::Path, work: &std::path::Path, seq: Vec<Value>, stdin_data: &str, extra_cfg: Value, mode: &str) -> (std::process::Output, FakeServer) {
    let scripts: Vec<String> = seq.iter().map(|s| {
        let name = s.get("_tool").and_then(|v| v.as_str()).unwrap();
        let args = s.get("_args").cloned().unwrap_or_else(|| json!({}));
        tool_script(name, args)
    }).chain(std::iter::once(sse_openai_text("ทำงานครบทุกขั้นตอนแล้วครับ"))).collect();
    let server = start_scripted_openai(scripts);
    write_config(home, default_test_config(&server.url(), vec![], extra_cfg));
    let out = run_bin(home, work,
        &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", mode, "ทำตามขั้นตอนทดสอบ"],
        stdin_data, &[]);
    (out, server)
}

fn run_seq(home: &std::path::Path, work: &std::path::Path, _server_url: &str, seq: Vec<Value>, stdin_data: &str, extra_cfg: Value) -> (std::process::Output, FakeServer) {
    run_seq_mode(home, work, seq, stdin_data, extra_cfg, "vibe")
}

fn tv(tool: &str, args: Value) -> Value {
    json!({"_tool": tool, "_args": args})
}

#[test]
fn file_and_search_tools_sequence() {
    let home = tmpdir("files-home");
    let work = tmpdir("files-work");
    let initial = "fn คำนวณ_ratio(a: i32) -> i32 { a * 2 }\nfn main() { println!(\"{}\", คำนวณ_ratio(21)); }\n";
    std::fs::write(work.join("main.rs"), initial).unwrap();
    let patch_text = "@@ -1,2 +1,3 @@\n fn คำนวณ_ratio(a: i32) -> i32 { a * 2 }\n+// เพิ่มบรรทัดนี้ด้วย patch\n fn main() { println!(\"{}\", คำนวณ_ratio(21)); }\n";
    // หมายเหตุ: patch ใช้บรรทัดแรกของไฟล์เป็นบริบทตรง ๆ
    let patch_text = patch_text.replace(" fn คำนวณ_ratio", "fn คำนวณ_ratio").replace(" fn main()", "fn main()");
    let seq = vec![
        tv("write", json!({"path": "notes/a.txt", "content": "บรรทัดหนึ่ง\nบรรทัดสอง hello world"})),
        tv("read", json!({"path": "notes/a.txt"})),
        tv("edit", json!({"path": "notes/a.txt", "old_string": "hello world", "new_string": "สวัสดีโลก"})),
        tv("patch", json!({"path": "main.rs", "patch": patch_text})),
        tv("list", json!({"path": "notes"})),
        tv("tree", json!({"path": ".", "max_depth": 2})),
        tv("grep", json!({"pattern": "สวัสดีโลก"})),
        tv("glob", json!({"pattern": "**/*.rs"})),
        tv("find_symbol", json!({"name": "main"})),
        tv("find_references", json!({"name": "คำนวณ_ratio"})),
        tv("move", json!({"src": "notes/a.txt", "dst": "notes/b.txt"})),
        tv("delete", json!({"path": "notes/b.txt"})),
    ];
    let (out, server) = run_seq(&home, &work, "", seq, "y\n", json!({}));
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(!work.join("notes/b.txt").exists(), "delete ไม่ได้ลบจริง (ผู้ใช้ตอบ y แล้ว)");
    assert!(work.join("notes").join("a.txt").exists() == false);
    let main_rs = std::fs::read_to_string(work.join("main.rs")).unwrap();
    assert!(main_rs.contains("เพิ่มบรรทัดนี้ด้วย patch"), "patch ไม่ทำงาน: {main_rs}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("สวัสดีโลก"), "grep ไม่เจอเนื้อหาที่แก้: ไม่พบในผลเครื่องมือที่ส่งโมเดล");
    // ข้อความ grep ในผลลัพธ์เครื่องมือต้องมีชื่อไฟล์
    assert!(bodies.contains("a.txt"), "ผล grep ไม่มีชื่อไฟล์");
    server.stop();
}

fn git_run(work: &std::path::Path, args: &[&str]) {
    let st = Proc::new("git").args(args).current_dir(work).status().expect("git");
    assert!(st.success(), "git {:?} ล้มเหลว", args);
}

#[test]
fn terminal_and_git_tools_sequence() {
    let home = tmpdir("git-home");
    let work = tmpdir("git-work");
    git_run(&work, &["init", "-q"]);
    git_run(&work, &["config", "user.email", "t@t.local"]);
    git_run(&work, &["config", "user.name", "Tester"]);
    std::fs::write(work.join("seed.txt"), "seed").unwrap();
    git_run(&work, &["add", "."]);
    git_run(&work, &["commit", "-qm", "initial"]);

    let seq = vec![
        tv("bash", json!({"command": "printf 'pipeline-ok\\n' && pwd"})),
        tv("run_background", json!({"command": "printf 'bg-line-1\\n'; printf 'bg-line-2\\n'", "label": "งานพื้นหลังทดสอบ"})),
        tv("read_logs", json!({})),
        tv("git_status", json!({})),
        tv("write", json!({"path": "feature.rs", "content": "fn feature() {}\n"})),
        tv("git_commit", json!({"message": "เพิ่ม feature.rs", "add_all": true})),
        tv("git_log", json!({"n": 5})),
        tv("git_diff", json!({})),
        tv("git_branch", json!({"action": "create", "name": "ทดลอง"})),
        tv("git_branch", json!({"action": "list"})),
        tv("git_undo", json!({"action": "last_commit"})),
        tv("git_push", json!({"remote": "origin"})),
    ];
    // stdin: y สำหรับ git_undo, n สำหรับ git_push -> push ไม่ควรทำงาน
    let (out, server) = run_seq(&home, &work, "", seq, "y\nn\n", json!({}));
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("pipeline-ok"), "bash ไม่ได้รันจริง");
    assert!(bodies.contains("bg-line-1") || bodies.contains("bg-line-2"), "log งานเบื้องหลังไม่อ่านได้จริง: {bodies}");
    assert!(bodies.contains("initial"), "git_log ไม่เห็น commit เริ่มต้น");
    // หลัง undo commit ล่าสุด (feature) commit เหลือเฉพาะ initial
    let log = Proc::new("git").args(["log", "--oneline"]).current_dir(&work).output().unwrap();
    let log_s = String::from_utf8_lossy(&log.stdout).to_string();
    assert!(log_s.contains("initial") && !log_s.contains("feature.rs"), "git_undo ไม่ทำงานจริง: {log_s}");
    assert!(work.join("feature.rs").exists(), "soft undo ต้องเก็บไฟล์ไว้");
    assert!(bodies.contains("ไม่อนุญาต"), "push ที่ผู้ใช้ปฏิเสธต้องแจ้งโมเดลว่าไม่ทำ");
    server.stop();
}

#[test]
fn code_checks_sequence_on_python_project() {
    let home = tmpdir("checks-home");
    let work = tmpdir("checks-work");
    std::fs::create_dir_all(work.join("tests")).unwrap();
    std::fs::write(work.join("calc.py"), "def add(a, b):\n    return a + b\n").unwrap();
    std::fs::write(work.join("tests").join("test_calc.py"),
        "import unittest\nimport sys, os\nsys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))\nfrom calc import add\nclass T(unittest.TestCase):\n    def test_add(self):\n        self.assertEqual(add(2, 3), 5)\n").unwrap();
    std::fs::write(work.join("pyproject.toml"), "[build-system]\nrequires=[\"setuptools\"]\n[project]\nname=\"x\"\nversion=\"0.1.0\"\n").unwrap();
    let seq = vec![
        tv("test", json!({})),
        tv("lint", json!({})),
        tv("format", json!({})),
        tv("typecheck", json!({})),
        tv("build", json!({})),
    ];
    let (out, server) = run_seq(&home, &work, "", seq, "", json!({}));
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("Ran 1 test") || bodies.contains("OK"), "เทสต์จริงไม่ได้ถูกส่งผลกลับ: {bodies}");
    // lint/typecheck/format ต้องสื่อความจริง (รันจริงหรือบอกไม่มีตัวติดตั้ง) ห้ามอ้างสำเร็จหลอก
    assert!(bodies.contains("exit") || bodies.contains("ไม่มี") || bodies.contains("ไม่พบ"), "ผลตรวจโค้ดควรระบุสถานะจริง");
    server.stop();
}

#[test]
fn web_tools_against_local_server() {
    // เซิร์ฟเวอร์เว็บแยกสำหรับ fetch/search
    let web = FakeServer::start(|req, _| {
        if req.path.starts_with("/page") {
            (200, "<html><body><h1>หัวหน้าเว็บทดสอบ</h1><p>เนื้อหาเด่นชัด abc123</p><script>evil()</script></body></html>".into(), "text/html".to_string())
        } else if req.path.contains("q=") {
            let html = r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2Fdocs&amp;x=1">เอกสารตัวอย่าง</a><a class="result__snippet">สรุปเอกสารสั้น</a></div>"#;
            (200, html.into(), "text/html".to_string())
        } else {
            (404, "no".into(), "text/plain".to_string())
        }
    });
    let home = tmpdir("web-home");
    let work = tmpdir("web-work");
    std::fs::write(work.join("doc.txt"), "เอกสารในเครื่อง local-doc-42").unwrap();
    let search_tpl = format!("{}/search?q={{query}}", web.url());
    let seq = vec![
        tv("web_fetch", json!({"url": format!("{}/page", web.url())})),
        tv("web_search", json!({"query": "เอกสารตัวอย่าง ทดสอบ"})),
        tv("read_docs", json!({"url": "doc.txt"})),
    ];
    let (out, server) = run_seq(&home, &work, "", seq, "", json!({"web_search_url": search_tpl}));
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("หัวหน้าเว็บทดสอบ"), "web_fetch ไม่แปลง HTML จริง");
    assert!(!bodies.contains("evil()"), "script ไม่ควรเหลือในข้อความเว็บ");
    assert!(bodies.contains("เอกสารตัวอย่าง"), "web_search แกะผลไม่สำเร็จ");
    assert!(bodies.contains("local-doc-42"), "read_docs อ่านไฟล์ในเครื่องไม่ได้");
    server.stop();
    web.stop();
}

#[test]
fn todo_memory_ask_packages_termux_sequence() {
    let home = tmpdir("misc-home");
    let work = tmpdir("misc-work");
    let seq = vec![
        tv("todo", json!({"action": "add", "text": "ตรวจไฟล์สำคัญ"})),
        tv("todo", json!({"action": "list"})),
        tv("todo", json!({"action": "done", "index": 1})),
        tv("memory", json!({"action": "remember", "text": "ผู้ใช้ชอบตอบสั้น ๆ", "tags": "preference"})),
        tv("memory", json!({"action": "search", "query": "ตอบสั้น"})),
        tv("memory", json!({"action": "list"})),
        tv("ask_user", json!({"question": "ใช้สีธีมไหนดี?", "options": "มืด|สว่าง"})),
        tv("check_versions", json!({"names": "python3,definitely-not-installed-xyz"})),
        tv("battery", json!({})),
        tv("clipboard", json!({"action": "get"})),
        tv("notify", json!({"title": "ทดสอบ", "body": "สวัสดี"})),
        tv("vibrate", json!({"ms": 100})),
        // ลบ memory ตัวที่เพิ่งจำ (ค้น id จากผลลัพธ์ไม่ทันในสคริปต์ จึงใช้ forget ด้วย id ผิดเงื่อนไขที่คาดไว้? จะแยกเทสต์ด้านล่าง)
    ];
    let (out, server) = run_seq(&home, &work, "", seq, "ใช้ธีมมืดครับ\n", json!({}));
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("ตรวจไฟล์สำคัญ"), "todo ไม่ทำงาน");
    assert!(bodies.contains("ตอบสั้น ๆ"), "memory ค้นคืนไม่ได้");
    assert!(bodies.contains("ใช้ธีมมืดครับ"), "ask_user ไม่ได้รับคำตอบจากผู้ใช้");
    assert!(bodies.contains("python3"), "check_versions ควรเช็ก python3 ได้");
    // บนเครื่องจำลองนี้ Termux:API อาจไม่มี ต้องบอกตามจริงว่าไม่มี ไม่ใช่สำเร็จหลอก
    assert!(bodies.contains("ไม่มี Termux:API") || bodies.contains("ส่งการแจ้งเตือนแล้ว") || bodies.contains("ไม่พบตัวอ่านคลิปบอร์ด") || bodies.contains("คลิปบอร์ด"), "ผล Termux:API ต้องตรงความจริง");
    server.stop();
}

#[test]
fn memory_forget_with_real_id_via_two_sessions() {
    // รอบแรกจำข้อมูลและดึง id จากไฟล์ memory โดยตรง แล้วรอบสองใช้ memory forget
    let home = tmpdir("mem2-home");
    let work = tmpdir("mem2-work");
    let seq1 = vec![tv("memory", json!({"action": "remember", "text": "ข้อมูลชั่วคราวสำหรับลบ", "tags": "temp"}))];
    let (out1, s1) = run_seq(&home, &work, "", seq1, "", json!({}));
    assert!(out_text(&out1).contains("ทำงานครบ"));
    s1.stop();
    let mem_raw = std::fs::read_to_string(home.join("memory.json")).expect("memory.json ต้องถูกสร้างในเครื่อง");
    let items: Vec<Value> = serde_json::from_str(&mem_raw).unwrap();
    assert_eq!(items.len(), 1);
    let id = items[0].get("id").and_then(|v| v.as_str()).unwrap().to_string();
    // รอบสอง: ใช้ config เดิมแต่เปิด session ใหม่ด้วยคำสั่ง memory ผ่าน sequence ใหม่
    let scripts = vec![
        tool_script("memory", json!({"action": "forget", "id": id})),
        tool_script("memory", json!({"action": "list"})),
        sse_openai_text("ลบให้แล้วครับ"),
    ];
    let server = start_scripted_openai(scripts);
    write_config(&home, default_test_config(&server.url(), vec![], json!({})));
    let out = run_bin(&home, &work, &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "vibe", "ลืมข้อมูลนั้น"], "", &[]);
    assert!(out.status.success(), "{}", out_text(&out));
    let after: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(home.join("memory.json")).unwrap()).unwrap();
    assert!(after.is_empty(), "memory forget ไม่ลบจริง: {after:?}");
    server.stop();
}

#[test]
fn ai_tools_sequence_with_local_hf_and_gguf_converter() {
    // HF API จำลองเฉพาะ dataset_search
    let hf = FakeServer::start(|req, _| {
        if req.path.contains("/datasets") {
            (200, json!([{"id": "org/test-data", "downloads": 123, "likes": 7}]).to_string(), "application/json".to_string())
        } else {
            (404, "{}".into(), "application/json".to_string())
        }
    });
    let home = tmpdir("ai-home");
    let work = tmpdir("ai-work");
    std::fs::write(work.join("raw.txt"), "บรรทัดซ้ำ\nบรรทัดซ้ำ\n\nติดต่อ a@b.com ได้เลย\nข้อความดี ๆ\n").unwrap();
    std::fs::write(work.join("corpus.txt"), "แมวร้องเหมียว แมวชอบนอน\nหมานอนหลับ หมาร้องโฮ่ง\nแมวและหมาเป็นเพื่อนกัน\n".repeat(20)).unwrap();
    // ตัวแปลง GGUF ปลอมแบบ script จริง: เขียนหัว GGUF ตามสเปกไฟล์
    let conv = work.join("fake_convert.py");
    std::fs::write(&conv, "import sys\ninp, out = sys.argv[sys.argv.index('--input')+1], sys.argv[sys.argv.index('--output')+1]\nopen(out,'wb').write(b'GGUF' + b'\\x03\\x00\\x00\\x00' + open(inp,'rb').read()[:64])\nprint('converted')\n").unwrap();
    let conv_cmd = format!("python3 {} --input {{input}} --output {{output}}", conv.display());

    let seq = vec![
        tv("dataset_search", json!({"query": "test-data"})),
        tv("dataset_clean", json!({"input": "raw.txt", "output": "clean.txt"})),
        tv("tokenize", json!({"action": "train", "input": "corpus.txt", "output": "vocab.json"})),
        tv("tokenize", json!({"action": "encode", "input": "corpus.txt", "vocab_path": "vocab.json"})),
        tv("train", json!({"backend": "ngram", "input": "corpus.txt", "output": "model.json", "order": 2})),
        tv("evaluate", json!({"model_path": "model.json", "input": "corpus.txt"})),
        tv("checkpoint", json!({"action": "save", "path": "model.json", "name": "ckpt1"})),
        tv("checkpoint", json!({"action": "list"})),
        tv("quantize", json!({"input": "model.json", "output": "model-q8.json", "bits": 8})),
        tv("export_gguf", json!({"input": "model.json", "output": "model.gguf", "converter": conv_cmd})),
        tv("upload_hf", json!({"path": "model.gguf", "repo_id": "someone/model"})),
        tv("remote_gpu", json!({"action": "status", "host": "127.0.0.1", "port": 1})),
    ];
    let (out, server) = run_seq_mode(&home, &work, seq, "n\n", json!({"hf_api_base": format!("{}/api", hf.url())}), "build");
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("org/test-data"), "dataset_search ไม่ได้ข้อมูลจาก HF API จำลอง");
    assert!(bodies.contains("ทำความสะอาดข้อมูลแล้ว"), "dataset_clean ไม่ทำงาน");
    assert!(bodies.contains("perplexity"), "evaluate ต้องคำนวณ perplexity จริง");
    assert!(bodies.contains("quantize เป็น 8 บิต"), "quantize ไม่ทำงาน");
    assert!(bodies.contains("ส่งออก GGUF สำเร็จ"), "export_gguf ไม่สำเร็จ: {bodies}");
    // อัปโหลดถูกปฏิเสธด้วย n จึงต้องไม่มีการอัปโหลด และโมเดลเห็นข้อความปฏิเสธ
    assert!(bodies.contains("ไม่อนุญาต"), "upload_hf ต้องถามยืนยันก่อน");
    // ไฟล์จริงบนดิสก์
    let clean = std::fs::read_to_string(work.join("clean.txt")).expect("clean.txt ต้องถูกสร้าง");
    assert!(clean.contains("ข้อความดี ๆ") && !clean.contains("a@b.com"), "clean ไม่ถูกต้อง: {clean}");
    assert!(work.join("model.json").is_file());
    assert!(work.join("model-q8.json").is_file());
    let gguf = std::fs::read(work.join("model.gguf")).expect("GGUF ต้องถูกสร้าง");
    assert_eq!(&gguf[..4], b"GGUF");
    assert!(home.join("checkpoints").join("ckpt1.json").is_file(), "checkpoint ไม่ถูกบันทึกในเครื่อง");
    server.stop();
    hf.stop();
}

#[test]
fn mcp_and_skills_sequence() {
    let home = tmpdir("ext-home");
    let work = tmpdir("ext-work");
    // สกิลตัวอย่างในโปรเจกต์
    let skill_dir = work.join(".xenoarg").join("skills").join("demo-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: demo-skill\ndescription: สกิลตัวอย่างสำหรับเทสต์\n---\nให้ตรวจโค้ดทุกครั้งก่อนสรุป (คำแนะนำจากสกิล)\n").unwrap();
    // MCP server ตัวเล็กเขียนเอง: initialize, tools/list, tools/call(echo)
    let mcp_script = work.join("tiny_mcp.py");
    std::fs::write(&mcp_script, r#"
import sys, json
def send(obj):
    sys.stdout.write(json.dumps(obj)+"\n"); sys.stdout.flush()
for line in sys.stdin:
    line=line.strip()
    if not line: continue
    req=json.loads(line)
    method=req.get("method","")
    rid=req.get("id")
    if method=="initialize":
        send({"jsonrpc":"2.0","id":rid,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"tiny","version":"0"}}})
    elif method=="notifications/initialized":
        pass
    elif method=="tools/list":
        send({"jsonrpc":"2.0","id":rid,"result":{"tools":[{"name":"echo","description":"สะท้อนข้อความ","inputSchema":{"type":"object","properties":{"text":{"type":"string"}}}}]}})
    elif method=="tools/call":
        args=req.get("params",{}).get("arguments",{})
        send({"jsonrpc":"2.0","id":rid,"result":{"content":[{"type":"text","text":"ECHO:"+str(args.get("text",""))}]}})
    elif rid is not None:
        send({"jsonrpc":"2.0","id":rid,"error":{"code":-32601,"message":"unknown method"}})
"#).unwrap();

    let seq = vec![
        tv("skills", json!({"action": "list"})),
        tv("skills", json!({"action": "load", "name": "demo-skill"})),
        tv("mcp", json!({"action": "list"})),
        tv("mcp__tiny__echo", json!({"text": "สวัสดี MCP"})),
    ];
    let extra = json!({"mcp_servers": [{"name": "tiny", "command": "python3", "args": [mcp_script.display().to_string()]}]});
    let (out, server) = run_seq(&home, &work, "", seq, "", extra);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    let bodies = server.all_bodies();
    assert!(bodies.contains("demo-skill"), "skills list ไม่เห็นสกิล");
    assert!(bodies.contains("คำแนะนำจากสกิล"), "skills load ไม่คืนเนื้อหาจริง");
    assert!(bodies.contains("ECHO:สวัสดี MCP"), "MCP tools/call ผ่านโปรโตคอลจริงไม่สำเร็จ: {bodies}");
    server.stop();
}

#[test]
fn subagent_tool_runs_nested_chat() {
    // โมเดลหลักสั่ง subagent ให้อ่านไฟล์ ส่วน subagent ใช้เซิร์ฟเวอร์เดียวกันตอบอีกสคริปต์
    // สคริปต์คิวใช้ร่วมกัน: req1=หลักเรียก subagent, req2=ย่อยเรียก read, req3=ย่อยจบ, req4=หลักจบ
    let scripts = vec![
        tool_script("subagent", json!({"task": "อ่านไฟล์ note.txt แล้วสรุปสั้น ๆ"})),
        tool_script("read", json!({"path": "note.txt"})),
        sse_openai_text("สรุปย่อย: ไฟล์มีข้อความว่า TOKEN-XYZ"),
        sse_openai_text("งานเสร็จจาก subagent แล้วครับ"),
    ];
    let server = start_scripted_openai(scripts);
    let home = tmpdir("sub-home");
    let work = tmpdir("sub-work");
    std::fs::write(work.join("note.txt"), "TOKEN-XYZ เนื้อหาจริง").unwrap();
    write_config(&home, default_test_config(&server.url(), vec![], json!({})));
    let out = run_bin(&home, &work, &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "vibe", "ให้ subagent อ่านไฟล์"], "", &[]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("งานเสร็จจาก subagent"), "{text}");
    assert!(server.all_bodies().contains("TOKEN-XYZ"), "subagent ไม่ได้อ่านไฟล์จริง");
    // ประวัติ subagent ต้องแยกเซสชันย่อยในเครื่อง
    let sessions_dir = home.join("sessions");
    let mut found_sub = false;
    let mut found_xg = false;
    for e in std::fs::read_dir(&sessions_dir).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if n.contains("-sub") { found_sub = true; }
        if n.contains("-sub") && n.ends_with(".xg") { found_xg = true; }
    }
    assert!(found_sub, "ไม่พบไฟล์เซสชันของ subagent");
    assert!(found_xg, "ไฟล์เซสชันของ subagent ต้องใช้สกุล .xg โดยเฉพาะ");
    server.stop();
}
