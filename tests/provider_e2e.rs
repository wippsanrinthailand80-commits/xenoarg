mod common;
use common::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};

fn out_text(o: &std::process::Output) -> String {
    format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

#[test]
fn ollama_tool_call_then_final() {
    let chat_calls = Arc::new(AtomicUsize::new(0));
    let cc = chat_calls.clone();
    let server = FakeServer::start(move |req, _| {
        if req.path.contains("/api/tags") {
            return (200, json!({"models": [{"name": "llama-test:8b"}]}).to_string(), "application/json".to_string());
        }
        if req.path.contains("/api/chat") {
            let n = cc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if req.body.contains("ผลลัพธ์ของเครื่องมือ") || n > 0 {
                let body = "{\"message\":{\"content\":\"อ่านไฟล์เสร็จแล้วครับ\"},\"done\":true}\n";
                return (200, body.into(), "application/x-ndjson".to_string());
            }
            let tc = json!({"message": {"content": "", "tool_calls": [{"function": {"name": "read", "arguments": {"path": "note.txt"}}}]}, "done": false});
            let done = json!({"message": {"content": ""}, "done": true});
            return (200, format!("{tc}\n{done}\n"), "application/x-ndjson".to_string());
        }
        (404, "{}".into(), "application/json".to_string())
    });
    let home = tmpdir("ollama-home");
    let work = tmpdir("ollama-work");
    std::fs::write(work.join("note.txt"), "เนื้อหาในไฟล์ทดสอบ").unwrap();
    let cfg = json!({
        "default_provider": "localollama", "default_mode": "vibe", "max_steps": 10,
        "providers": [{"name": "localollama", "type": "ollama", "base_url": server.url(), "default_model": "llama-test:8b"}]
    });
    write_config(&home, cfg);

    let out = run_bin(&home, &work, &["chat", "--provider", "localollama", "--model", "llama-test:8b", "--mode", "vibe", "อ่าน note.txt ให้หน่อย"], "", &[]);
    let text = out_text(&out);
    assert!(out.status.success(), "exit ไม่สำเร็จ: {text}");
    assert!(text.contains("อ่านไฟล์เสร็จแล้วครับ"), "คำตอบสุดท้ายหาย: {text}");
    // ผลลัพธ์ของเครื่องมือ read ต้องถูกส่งกลับไปหาโมเดลในคำขอที่สองจริง
    assert!(server.all_bodies().contains("เนื้อหาในไฟล์ทดสอบ"), "tool result ไม่ถูกส่งกลับโมเดล: {}", server.all_bodies());
    server.stop();
}

#[test]
fn openai_tool_writes_file_and_key_never_printed() {
    let scripts = vec![
        tool_script("write", json!({"path": "made.txt", "content": "สร้างโดยโมเดลทดสอบ"})),
        sse_openai_text("เขียนไฟล์ให้แล้วครับ"),
    ];
    let server = start_scripted_openai(scripts);
    let home = tmpdir("openai-home");
    let work = tmpdir("openai-work");
    write_config(&home, default_test_config(&server.url(), vec![], json!({})));

    let out = run_bin(&home, &work,
        &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "vibe", "สร้างไฟล์ made.txt"],
        "", &[("TEST_OPENAI_KEY", "sk-testsecret999-target")]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("เขียนไฟล์ให้แล้วครับ"), "{text}");
    let made = std::fs::read_to_string(work.join("made.txt")).expect("model ไม่ได้เขียนไฟล์จริง");
    assert_eq!(made, "สร้างโดยโมเดลทดสอบ");
    // ความปลอดภัย: key ต้องไม่ปรากฏใน stdout/stderr และต้องถูกส่งเป็น Authorization จริง
    assert!(!text.contains("testsecret999"), "API key รั่วบนจอ: {text}");
    let auth_ok = server.requests.lock().unwrap().iter().any(|r|
        r.authorization.as_deref() == Some("Bearer sk-testsecret999-target"));
    assert!(auth_ok, "Authorization header ไม่ถูกต้อง: {:?}", server.requests.lock().unwrap().iter().map(|r| r.authorization.clone()).collect::<Vec<_>>());
    server.stop();
}

#[test]
fn anthropic_tool_use_flow() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cc = calls.clone();
    let server = FakeServer::start(move |req, _| {
        if req.path.contains("/models") && req.method == "GET" {
            return (200, json!({"data": [{"id": "claude-test-1"}]}).to_string(), "application/json".to_string());
        }
        if req.path.contains("/messages") {
            let n = cc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                let start = json!({"type": "content_block_start", "content_block": {"type": "tool_use", "id": "tu_1", "name": "list", "input": {}}});
                let stop = json!({"type": "content_block_stop"});
                let body = format!("event: content_block_start\ndata: {start}\n\nevent: content_block_stop\ndata: {stop}\n\n");
                return (200, body, "text/event-stream".to_string());
            }
            let d = json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "เห็นไฟล์ในโฟลเดอร์แล้วครับ"}});
            return (200, format!("event: content_block_delta\ndata: {d}\n\n"), "text/event-stream".to_string());
        }
        (404, "{}".into(), "application/json".to_string())
    });
    let home = tmpdir("anth-home");
    let work = tmpdir("anth-work");
    std::fs::write(work.join("x.txt"), "x").unwrap();
    let cfg = json!({
        "default_provider": "ant", "default_mode": "vibe", "max_steps": 10,
        "providers": [{"name": "ant", "type": "anthropic", "base_url": format!("{}/v1", server.url()), "api_key_env": "TEST_ANTH_KEY", "supports_effort": true}]
    });
    write_config(&home, cfg);
    let out = run_bin(&home, &work, &["chat", "--provider", "ant", "--model", "claude-test-1", "--mode", "vibe", "ดูไฟล์ในโฟลเดอร์"], "", &[("TEST_ANTH_KEY", "sk-ant-test-123")]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("เห็นไฟล์ในโฟลเดอร์แล้วครับ"), "{text}");
    assert!(!text.contains("sk-ant-test-123"), "key รั่ว: {text}");
    assert!(server.all_bodies().contains("tool_result") || server.all_bodies().contains("x.txt"));
    server.stop();
}

#[test]
fn google_function_call_flow() {
    let calls = Arc::new(AtomicUsize::new(0));
    let cc = calls.clone();
    let server = FakeServer::start(move |req, _| {
        if req.path.contains("/models") && req.method == "GET" {
            return (200, json!({"models": [{"name": "models/gemini-test"}]}).to_string(), "application/json".to_string());
        }
        if req.path.contains("streamGenerateContent") {
            let n = cc.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                let v = json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "read", "args": {"path": "g.txt"}}}]}}]});
                return (200, format!("data: {v}\n\n"), "text/event-stream".to_string());
            }
            let v = json!({"candidates": [{"content": {"parts": [{"text": "อ่าน g.txt ให้แล้วครับ"}]}}]});
            return (200, format!("data: {v}\n\n"), "text/event-stream".to_string());
        }
        (404, "{}".into(), "application/json".to_string())
    });
    let home = tmpdir("goog-home");
    let work = tmpdir("goog-work");
    std::fs::write(work.join("g.txt"), "ข้อมูลลับของกูเกิลเทสต์").unwrap();
    let cfg = json!({
        "default_provider": "gog", "default_mode": "vibe", "max_steps": 10,
        "providers": [{"name": "gog", "type": "google", "base_url": format!("{}/v1beta", server.url()), "api_key_env": "TEST_GOOG_KEY", "supports_effort": true}]
    });
    write_config(&home, cfg);
    let out = run_bin(&home, &work, &["chat", "--provider", "gog", "--model", "gemini-test", "--mode", "vibe", "อ่าน g.txt"], "", &[("TEST_GOOG_KEY", "AIza-test-key-123")]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("อ่าน g.txt ให้แล้วครับ"), "{text}");
    assert!(!text.contains("AIza-test-key-123"), "key รั่ว: {text}");
    assert!(server.all_bodies().contains("ข้อมูลลับของกูเกิลเทสต์"), "tool result ไม่กลับไปหาโมเดล");
    server.stop();
}

#[test]
fn plan_mode_blocks_write() {
    let scripts = vec![
        tool_script("write", json!({"path": "should-not-exist.txt", "content": "x"})),
        sse_openai_text("รับทราบ จะไม่แก้ไฟล์ในโหมด Plan ครับ"),
    ];
    let server = start_scripted_openai(scripts);
    let home = tmpdir("plan-home");
    let work = tmpdir("plan-work");
    write_config(&home, default_test_config(&server.url(), vec![], json!({})));
    let out = run_bin(&home, &work, &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "plan", "เขียนไฟล์ให้หน่อย"], "", &[]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(!work.join("should-not-exist.txt").exists(), "โหมด Plan แก้ไฟล์จริง — ผิดสเปก");
    assert!(server.all_bodies().contains("ไม่ได้รับอนุญาตในโหมด Plan"), "โมเดลไม่เห็นเหตุผลการปฏิเสธ: {}", server.all_bodies());
    server.stop();
}

#[test]
fn max_steps_stops_loop() {
    // โมเดลเรียกเครื่องมือวนไม่รู้จบ -> ต้องหยุดที่ max_steps ที่ตั้งไว้
    let scripts: Vec<String> = (0..10).map(|_| tool_script("read", json!({"path": "a.txt"}))).collect();
    let server = start_scripted_openai(scripts);
    let home = tmpdir("maxsteps-home");
    let work = tmpdir("maxsteps-work");
    std::fs::write(work.join("a.txt"), "a").unwrap();
    let mut cfg = default_test_config(&server.url(), vec![], json!({}));
    cfg["max_steps"] = json!(2);
    write_config(&home, cfg);
    let out = run_bin(&home, &work, &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "vibe", "วนอ่านไฟล์"], "", &[]);
    let text = out_text(&out);
    assert!(!out.status.success(), "ควรจบแบบผิดพลาดเมื่อครบ max_steps: {text}");
    assert!(text.contains("ครบ 2 รอบ"), "ไม่มีข้อความ max_steps: {text}");
    server.stop();
}

#[test]
fn dangerous_bash_asks_and_denial_keeps_files() {
    let scripts = vec![
        tool_script("bash", json!({"command": "rm -rf precious-dir"})),
        sse_openai_text("โอเค ไม่ลบครับ"),
    ];
    let server = start_scripted_openai(scripts);
    let home = tmpdir("danger-home");
    let work = tmpdir("danger-work");
    std::fs::create_dir_all(work.join("precious-dir")).unwrap();
    std::fs::write(work.join("precious-dir").join("keep.txt"), "keep").unwrap();
    write_config(&home, default_test_config(&server.url(), vec![], json!({})));
    // ผู้ใช้ตอบ n ให้คำถามยืนยัน
    let out = run_bin(&home, &work, &["chat", "--provider", "testopenai", "--model", "fake-model-1", "--mode", "vibe", "ลบโฟลเดอร์"], "n\n", &[]);
    let text = out_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(work.join("precious-dir").join("keep.txt").exists(), "ไฟล์ถูกลบทั้งที่ผู้ใช้ปฏิเสธ");
    assert!(server.all_bodies().contains("ไม่อนุญาต"), "โมเดลไม่ทราบว่าถูกปฏิเสธ");
    server.stop();
}

#[test]
fn serve_protocol_ping_state_validate() {
    let home = tmpdir("serve-home");
    let work = tmpdir("serve-work");
    let cfg = json!({
        "default_provider": "testopenai", "default_mode": "vibe", "max_steps": 25,
        "providers": [
            {"name": "testopenai", "type": "openai", "base_url": "http://127.0.0.1:9/v1", "supports_effort": true},
            {"name": "ollama", "type": "ollama", "base_url": "http://127.0.0.1:9", "supports_effort": false}
        ]
    });
    write_config(&home, cfg);
    let bin = env!("CARGO_BIN_EXE_xenoarg");
    let mut child = std::process::Command::new(bin)
        .arg("serve")
        .current_dir(&work)
        .env("XENOARG_HOME", &home)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn().unwrap();
    let mut si = child.stdin.take().unwrap();
    let mut so = child.stdout.take().unwrap();
    let send = |si: &mut std::process::ChildStdin, v: Value| {
        writeln!(si, "{}", v).unwrap();
        si.flush().unwrap();
    };
    let recv_line = |so: &mut std::process::ChildStdout| -> Value {
        let mut buf = vec![0u8; 8192];
        // อ่านทีละบรรทัดแบบง่ายด้วย read_until ผ่าน BufReader ชั้นนอกที่ครอบไว้ไม่ได้ — ใช้การอ่านไบต์และแยก \n
        let mut line: Vec<u8> = Vec::new();
        loop {
            let n = so.read(&mut buf).unwrap();
            assert!(n > 0, "serve ปิดก่อนตอบ");
            for b in &buf[..n] {
                if *b == b'\n' {
                    return serde_json::from_slice(&line).expect("JSON จาก serve อ่านไม่ได้");
                }
                line.push(*b);
            }
        }
    };

    send(&mut si, json!({"id": 1, "method": "ping"}));
    let r1 = recv_line(&mut so);
    assert_eq!(r1.get("result").and_then(|r| r.get("ok")).and_then(|v| v.as_bool()), Some(true), "{r1}");

    send(&mut si, json!({"id": 2, "method": "state", "params": {"provider": "testopenai", "model": "gpt-4o"}}));
    let r2 = recv_line(&mut so);
    let provs = r2.pointer("/result/providers").and_then(|v| v.as_array()).expect("state ต้องมี providers");
    assert!(provs.iter().all(|p| p.get("api_key").is_none()), "state รั่ว key: {provs:?}");

    // โหมด build + โมเดลปิด -> ต้องเตือนพร้อมข้อความตามสเปก
    send(&mut si, json!({"id": 3, "method": "validate_selection", "params": {"mode": "build", "provider": "testopenai", "model": "gpt-4o"}}));
    let r3 = recv_line(&mut so);
    assert_eq!(r3.pointer("/result/show_closed_warning").and_then(|v| v.as_bool()), Some(true), "{r3}");
    let wt = r3.pointer("/result/warning_text").and_then(|v| v.as_str()).unwrap_or("");
    assert!(wt.starts_with("คุณกำลังใช้โมเดลปิด"), "ข้อความเตือนไม่ตรงสเปก: {wt}");

    // ollama ไม่รองรับ effort
    send(&mut si, json!({"id": 4, "method": "validate_selection", "params": {"mode": "vibe", "provider": "ollama", "model": "llama3.1"}}));
    let r4 = recv_line(&mut so);
    assert_eq!(r4.pointer("/result/effort_supported").and_then(|v| v.as_bool()), Some(false), "{r4}");
    assert_eq!(r4.pointer("/result/show_closed_warning").and_then(|v| v.as_bool()), Some(false), "{r4}");

    // ปุ่มตรวจ subagent: ต้องตอบ active/max/sessions ได้โดยไม่พัง
    send(&mut si, json!({"id": 6, "method": "subagents", "params": {}}));
    let r6 = recv_line(&mut so);
    assert_eq!(r6.pointer("/result/active").and_then(|v| v.as_u64()), Some(0), "{r6}");
    assert_eq!(r6.pointer("/result/max").and_then(|v| v.as_u64()), Some(2), "{r6}");
    assert!(r6.pointer("/result/sessions").and_then(|v| v.as_array()).is_some(), "{r6}");

    send(&mut si, json!({"id": 5, "method": "tools", "params": {"mode": "plan"}}));
    let r5 = recv_line(&mut so);
    let tools_plan: Vec<String> = r5.pointer("/result/tools").and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|t| t.as_str().map(|s| s.to_string())).collect()).unwrap_or_default();
    assert!(tools_plan.contains(&"grep".to_string()));
    assert!(!tools_plan.contains(&"write".to_string()), "โหมด Plan เห็นเครื่องมือเขียนไฟล์: {tools_plan:?}");

    let _ = writeln!(si, "{}", json!({"id": 9, "method": "shutdown"}));
    let _ = si.flush();
    let _ = child.wait();
}

#[test]
fn doctor_and_providers_do_not_leak_keys() {
    let home = tmpdir("doc-home");
    let work = tmpdir("doc-work");
    write_config(&home, default_test_config("http://127.0.0.1:9", vec![], json!({})));
    // ใส่ key ปลอมลง secrets.json
    std::fs::write(home.join("secrets.json"), json!({"testopenai": "sk-doctorsecret777"}).to_string()).unwrap();
    let o1 = run_bin(&home, &work, &["doctor"], "", &[]);
    let t1 = out_text(&o1);
    assert!(o1.status.success(), "{t1}");
    assert!(!t1.contains("doctorsecret777"), "doctor รั่ว key: {t1}");
    assert!(t1.contains("has_key\": true") || t1.contains("\"has_key\": true"), "{t1}");
    let o2 = run_bin(&home, &work, &["providers"], "", &[]);
    let t2 = out_text(&o2);
    assert!(!t2.contains("doctorsecret777"), "providers รั่ว key: {t2}");
    // ไฟล์ config หลังรันต้องไม่มี key ปะปน
    let cfg_text = std::fs::read_to_string(home.join("config.json")).unwrap();
    assert!(!cfg_text.contains("doctorsecret777"));
}
