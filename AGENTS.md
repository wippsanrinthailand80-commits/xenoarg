# Xenoarg — AGENTS.md (สำหรับ AI agent / ผู้พัฒนาท่านต่อไป)

เอกสารนี้คือจุดเริ่มอ่านที่เร็วที่สุดของ repo นี้ อ่านจบไฟล์นี้แล้วลงมือต่อได้เลย
รายละเอียดเชิงลึกอยู่ใน `SPEC.md` (สเปกต้นฉบับ), `PROGRESS.md` (สถานะงาน/ผลทดสอบ) และ `README.md` (คู่มือผู้ใช้)

## โปรแกรมนี้คืออะไร

**Xenoarg** เป็น coding agent แบบ TUI สำหรับมือถือ (Android ผ่าน Termux และ proot) เปิดด้วยคำสั่ง `xenoarg`
- แกนโปรแกรม: **Rust** (ไบนารีเดียว) ที่ `src/`
- หน้าจอมี 2 ตัว ใช้โลจิกหน้าจอและโปรโตคอลชุดเดียวกัน:
  - UI ตัวเบา (Termux ตรง ๆ): TypeScript/Node ล้วน ศูนย์ runtime dependency ที่ `ui/`
  - UI ตัวเต็ม (proot): OpenTUI + SolidJS ผ่าน Bun ที่ `ui-proot/`
- ไม่มี cloud เก็บทุกอย่างในเครื่องที่ `~/.xenoarg/` (หรือ `$XENOARG_HOME`)

## คำสั่งสำคัญ

```bash
# ครั้งแรกบน Termux: eval "$(termux-bridge env)"  (ใน proot ของเครื่องพัฒนา จำเป็นก่อน cargo ทุกครั้ง ไม่งั้น linker ผิดชุด)
cargo test                                   # Rust: unit + e2e (HTTP server จำลองในเครื่อง ไม่ใช้ key จริง)
npm --prefix ui test                         # เทสต์ UI ตัวเบา (node:test)
cargo build --release && npm --prefix ui run build
python3 tests/pty_smoke.py <binary> ui/dist/ui.js          # ควันเทสต์ UI ตัวเบา
XENOARG_UI_MODE=proot XENOARG_UI_PROOT=$PWD/ui-proot/src/index.tsx \
  python3 tests/pty_smoke.py <binary> /tmp/none.js         # ควันเทสต์ UI ฝั่ง proot
./install.sh                                  # ติดตั้งลง $PREFIX (Termux prefix หรือ /usr/local)
```

## สถาปัตยกรรมใน 30 วินาที

```
ผู้ใช้ ──ปุ่มลัด──▶ UI (ui/ หรือ ui-proot/) ──JSON ต่อบรรทัด (stdio)──▶ xenoarg serve (src/serve.rs)
                                                                     └─▶ agent loop (src/agent.rs)
                                                                          ├─▶ providers (src/provider.rs): ollama/openai/anthropic/google/custom (streaming + tool-calling แปลงรูปแบบอัตโนมัติ)
                                                                          └─▶ tools (src/tools.rs + ai.rs + aix.rs + ext.rs ตามโหมด)
เก็บข้อมูล: ~/.xenoarg/{config.json, secrets.json(0600), sessions/, memory.json, todos.json, bg_logs/, checkpoints/, ui-lang.json}
```

- `src/main.rs` = ตัวเปิดโปรแกรม: เลือกหน้าจอ (ดูหัวข้อ Launcher ด้านล่าง), คำสั่งย่อย `chat/repl/doctor/providers/models/tools/serve`
- `src/serve.rs` = JSON-RPC ให้ UI: methods `ping/state/validate_selection/list_models/tools/new_session/list_sessions/doctor/chat/cancel/shutdown` และอีเวนต์ `token/tool_start/tool_result/step/done/error/confirm_request/ask_request` (confirm/ask รอคำตอบกลับตาม `id` ผ่าน pending map)
- `src/agent.rs` = วงจรแชต (เรียกโมเดล → รันเครื่องมือ → ส่งผลกลับ, `max_steps`, cancel ด้วย AtomicBool, subagent ผ่าน `SubagentGate` จำกัดพร้อมกันเริ่มต้น 2 และซ้อนได้ไม่เกิน 2 ชั้น)
- `src/provider.rs` = โมเดล 5 ค่าย, `supports_effort()`, `is_closed_model()` (รายการใน config ชนะ heuristic จากชื่อ)
- `src/tools.rs` = เครื่องมือทั้งหมด + การกรองตามโหมด (`PLAN_TOOLS`, `AI_ONLY_TOOLS`) + `Ctx` (confirm/ask callback, cancel, session)
- `src/permissions.rs` = โหมด Plan/Vibe/Build, `dangerous_reason()`, `is_readonly_command()` (Plan รันได้เฉพาะคำสั่งอ่านอย่างเดียว — cargo/build ต้องถูกบล็อก)
- `src/config.rs` = โหลด/บันทึก config+secrets, `redact()` ปิดบัง key ทุกครั้งก่อนแสดงผล, `ProviderCfg` Debug ต้องพิมพ์ key เป็น `***` เสมอ
- `src/ai.rs` = งาน AI (dataset/tokenize/train n-gram/evaluate/checkpoint/quantize/export_gguf/upload_hf/remote_gpu), `src/aix.rs` = เว็บ, `src/ext.rs` = MCP client (JSON-RPC stdio) + skills (SKILL.md)
- `ui/src/appLogic.ts` = สมองหน้าจอที่**ใช้ร่วมสอง UI** (state, ปุ่มลัด, picker, slash, confirm/ask, streaming) — แก้พฤติกรรมหน้าจอที่นี่ที่เดียว ไม่เขียนซ้ำใน ui-proot
- `ui/src/render.ts` = ตัววาดของ UI ตัวเบา (วาดทั้งเฟรมใหม่ทุกครั้ง), `ui-proot/src/App.tsx` = ตัววาดของ UI ตัวเต็ม

## Launcher: เลือกหน้าจออย่างไร (src/main.rs)

1. ถ้า stdin/stdout ไม่ใช่ TTY → เข้า REPL สำรอง (`src/cli.rs`)
2. ถ้าอยู่ใน proot (`/etc/debian_version` มีอยู่) หรือ `XENOARG_UI_MODE=proot` และหา Bun + `ui-proot/src/index.tsx` เจอ → เปิด UI ตัวเต็มก่อน
3. ไม่งั้นเปิด UI ตัวเบา (`ui/dist/ui.js` ผ่าน Node — หา Node ของ Termux ที่ `/data/data/com.termux/files/usr/bin/node` ก่อนเสมอ จะได้เปิดจาก proot ได้โดย PATH ไม่มี node)
4. UI ตัวเต็มเปิดแล้วพังทันที (<2 วินาที) → ตกกลับ UI ตัวเบาให้อัตโนมัติ, เปิดไม่เจอทั้งคู่ → REPL

env ที่เกี่ยวข้อง: `XENOARG_UI_MODE=proot|simple|repl`, `XENOARG_UI`, `XENOARG_UI_PROOT`, `XENOARG_NODE`, `XENOARG_BUN`, `XENOARG_CORE_BIN`, `XENOARG_WORKDIR` (โฟลเดอร์งานเดิมที่ผู้ใช้เปิดโปรแกรมจาก — launcher ตั้งให้ UI ฝั่ง proot เพราะ Bun ต้องรันในโฟลเดอร์ ui-proot เพื่อเจอ `bunfig.toml`/ค่า JSX ของ OpenTUI)

## ข้อควรระวังที่เจอจริง (อ่านก่อนแก้กรอบ/UI ฝั่ง proot)

- **ห้ามใช้ `<For>` ใน ui-proot**: accessor ของ `<For>` ไม่เคยถูก evaluate ในชุด JSX/Bun นี้ (พิสูจน์ด้วย log — รายการ provider/ข้อความแชต/เมนู slash ไม่โผล่เลย) ให้ใช้ `{() => read(); return arr.map(...)}` แทนทุกจุด
- **คอมโพเนนต์ OpenTUI ถูกสร้างครั้งเดียวตอนเปิดโปรแกรม**: เนื้อหาไดนามิกทุกอย่างต้องอยู่ใน accessor ที่อ่าน `tick` signal (`read()` ใน App.tsx) ห้ามแตกกิ่งตาม state ตรง ๆ ในตัวคอมโพเนนต์ (เช่น `DialogView` ต้อง mount ตลอดแล้วสลับเนื้อหาใน accessor ของมันเอง)
- กรอบ dialog ใช้ขนาดจอเป็น**ตัวเลข** (`width={termW()}`) ห้ามใช้ `"100%"` (สูง 0 ไม่ถูกวาด)
- UI ตัวเบา: ทุกบรรทัดต้องสั้นกว่าจออย่างน้อย 1 ช่อง (render.ts หัก `width - 1`) ไม่งั้นบรรทัดกว้างพอดีขอบจะทำให้เทอร์มินัล wrap+เลื่อนจอทุกเฟรม เห็นเป็นเส้น `─────` วิ่งซ้ำ
- `install.sh` ต้องก๊อป **ทั้ง** `ui/dist` และ `ui/src` (UI ฝั่ง proot import จาก `../../ui/src/...`) ไปไว้ข้าง `ui-proot/` ใน `$PREFIX/lib/xenoarg/` — layout ตอนติดตั้งต้องเหมือน repo ไม่งั้นเปิดจากตัวติดตั้งจะฟ้อง `Cannot find module '../../ui/src/appLogic'`
- ถ้า UI ตัวเต็มเปิดไม่ได้ เทสต์ PTY จะ**ผ่านหลอก ๆ** เพราะตกกลับ UI ตัวเบาที่หน้าตาคล้ายกัน — เวลาตรวจสอบฝั่ง proot ให้ยืนยันว่าเป็น OpenTUI จริง (เช่น มีลำดับ `]22;default` ในผลลัพธ์ดิบ) ไม่ใช่ดูแค่ข้อความบนจอ

## กฎเหล็กด้านความปลอดภัย (ห้ามละเมิด)

- API key อยู่ใน `secrets.json` (chmod 0600) หรือ env var เท่านั้น **ห้าม**เขียน key ลง `config.json`/repo/log/หน้าจอ (`AppConfig::save()` ถอด `api_key` ออกจาก config ก่อนบันทึกเสมอ)
- ถามผู้ใช้ก่อนเสมอ: ลบไฟล์, push, อัปโหลด HF, ติดตั้งแพ็กเกจ, คำสั่งอันตรายใน bash, งานเสียเงิน (`remote_gpu`/เริ่มเทรน) — กลไกผ่าน confirm callback ใน `serve.rs`/`cli.rs`
- โหมด Plan ห้ามแก้ไฟล์/รันคำสั่งเปลี่ยนระบบทั้งกับโมเดลหลักและ subagent
- คำเตือนโมเดลปิด (โหมด AI build engineer + โมเดลปิด ทั้งตอนเข้าโหมดและเปลี่ยนโมเดล) ข้อความไทยต้องตรงสเปกใน `agent::CLOSED_WARNING` / `ui/src/warning.ts` และปุ่มคือ `ok understood` มุมขวาล่าง

## ฟีเจอร์หน้าจอที่ต้องรักษาไว้

ปุ่มลัด: `Tab`/`Shift+Tab` สลับโหมด, `Home`/`End`+follow, `Esc` หยุด, `/` เมนูคำสั่ง, `ALT+J` provider, `ALT+M` โมเดล, `ALT+X` effort (ไม่รองรับต้องแจ้งบนจอ), `ALT+F` ส่งงาน subagent (ว่างให้ถามก่อน), `ALT+A`/`/subagents` เปิดกรอบตรวจ subagent (active/max + รายการ session ย่อยจาก serve method `subagents`, `R` รีเฟรช), `/lang` สลับ ไทย⇄English (จำค่าใน `ui-lang.json` และส่ง `lang` ให้แกนเพื่อให้โมเดลตอบตามภาษา) แถบสถานะล่าง (โหมด/provider/โมเดล/effort) แสดงตลอดทั้งสอง UI

## สิ่งที่ยังต้องทดสอบบนเครื่องจริง

เทสต์อัตโนมัติใช้เซิร์ฟเวอร์จำลองในเครื่อง (ไม่ใช้ key/GPU จริง): `cargo test` (providers/tools/โหมด/AI/MCP/subagent), `npm --prefix ui test` (ปุ่มลัด/scroll/คำเตือน/จอแคบ), `tests/pty_smoke.py` (เปิดโปรแกรมจริงกดปุ่มจริงทั้งสอง UI)
สิ่งที่ยังต้องทดสอบบนเครื่องจริง: มือถือ+Termux/proot จริง, Ollama/API ด้วย key จริง, GPU ระยะไกล, อัปโหลด HF บัญชีจริง, Termux:API บนมือถือจริง — โมเดลเทรนในตัวเป็น char n-gram ตัวจิ๋วสำหรับสาธิตไปป์ไลน์เท่านั้น

## Git

branch `master`, remote `origin` = repo GitHub ของผู้ใช้ (ดู `git remote -v`) ประวัติเดิมถูกเขียนชื่อผู้แต่งใหม่เป็นชื่อ GitHub ของผู้ใช้แล้ว — commit ใหม่ให้ใช้ชื่อนั้นต่อ (อย่าใช้ชื่อตัวอย่างอื่น) และห้าม commit ไฟล์ลับ (`secrets.json`, token) ลง repo เด็ดขาด
