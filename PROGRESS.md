# Xenoarg — PROGRESS

- [ ] 1. แกน agent: config/secrets, providers (Ollama/OpenAI/Anthropic/Google/custom), agent loop, CLI, serve JSON-RPC
- [ ] 2. Tools: ไฟล์/ค้นหา/เทอร์มินัล/Git/ตรวจโค้ด/เว็บ/จัดการงาน/แพ็กเกจ/Termux:API
- [ ] 3. โหมด Plan/Vibe/AI build engineer + ความปลอดภัย (confirm, max_steps) + subagent
- [ ] 4. งาน AI: dataset/tokenize/train/evaluate/checkpoint/quantize/export_gguf/upload_hf/remote_gpu + MCP/skills
- [ ] 5. UI TypeScript: ปุ่มลัดครบ, status bar, popup เลือก provider/model/effort, คำเตือนโมเดลปิด
- [ ] 6. README + install.sh + ทดสอบรวม (cargo test + npm test + pty smoke test)

หมายเหตุสิ่งที่เครื่องนี้ทดสอบแทนไม่ได้ (ผู้ใช้ทดสอบเองตาม README):
- มือถือ Android จริง (Termux/proot จริง) — เครื่องนี้เป็น Linux x86_64/arm จำลองสภาพแวดล้อม Termux บางส่วน
- GPU จริงสำหรับเทรนหนัก — ใช้ `remote_gpu` ผ่าน ssh ไปเครื่องผู้ใช้ หรือสคริปต์เทรนที่ผู้ใช้กำหนด
- API key จริงของ OpenAI/Anthropic/Google และบัญชี Hugging Face จริง
