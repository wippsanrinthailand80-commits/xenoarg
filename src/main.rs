mod agent;
mod ai;
mod aix;
mod cli;
mod config;
mod ext;
mod permissions;
mod provider;
mod serve;
mod store;
mod tools;

use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs_pub() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        None => launch_ui_or_repl(),
        Some("--version") | Some("-V") | Some("version") => {
            println!("xenoarg {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("--help") | Some("-h") | Some("help") => {
            println!("{}", cli::usage());
            0
        }
        Some("serve") => serve::run(),
        Some("chat") => cli::run_chat_cli(&args[1..]),
        Some("repl") => cli::run_repl(),
        Some("doctor") => cli::run_doctor(args.iter().any(|a| a == "--ping")),
        Some("tools") => {
            let mode = args.iter().position(|a| a == "--mode")
                .and_then(|i| args.get(i + 1)).map(|s| s.as_str());
            cli::run_tools(mode)
        }
        Some("providers") => cli::run_providers(),
        Some("models") => cli::run_models(args.get(1).map(|s| s.as_str())),
        Some(other) => {
            eprintln!("ไม่รู้จักคำสั่ง `{other}`\n\n{}", cli::usage());
            2
        }
    }
}

fn ui_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("XENOARG_UI") {
        if !v.is_empty() {
            list.push(PathBuf::from(v));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            list.push(dir.join("..").join("lib").join("xenoarg").join("ui").join("dist").join("ui.js"));
            list.push(dir.join("ui").join("dist").join("ui.js"));
            list.push(dir.join("..").join("ui").join("dist").join("ui.js"));
            list.push(dir.join("..").join("..").join("ui").join("dist").join("ui.js"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        list.push(cwd.join("ui").join("dist").join("ui.js"));
    }
    if let Ok(home) = std::env::var("HOME") {
        list.push(PathBuf::from(home).join(".local").join("lib").join("xenoarg").join("ui").join("dist").join("ui.js"));
    }
    if let Ok(prefix) = std::env::var("PREFIX") {
        list.push(PathBuf::from(prefix).join("lib").join("xenoarg").join("ui").join("dist").join("ui.js"));
    }
    list
}

/// ลำดับการหา Node: ตัวที่ตั้งเอง > Node ของ Termux (ใช้ได้ทั้งใน Termux และใน proot
/// เพราะ prefix ของ Termux ถูก bind-mount เข้ามาใน proot) > node ใน PATH > ที่ตั้งมาตรฐาน
/// เดิมถ้าเปิดจาก proot จะหา node ไม่เจอแล้วตกไป REPL ทำให้ UI แยกเป็นสองแบบระหว่าง Termux/proot
fn node_candidates() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    if let Ok(v) = std::env::var("XENOARG_NODE") {
        if !v.trim().is_empty() {
            push(v);
        }
    }
    push("/data/data/com.termux/files/usr/bin/node".to_string());
    push("node".to_string());
    push("/usr/bin/node".to_string());
    push("/usr/local/bin/node".to_string());
    out.retain(|c| !c.contains('/') || PathBuf::from(c).exists());
    out
}

/// อยู่ใน proot หรือไม่: เช็ก /etc/debian_version (มีเฉพาะ rootfs Debian ใน proot
/// ส่วน Termux โดยตรงไม่มีไฟล์นี้) — ใช้เลือกว่าจะเปิด UI ตัวเต็มฝั่ง proot ไหม
fn is_proot_env() -> bool {
    PathBuf::from("/etc/debian_version").exists()
}

fn ui_proot_candidates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    if let Ok(v) = std::env::var("XENOARG_UI_PROOT") {
        if !v.is_empty() {
            list.push(PathBuf::from(v));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            list.push(dir.join("..").join("lib").join("xenoarg").join("ui-proot").join("src").join("index.tsx"));
            list.push(dir.join("ui-proot").join("src").join("index.tsx"));
            list.push(dir.join("..").join("ui-proot").join("src").join("index.tsx"));
            list.push(dir.join("..").join("..").join("ui-proot").join("src").join("index.tsx"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        list.push(cwd.join("ui-proot").join("src").join("index.tsx"));
    }
    if let Ok(home) = std::env::var("HOME") {
        list.push(PathBuf::from(home).join(".local").join("lib").join("xenoarg").join("ui-proot").join("src").join("index.tsx"));
    }
    if let Ok(prefix) = std::env::var("PREFIX") {
        list.push(PathBuf::from(prefix).join("lib").join("xenoarg").join("ui-proot").join("src").join("index.tsx"));
    }
    list
}

fn bun_candidates() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    if let Ok(v) = std::env::var("XENOARG_BUN") {
        if !v.trim().is_empty() {
            push(v);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        push(format!("{home}/.bun/bin/bun"));
    }
    push("bun".to_string());
    push("/usr/bin/bun".to_string());
    push("/usr/local/bin/bun".to_string());
    out.retain(|c| !c.contains('/') || PathBuf::from(c).exists());
    out
}

/// รัน UI ตัวหนึ่งด้วย runtime ตัวแรกที่เปิดได้ คืน None ถ้าเปิดไม่ได้เลย (ให้ตกไปตัวถัดไป)
fn try_launch_ui(entry: &std::path::Path, runtimes: &[String]) -> Option<i32> {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("xenoarg"));
    // รัน Bun ในโฟลเดอร์ของ UI เองเพื่อให้เจอ bunfig.toml (ค่า JSX ของ OpenTUI)
    // โดยจำโฟลเดอร์งานเดิมไว้ใน XENOARG_WORKDIR ให้แกนโปรแกรมใช้เป็น cwd
    let ui_root = entry.parent().and_then(|p| p.parent()).map(|p| p.to_path_buf());
    let workdir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for runtime in runtimes {
        let mut cmd = Command::new(runtime);
        cmd.arg(entry)
            .env("XENOARG_CORE_BIN", &exe)
            .env("XENOARG_WORKDIR", &workdir)
            .stdin(std::process::Stdio::inherit())
            .stdout(std::process::Stdio::inherit())
            .stderr(std::process::Stdio::inherit());
        if let Some(root) = &ui_root {
            cmd.current_dir(root);
        }
        let started = std::time::Instant::now();
        match cmd.status() {
            Ok(st) => {
                // เปิดปุ๊บพังทันที (เช่น หา module ไม่เจอ) -> คืน None ให้ตกไป UI ตัวถัดไป
                if !st.success() && started.elapsed() < std::time::Duration::from_secs(2) {
                    continue;
                }
                return Some(st.code().unwrap_or(0));
            }
            Err(_) => continue,
        }
    }
    None
}

fn launch_ui_or_repl() -> i32 {
    let is_tty = {
        // เทียบง่าย ๆ: ถ้า stdin/stdout ไม่ใช่ tty ให้เข้า REPL (อ่านท่อได้)
        use std::io::IsTerminal;
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
    };
    if is_tty {
        let ui_mode = std::env::var("XENOARG_UI_MODE").unwrap_or_default().to_lowercase();
        // ใน proot และมี Bun ให้เปิด UI ตัวเต็ม (OpenTUI) ก่อนเสมอ ตกกลับ UI เบาถ้าเปิดไม่ได้
        if ui_mode != "simple" && ui_mode != "termux" && ui_mode != "repl" {
            let want_proot = ui_mode == "proot" || is_proot_env();
            if want_proot {
                if let Some(entry) = ui_proot_candidates().into_iter().find(|p| p.is_file()) {
                    if let Some(code) = try_launch_ui(&entry, &bun_candidates()) {
                        return code;
                    }
                }
            }
        }
        if ui_mode == "repl" {
            return cli::run_repl();
        }
        let ui = ui_candidates().into_iter().find(|p| p.is_file());
        if let Some(ui_path) = ui {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("xenoarg"));
            let mut last_err = String::new();
            for node in node_candidates() {
                match Command::new(&node).arg(&ui_path)
                    .env("XENOARG_CORE_BIN", &exe)
                    .stdin(std::process::Stdio::inherit())
                    .stdout(std::process::Stdio::inherit())
                    .stderr(std::process::Stdio::inherit())
                    .status()
                {
                    Ok(st) => return st.code().unwrap_or(0),
                    Err(e) => {
                        last_err = format!("{node}: {e}");
                        continue;
                    }
                }
            }
            eprintln!("เปิด UI (node) ไม่สำเร็จ: {last_err} — ใช้ REPL สำรองแทน");
        } else {
            eprintln!("ไม่พบ UI แบบ TypeScript (ui/dist/ui.js) — ใช้ REPL สำรองในตัว Rust แทน (รัน install.sh หรือ npm --prefix ui run build เพื่อสร้าง UI เต็ม)");
        }
    }
    cli::run_repl()
}
