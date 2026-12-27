use crate::tools::{resolve, trunc, Ctx};
use serde_json::Value;
use std::time::Duration;

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .build()
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// แปลง HTML เป็นข้อความอ่านง่าย (ตัด script/style, แท็ก -> ช่องว่าง/บรรทัดใหม่)
pub fn html_to_text(html: &str) -> String {
    let mut t = html.to_string();
    for tag in ["script", "style", "noscript"] {
        let open = format!("<{tag}");
        loop {
            let lower = t.to_lowercase();
            let Some(start) = lower.find(&open) else { break };
            let close = format!("</{tag}>");
            let Some(end_rel) = lower[start..].find(&close) else {
                t.truncate(start);
                break;
            };
            let end = start + end_rel + close.len();
            t.replace_range(start..end, " ");
        }
    }
    let mut out = String::with_capacity(t.len());
    let mut in_tag = false;
    for c in t.chars() {
        match c {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => {
                in_tag = false;
                out.push('\n');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn http_get_text(url: &str) -> Result<String, String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("URL ต้องขึ้นต้น http:// หรือ https://".into());
    }
    let resp = agent().get(url)
        .set("User-Agent", "Xenoarg/1.0 (+terminal coding agent)")
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(c, r) => format!("HTTP {c}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
            ureq::Error::Transport(t) => format!("เชื่อมต่อไม่ได้: {}", t.message().unwrap_or("unknown error")),
        })?;
    resp.into_string().map_err(|e| format!("อ่านเนื้อหาเว็บไม่ได้: {e}"))
}

pub fn web_fetch(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let url = args.get("url").and_then(|v| v.as_str())
        .ok_or("ต้องระบุ url")?.to_string();
    let _ = ctx;
    let raw = http_get_text(&url)?;
    let lower = raw.to_lowercase();
    let body = if lower.contains("<html") || lower.contains("<body") || lower.contains("<!doctype") {
        html_to_text(&raw)
    } else {
        raw
    };
    Ok(trunc(&body, 30000))
}

/// แกะผลค้นหา DuckDuckGo HTML (result__a / result__snippet)
pub fn parse_ddg(html: &str, limit: usize) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut rest = html;
    while out.len() < limit {
        let Some(pos) = rest.find("result__a") else { break };
        let seg = &rest[pos..];
        // โครง DDG: <a ... class="result__a" href="...">หัวข้อ</a> — href อยู่ในแท็กเดียวกันหลัง class
        let Some(tag_end) = seg.find('>') else { break };
        let tag = &seg[..tag_end];
        let href_raw: String = extract_attr(tag, "href").unwrap_or_default();
        let after_tag = &seg[tag_end + 1..];
        let title_end = after_tag.find('<').unwrap_or(after_tag.len());
        let title_html = &after_tag[..title_end];
        // snippet: หา result__snippet ถัดไป
        let snippet = match after_tag.find("result__snippet") {
            Some(sp) => {
                let sseg = &after_tag[sp..];
                match sseg.find('>') {
                    Some(gt) => {
                        let tail = &sseg[gt + 1..];
                        let end = tail.find('<').unwrap_or(tail.len());
                        html_to_text(&tail[..end]).lines().next().unwrap_or("").to_string()
                    }
                    None => String::new(),
                }
            }
            None => String::new(),
        };
        let link = if let Some(uddg) = href_raw.split("uddg=").nth(1) {
            let encoded = uddg.split('&').next().unwrap_or(uddg);
            percent_decode(encoded)
        } else if href_raw.starts_with("//") {
            format!("https:{href_raw}")
        } else {
            href_raw.clone()
        };
        let title: String = html_to_text(&format!("<p>{}</p>", title_html.trim()));
        if !title.is_empty() && !href_raw.is_empty() {
            out.push((title, link, snippet));
        }
        rest = &seg[9..];
    }
    out
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let idx = tag.find(attr)?;
    let rest = &tag[idx + attr.len()..];
    let rest = rest.trim_start().strip_prefix('=')?;
    let rest = rest.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &rest[1..];
    let end = inner.find(quote)?;
    Some(inner[..end].to_string())
}

pub fn web_search(ctx: &Ctx, args: &Value) -> Result<String, String> {
    let query = args.get("query").and_then(|v| v.as_str())
        .ok_or("ต้องระบุ query")?.to_string();
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(5).clamp(1, 10) as usize;
    let template = ctx.cfg.setting_str("web_search_url", "https://html.duckduckgo.com/html/?q={query}");
    let url = template.replace("{query}", &percent_encode(&query));
    let html = http_get_text(&url)?;
    let results = parse_ddg(&html, limit);
    if results.is_empty() {
        return Err("ค้นเว็บแล้วไม่พบผลลัพธ์ที่อ่านได้ (เครื่องมือค้นหาอาจบล็อกการดึงข้อมูลอัตโนมัติ หรือเครือข่ายมีปัญหา) ลอง web_fetch เว็บไซต์โดยตรง".into());
    }
    let mut out = format!("ผลค้นหา `{query}`:\n");
    for (i, (t, l, s)) in results.iter().enumerate() {
        out.push_str(&format!("{}. {}\n   {}\n   {}\n", i + 1, t, l, if s.is_empty() { String::new() } else { format!("สรุป: {s}") }));
    }
    Ok(out)
}

pub fn resolve_path(ctx: &Ctx, p: &str) -> std::path::PathBuf {
    resolve(ctx, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_roundtrip() {
        assert_eq!(percent_decode(&percent_encode("a b&c=ด")), "a b&c=ด");
    }

    #[test]
    fn html_strip() {
        let html = "<html><head><style>x{}</style><script>evil()</script></head><body><h1>สวัสดี</h1><p>โลก &amp; ใบนี้</p></body></html>";
        let t = html_to_text(html);
        assert!(t.contains("สวัสดี"), "{t}");
        assert!(t.contains("โลก & ใบนี้"), "{t}");
        assert!(!t.contains("evil"), "{t}");
    }

    #[test]
    fn parse_ddg_sample() {
        let html = r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa%3Fx%3D1&amp;rut=zz">หัวข้อทดสอบ</a><a class="result__snippet">สรุปสั้น ๆ</a></div>"#;
        let r = parse_ddg(html, 5);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, "หัวข้อทดสอบ");
        assert_eq!(r[0].1, "https://example.com/a?x=1", "{:?}", r);
    }
}
