use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub body: String,
    pub authorization: Option<String>,
    pub headers: Vec<(String, String)>,
}

pub struct FakeServer {
    pub addr: String,
    pub requests: Arc<Mutex<Vec<Req>>>,
    pub calls: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl FakeServer {
    pub fn start<F>(handler: F) -> FakeServer
    where
        F: Fn(&Req, usize) -> (u16, String, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fake server");
        listener.set_nonblocking(true).expect("nonblocking");
        let addr = listener.local_addr().unwrap().to_string();
        let requests: Arc<Mutex<Vec<Req>>> = Arc::new(Mutex::new(Vec::new()));
        let calls = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let handler = Arc::new(handler);
        let (reqs2, calls2, stop2) = (requests.clone(), calls.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop2.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let handler = handler.clone();
                        let reqs = reqs2.clone();
                        let calls = calls2.clone();
                        std::thread::spawn(move || {
                            handle_conn(&mut stream, &*handler, &reqs, &calls);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        FakeServer { addr, requests, calls, stop }
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn all_bodies(&self) -> String {
        self.requests.lock().unwrap().iter().map(|r| r.body.clone()).collect::<Vec<_>>().join("\n---REQ---\n")
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle_conn<F>(stream: &mut TcpStream, handler: &F, requests: &Arc<Mutex<Vec<Req>>>, calls: &Arc<AtomicUsize>)
where
    F: Fn(&Req, usize) -> (u16, String, String) + Send + Sync,
{
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
                    header_end = pos;
                    break;
                }
                if buf.len() > 1_000_000 { return; }
            }
            Err(_) => return,
        }
    }
    let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_text.lines();
    let first = lines.next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut content_len = 0usize;
    let mut authorization = None;
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_string();
            let v = v.trim().to_string();
            if k.eq_ignore_ascii_case("content-length") {
                content_len = v.parse().unwrap_or(0);
            }
            if k.eq_ignore_ascii_case("authorization") {
                authorization = Some(v.clone());
            }
            headers.push((k, v));
        }
    }
    let body_start = header_end + 4;
    while buf.len() - body_start < content_len {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    let body = String::from_utf8_lossy(&buf[body_start..]).to_string();
    let req = Req { method, path, body, authorization, headers };
    let idx = calls.fetch_add(1, Ordering::SeqCst);
    requests.lock().unwrap().push(req.clone());
    let (status, resp_body, ctype) = handler(&req, idx);
    let reason = match status { 200 => "OK", 404 => "Not Found", _ => "Error" };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        resp_body.len(), resp_body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// สร้างเซิร์ฟเวอร์ OpenAI-compatible แบบสคริปต์: แต่ละคำขอ chat ตอบตามคิว SSE ที่ให้
pub fn start_scripted_openai(scripts: Vec<String>) -> FakeServer {
    let queue: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(scripts.into_iter().collect()));
    FakeServer::start(move |req, _idx| {
        if req.path.contains("chat/completions") {
            let body = queue.lock().unwrap().pop_front()
                .unwrap_or_else(|| sse_openai_text("จบแล้ว (script exhausted)"));
            (200, body, "text/event-stream".to_string())
        } else if req.path.ends_with("/models") {
            (200, json!({"data": [{"id": "fake-model-1"}, {"id": "fake-model-2"}]}).to_string(), "application/json".to_string())
        } else {
            (404, "{}".into(), "application/json".to_string())
        }
    })
}

pub fn sse_openai_text(text: &str) -> String {
    let chunk = json!({"choices": [{"delta": {"content": text}}]});
    format!("data: {chunk}\n\ndata: [DONE]\n\n")
}

pub fn sse_openai_tool(name: &str, args_json: &str) -> String {
    let mut mid = args_json.len() / 2;
    while mid > 0 && !args_json.is_char_boundary(mid) {
        mid -= 1;
    }
    let (a, b) = args_json.split_at(mid);
    let c1 = json!({"choices": [{"delta": {"content": "", "tool_calls": [
        {"index": 0, "id": "call_1", "type": "function", "function": {"name": name, "arguments": a}}
    ]}}]});
    let c2 = json!({"choices": [{"delta": {"tool_calls": [
        {"index": 0, "function": {"arguments": b}}
    ]}}]});
    format!("data: {c1}\n\ndata: {c2}\n\ndata: [DONE]\n\n")
}

pub fn tool_script(name: &str, args: Value) -> String {
    sse_openai_tool(name, &args.to_string())
}

pub fn write_config(home: &std::path::Path, config: Value) {
    std::fs::create_dir_all(home).unwrap();
    std::fs::write(home.join("config.json"), serde_json::to_string_pretty(&config).unwrap()).unwrap();
    std::fs::write(home.join("secrets.json"), "{}").unwrap();
}

pub fn default_test_config(base_url: &str, extra_providers: Vec<Value>, extra: Value) -> Value {
    let mut providers = vec![
        json!({"name": "testopenai", "type": "openai", "base_url": format!("{base_url}/v1"), "api_key_env": "TEST_OPENAI_KEY", "supports_effort": true}),
        json!({"name": "ollama", "type": "ollama", "base_url": "http://127.0.0.1:9", "supports_effort": false}),
    ];
    providers.extend(extra_providers);
    let mut cfg = json!({
        "default_provider": "testopenai",
        "default_mode": "vibe",
        "default_effort": "medium",
        "max_steps": 40,
        "max_subagents": 2,
        "providers": providers,
    });
    if let Some(o) = extra.as_object() {
        for (k, v) in o {
            cfg[k] = v.clone();
        }
    }
    cfg
}

pub fn run_bin(home: &std::path::Path, cwd: &std::path::Path, args: &[&str], stdin_data: &str, envs: &[(&str, &str)]) -> std::process::Output {
    let bin = env!("CARGO_BIN_EXE_xenoarg");
    let mut cmd = std::process::Command::new(bin);
    cmd.args(args)
        .current_dir(cwd)
        .env("XENOARG_HOME", home)
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("spawn xenoarg");
    if let Some(mut si) = child.stdin.take() {
        use std::io::Write;
        let _ = si.write_all(stdin_data.as_bytes());
    }
    let out = child.wait_with_output().expect("wait xenoarg");
    out
}

pub fn tmpdir(tag: &str) -> std::path::PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("xenoarg-e2e-{}-{tag}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
