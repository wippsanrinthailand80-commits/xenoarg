# Xenoarg — PROGRESS

- [x] 1. แกน agent: config/secrets (0600, redact), providers (Ollama/OpenAI/Anthropic/Google/custom, streaming + tool-calling แปลงรูปแบบอัตโนมัติ), agent loop (max_steps, cancel), CLI, serve JSON-RPC
- [x] 2. Tools: ไฟล์/ค้นหา/เทอร์มินัล/Git/ตรวจโค้ด/เว็บ/จัดการงาน/แพ็กเกจ/Termux:API — โหลดตามโหมด ไม่ส่งทั้งหมดพร้อมกัน
- [x] 3. โหมด Plan/Vibe/AI build engineer + ความปลอดภัย (confirm: ลบ/push/อัปโหลด/ติดตั้ง/คำสั่งอันตราย/เสียเงิน, max_steps) + subagent (จำกัดพร้อมกันเริ่มต้น 2, ใช้สิทธิ์ตามโหมดพ่อ, ซ้อนได้ไม่เกิน 2 ชั้น)
- [x] 4. งาน AI: dataset_search(HF API)/dataset_clean/tokenize/train(char n-gram ในตัว + script เบื้องหลัง)/monitor_training/evaluate(perplexity จริง)/checkpoint/quantize/export_gguf(ตรวจหัวไฟล์ GGUF)/upload_hf/remote_gpu(ssh) + MCP client (JSON-RPC stdio จริง) /skills (SKILL.md)
- [x] 5. UI TypeScript: ปุ่มลัดครบ (Tab/Home/End/Esc//ALT+J/M/X/F), status bar ตลอด (โหมด/provider/โมเดล/effort), popup เลือก provider/model/effort (แจ้งบนจอถ้า effort ไม่รองรับ), คำเตือนโมเดลปิดพร้อมปุ่ม ok understood มุมขวาล่าง + คลิกเมาส์ได้, /help เลื่อนดูได้บนจอเตี้ย
- [x] 6. README + install.sh + ทดสอบรวม (cargo test + npm test + pty smoke test + ทดสอบติดตั้งจริงลงโฟลเดอร์ prefix จำลองและเปิดโปรแกรมจากตัวที่ติดตั้งผ่าน)

ผลทดสอบล่าสุด: `cargo test` ผ่าน 39/39 (unit 21, provider_e2e 9, tools_e2e 9),
`npm --prefix ui test` ผ่าน 46/46, PTY smoke test ผ่าน 7/7 จุดบนจอแคบ 40x22 ทั้งสอง UI
(`python3 tests/pty_smoke.py <binary> ui/dist/ui.js` และโหมด proot ด้วย `XENOARG_UI_MODE=proot`)

ส่วนเสริม UI ฝั่ง proot: เพิ่ม `ui-proot/` (OpenTUI + SolidJS ผ่าน Bun) ใช้โลจิกหน้าจอและโปรโตคอลแกน Rust ชุดเดียวกับ UI ตัวเบา เปิดอัตโนมัติเมื่ออยู่ใน proot และมี Bun ตกกลับ UI ตัวเบาเมื่อเข้าเงื่อนไขไม่ได้ (`XENOARG_UI_MODE=simple|proot|repl` บังคับได้)
เทสต์จับบั๊กจริงและแก้แล้วระหว่างทาง: โหมด Plan เกือบยอม `cargo build`, `git_log` ใช้ flag ผิด,
ตัวรันเทสต์ Python ไม่ถอยไป unittest เมื่อไม่มี pytest และไม่พบเทสต์ในโฟลเดอร์ tests/,
ตัวแกะผลค้นเว็บเรียงลำดับแท็ก HTML ผิด, ข้อความหล่นกลางไบต์อักษรไทยในเทสต์ helper

หมายเหตุสิ่งที่เครื่องนี้ทดสอบแทนไม่ได้ (ผู้ใช้ทดสอบเองตาม README):
- มือถือ Android จริง (Termux/proot จริง) — เครื่องนี้เป็น Debian proot บน Termux จำลองสภาพแวดล้อมบางส่วน (ใช้ termux-bridge)
- GPU จริงสำหรับเทรนหนัก — ใช้ `remote_gpu` ผ่าน ssh ไปเครื่องผู้ใช้ หรือสคริปต์เทรนที่ผู้ใช้กำหนด
- API key จริงของ OpenAI/Anthropic/Google และบัญชี Hugging Face จริง (เทสต์ใช้เซิร์ฟเวอร์จำลองในเครื่อง + header ตรวจ key ไม่รั่ว)
- การอัปโหลดขึ้น HF จริง (เทสต์ตรวจเฉพาะจุดที่ต้องถามยืนยันก่อนอัปโหลด)
