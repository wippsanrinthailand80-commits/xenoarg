# Xenoarg — SPEC

Coding agent แบบ TUI สำหรับมือถือ (Android/Termux และ proot) ชื่อ **Xenoarg**
คำสั่งเปิดโปรแกรม: `xenoarg`

> การตัดสินใจเรื่องเทคโนโลยี: สเปกเดิมกำหนด Python แต่ผู้ใช้สั่งเปลี่ยนเป็น
> **Rust (แกนโปรแกรม) + TypeScript (UI)** เหตุผล: Rust ได้ไบนารีไฟล์เดียว
> เร็วและกินทรัพยากรน้อยบนมือถือ, TypeScript/Node มีใน Termux และเหมาะกับงาน UI
> UI (TypeScript/Node, ไร้ runtime dependency) คุยกับแกน Rust ผ่าน JSON-RPC
> ทาง stdio (โหมด `xenoarg serve`) ถ้าไม่มี Node UI จะตกไปใช้ REPL สำรองในตัว Rust

## 1. แพลตฟอร์ม
- Android ผ่าน Termux (ไม่ root) และ proot (Debian/Ubuntu) ต้องรันได้
- จอแคบแนวตั้งใช้งานได้ (UI ปรับตามความกว้าง, ไม่บังคับคอลัมน์กว้าง)
- ไม่มี cloud ของตัวเอง: ประวัติแชต/การตั้งค่า/ความจำ เก็บในเครื่องที่
  `$XENOARG_HOME` หรือ `~/.xenoarg/` เท่านั้น

## 2. โมเดลและผู้ให้บริการ
- Ollama (ในเครื่องและเครื่องอื่นในเครือข่าย): `/api/tags`, `/api/chat` (streaming)
- OpenAI-compatible: `/v1/models`, `/v1/chat/completions` (streaming SSE, tool_calls)
- Anthropic: `/v1/models`, `/v1/messages` (streaming SSE, tool_use)
- Google: `/v1beta/models`, `:generateContent`/`streamGenerateContent` (functionCall)
- เพิ่ม endpoint เองได้: เพิ่ม provider ชนิด `custom` (OpenAI-compatible) ใน config
- API key: เก็บใน `secrets.json` (chmod 0600 บน Unix) หรือ env var
  (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY`/`GEMINI_API_KEY`, `HF_TOKEN`)
  ห้ามแสดงบนจอ/log/git — มีฟังก์ชัน redact ค่าทุกครั้งก่อนพิมพ์

## 3. UI (TypeScript, `ui/`)
สไตล์คล้าย terminal agent ทั่วไปแต่เป็นของ Xenoarg เอง ธีมมืดเป็นค่าเริ่มต้น
สีประจำโหมด: Plan = ฟ้า, Vibe coding = เขียว, AI build engineer = ม่วง/ส้ม
แถบสถานะแสดงตลอด: โหมด, provider, โมเดล, effort

ปุ่มลัด:
- `Tab` สลับโหมด Plan → Vibe coding → AI build engineer (Shift+Tab ย้อนกลับ)
- `Home` ไปบนสุดของแชต, `End` ไปบรรทัดล่าสุดและเลื่อนตาม AI (follow)
- `Esc` หยุด AI (หรือปิด popup)
- `/` เมนูคำสั่ง: `/model` `/provider` `/effort` `/lang` `/new` `/help` `/mode` `/tools` `/doctor` `/clear` `/quit`
- `ALT+J` เลือก provider, `ALT+M` เลือกโมเดล, `ALT+X` ปรับ effort
  (ถ้าโมเดลไม่รองรับ แจ้งบนจอ), `ALT+F` ส่งข้อความในช่องพิมพ์ให้ subagent
  (ถ้าช่องว่าง ถามก่อนว่าจะให้ทำอะไร)

คำเตือนโมเดลปิด: เมื่ออยู่โหมด AI build engineer และใช้โมเดลปิด — ทั้งตอนเข้าโหมด
และตอนเปลี่ยนโมเดล — แสดง popup ข้อความ:
"คุณกำลังใช้โมเดลปิด บริษัทส่วนใหญ่ห้ามนำคำตอบไปเทรนโมเดลแข่ง บัญชีอาจถูกลงโทษ
การกดรับทราบไม่ใช่การได้รับอนุญาต โปรดอ่านเงื่อนไขของผู้ให้บริการ"
พร้อมปุ่ม `ok understood` มุมขวาล่าง (กด Enter หรือคลิกเมาส์เพื่อปิด)

## 4. โหมด
- **Plan**: อ่าน/ค้นหา/วางแผนเท่านั้น ห้ามแก้ไฟล์หรือรันคำสั่งที่เปลี่ยนแปลงระบบ
  (bash อนุญาตเฉพาะคำสั่งอ่านอย่างเดียว เช่น ls/cat/git status)
- **Vibe coding**: เขียน แก้ ทดสอบ โค้ดได้เต็มที่ตามกฎความปลอดภัย
- **AI build engineer**: สร้าง AI ให้ผู้ใช้ ตั้งแต่เตรียมข้อมูล เทรน ประเมินผล
  ย่อขนาด ถึงส่งออก เน้นโมเดลเปิด งานเทรนหนักรันบน GPU ภายนอก มือถือใช้สั่ง/ติดตาม

## 5. Tools (โหลดตามโหมดและเท่าที่จำเป็น ไม่ส่งทั้งหมดพร้อมกัน)
- ไฟล์: `read write edit patch move delete list tree`
- ค้นหา: `grep glob find_symbol find_references`
- เทอร์มินัล: `bash run_background read_logs kill_process`
- Git: `git_status git_diff git_commit git_log git_branch git_undo git_push`
- ตรวจโค้ด: `test lint format typecheck build`
- เว็บ: `web_search web_fetch read_docs`
- จัดการงาน: `todo ask_user memory subagent`
- แพ็กเกจ: `install_package check_versions`
- Termux:API: `notify clipboard battery vibrate`
- AI: `dataset_search dataset_clean tokenize train monitor_training evaluate checkpoint quantize export_gguf upload_hf remote_gpu`
- ขยาย: `mcp skills`

## 6. ความปลอดภัย
- ถามก่อนทุกครั้ง: ลบไฟล์, `git push`, อัปโหลด (`upload_hf`), ติดตั้งแพ็กเกจ,
  คำสั่งอันตรายใน bash (เช่น `rm -rf`, `sudo`, `curl | sh`), งานที่เสียเงิน (`remote_gpu`, เทรน)
- จำกัดจำนวนรอบของ agent (`max_steps` ใน config, ค่าเริ่มต้น 25)
- subagent รันพร้อมกันไม่เกินค่าเริ่มต้น 2 ตัว (ตั้งค่า `max_subagents` ได้)
  และใช้สิทธิ์ตามโหมดปัจจุบัน

## 7. วิธีทำงานและเทสต์
ทำทีละส่วน: แกน agent → tools → UI → โหมด → subagent → งาน AI
ทุกส่วนมีเทสต์รันจริง (Rust `cargo test`, TypeScript `npm test`, HTTP server จำลองในเครื่อง
=MCP server ตัวเล็กที่เขียนขึ้นเองสำหรับเทสต์) แล้วอัปเดต PROGRESS.md และ commit
สิ่งที่ทำ/ทดสอบไม่ได้ในเครื่องนี้ (เช่น เครื่อง Android จริง, GPU จริง,บัญชี HF จริง)
จะเขียนวิธีให้ผู้ใช้ทดสอบเองไว้ใน README/PROGRESS

โครงสร้าง repo:
```
Cargo.toml          แกน Rust
src/                config, provider, agent, tools, ai, ext(mcp/skills), serve, cli
ui/                 TypeScript TUI (Node, ศูนย์ runtime dependency, ใช้ tsc ตอน build)
install.sh          ติดตั้งบน Termux/proot
README.md SPEC.md PROGRESS.md
```
