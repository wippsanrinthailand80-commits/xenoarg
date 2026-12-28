# Xenoarg

**Xenoarg** คือ coding agent แบบ TUI (ใช้ในเทอร์มินัล) สำหรับมือถือ รันบน Android ผ่าน Termux และ proot โดยไม่ต้อง root เปิดโปรแกรมด้วยคำสั่งเดียว:

```bash
xenoarg
```

แกนโปรแกรมเขียนด้วย **Rust** (ไฟล์ไบนารีไฟล์เดียว เร็วและกินทรัพยากรน้อย) ส่วนหน้าจอมี 2 ตัวใช้โลจิกและโปรโตคอลชุดเดียวกัน: UI ตัวเบาเป็น **TypeScript** บน Node.js (สำหรับ Termux ตรง ๆ) และ UI ตัวเต็มเป็น OpenTUI + SolidJS ผ่าน Bun (สำหรับ proot เปิดอัตโนมัติเมื่อมี Bun) ทั้งคู่ไม่มี cloud ของตัวเอง — ประวัติแชต การตั้งค่า และ API key เก็บไว้ในเครื่องของคุณที่ `~/.xenoarg/` เท่านั้น

> หมายเหตุการออกแบบ: โปรแกรมหลักเป็น Rust ต่อกับ UI ผ่าน JSON-RPC ทาง stdio ถ้าเปิด UI ไม่ได้เลย (ไม่มีทั้ง Node/Bun หรือหาไฟล์ UI ไม่เจอ) โปรแกรมจะตกไปใช้ REPL สำรองในตัว Rust ให้อัตโนมัติและบอกเหตุผลบนจอ

## ติดตั้งแบบบรรทัดเดียว (one-line)

Termux:

```bash
pkg install -y git rust nodejs && curl -fsSL https://raw.githubusercontent.com/wippsanrinthailand80-commits/xenoarg/master/install.sh | bash
```

proot (Debian/Ubuntu):

```bash
apt install -y git cargo nodejs npm build-essential && curl -fsSL https://raw.githubusercontent.com/wippsanrinthailand80-commits/xenoarg/master/install.sh | bash
```

คำสั่งนี้จะดาวน์โหลด repo และติดตั้งให้อัตโนมัติ จากนั้นเปิดโปรแกรมด้วย `xenoarg` (วิธีติดตั้งแบบละเอียดอยู่ด้านล่าง) ฝั่ง proot ถ้าต้องการหน้าจอตัวเต็มให้ติดตั้ง Bun เพิ่มด้วย `curl -fsSL https://bun.sh/install | bash` แล้วรันคำสั่งติดตั้งซ้ำอีกครั้ง

## ติดตั้งบน Termux

```bash
pkg update -y
pkg install -y rust nodejs git
git clone https://github.com/wippsanrinthailand80-commits/xenoarg
cd xenoarg
./install.sh
xenoarg
```

## ติดตั้งบน proot (Debian/Ubuntu)

```bash
# ใน Termux
proot-distro install debian
proot-distro login debian

# ใน proot
apt update
apt install -y cargo nodejs npm git build-essential
git clone https://github.com/wippsanrinthailand80-commits/xenoarg
cd xenoarg
./install.sh
xenoarg
```

`install.sh` จะบิลด์แกนและ UI ทั้งสองตัว แล้วติดตั้งคำสั่ง `xenoarg` ลงใน `$PREFIX/bin` ให้ (Termux: `/data/data/com.termux/files/usr/bin`, proot: `/usr/local/bin`) พร้อมไฟล์ UI ไว้ที่ `$PREFIX/lib/xenoarg/` (layout เดียวกับ repo: `ui/dist`+`ui/src` คู่กับ `ui-proot/`) และถ้าติดตั้งลง Termux prefix ขณะอยู่ใน proot สคริปต์จะลิงก์คำสั่งไว้ที่ `/usr/local/bin/xenoarg` ให้พิมพ์ได้จากทั้งสองฝั่ง ใครที่ PATH ไม่รวมโฟลเดอร์นั้น ให้เพิ่มตามข้อความแนะนำของ Termux/proot ของคุณ

### บิลด์เองสำหรับนักพัฒนา

```bash
cargo build --release
npm --prefix ui install
npm --prefix ui run build
# เฉพาะ UI ฝั่ง proot (ต้องมี Bun ก่อน): ~/.bun/bin/bun install --cwd ui-proot
```

## ตั้งค่าโมเดลและผู้ให้บริการ (providers)

รัน `xenoarg doctor` ครั้งแรก โปรแกรมจะสร้างไฟล์ตั้งค่าที่ `~/.xenoarg/config.json` ให้ มี provider ตัวอย่าง 5 แบบพร้อมใช้:

| ชนิด (`type`) | ตัวอย่างการใช้งาน |
|---|---|
| `ollama` | Ollama ในเครื่อง (`http://localhost:11434`) หรือเครื่องอื่นในเครือข่าย (เปลี่ยน `base_url` เป็น IP ของเครื่องนั้น) |
| `openai` | OpenAI หรือบริการใด ๆ ที่ใช้รูปแบบ OpenAI-compatible |
| `anthropic` | Anthropic (Claude) |
| `google` | Google (Gemini) |
| `custom` | endpoint ของคุณเองที่เข้ากันได้กับ OpenAI API — เพิ่มเองได้โดยคัดลอกบล็อก provider แล้วแก้ `base_url` |

ตัวอย่างบล็อกใน `config.json`:

```json
{
  "default_provider": "ollama",
  "default_mode": "vibe",
  "default_effort": "medium",
  "default_lang": "th",
  "max_steps": 25,
  "max_subagents": 2,
  "providers": [
    {"name": "ollama", "type": "ollama", "base_url": "http://localhost:11434"},
    {"name": "my-server", "type": "custom", "base_url": "http://192.168.1.50:8000/v1", "api_key_env": "CUSTOM_API_KEY"},
    {"name": "openai", "type": "openai", "base_url": "https://api.openai.com/v1", "api_key_env": "OPENAI_API_KEY", "supports_effort": true},
    {"name": "anthropic", "type": "anthropic", "base_url": "https://api.anthropic.com/v1", "api_key_env": "ANTHROPIC_API_KEY", "supports_effort": true},
    {"name": "google", "type": "google", "base_url": "https://generativelanguage.googleapis.com/v1beta", "api_key_env": "GOOGLE_API_KEY", "supports_effort": true}
  ]
}
```

### การเก็บ API key (สำคัญ)

- ใส่ key ในไฟล์ `~/.xenoarg/secrets.json` หรือใน environment variable (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY`/`GEMINI_API_KEY`, ชื่อที่ระบุใน `api_key_env`, `HF_TOKEN` สำหรับ Hugging Face)
- ไฟล์ `secrets.json` ถูกตั้งสิทธิ์ `0600` ให้อัตโนมัติ และโปรแกรม **ไม่เคยแสดง key บนจอ บน log หรือในคำตอบของ doctor** (มีตัวกรองปิดบังทุกครั้ง) รวมถึงไม่บันทึก key ลง `config.json`
- ห้ามนำ `secrets.json` ไป commit ขึ้น git หรือใส่ไว้ในโฟลเดอร์ repo เด็ดขาด

```bash
chmod 600 ~/.xenoarg/secrets.json
xenoarg providers   # ดูว่ามี key หรือยัง (จะแสดงแค่ "มี/ไม่มี" ไม่แสดงตัว key)
xenoarg models      # ทดสอบเชื่อมต่อจริงและดูรายการโมเดล พร้อมป้าย [โมเดลเปิด]/[โมเดลปิด]
```

## หน้าจอใน proot แบบจัดเต็ม (OpenTUI)

ถ้าเปิด Xenoarg จากใน proot และเครื่องมี **Bun** อยู่ โปรแกรมจะเปิด UI ตัวเต็มที่เขียนด้วย OpenTUI + SolidJS ให้อัตโนมัติ (หน้าตาเรียบเนียนแบบ OpenCode: กล่องพิมพ์ขอบมน, แถบด้านข้างบริบท, กรอบคำเตือนลอยกลางจอ) โดยใช้แกน Rust และปุ่มลัดชุดเดียวกันทั้งหมด ส่วนใน Termux ตรง ๆ จะใช้ UI ตัวเบา (TypeScript/Node) เหมือนเดิมเพื่อความเบาและไม่ต้องพึ่ง native binary

ติดตั้ง Bun ใน proot ด้วย `curl -fsSL https://bun.sh/install | bash` แล้วรัน `./install.sh` ใหม่ สคริปต์จะติดตั้ง dependency ของ UI ตัวเต็มให้ (ถ้าไม่มี Bun จะข้ามและใช้ UI ตัวเบาให้แทน ไม่พัง)

บังคับเลือกหน้าจอเองได้ด้วย environment variable `XENOARG_UI_MODE` ค่า `proot` (ตัวเต็ม), `simple` (ตัวเบา) หรือ `repl` (บรรทัดคำสั่งสำรอง)

## ปุ่มลัดทั้งหมดใน UI

แถบสถานะด้านล่างสุดแสดงตลอดเวลา: **โหมด · provider · โมเดล · effort** (สีของแถบเปลี่ยนตามโหมด: Plan = น้ำเงิน, Vibe coding = เขียว, AI build engineer = ม่วง)

| ปุ่มลัด | ทำอะไร |
|---|---|
| `Tab` | สลับโหมด Plan → Vibe coding → AI build engineer |
| `Shift+Tab` | สลับโหมดย้อนกลับ |
| `Home` | ไปบนสุดของแชต |
| `End` | ไปบรรทัดล่าสุด และเลื่อนตาม AI ต่ออัตโนมัติ (follow) |
| `Esc` | หยุด AI ที่กำลังทำงาน (หรือปิดหน้าต่างที่เปิดอยู่) |
| `/` | เมนูคำสั่ง: `/model` `/provider` `/effort` `/lang` `/subagents` `/mode` `/new` `/tools` `/doctor` `/help` `/clear` `/quit` (พิมพ์แล้วเลือกรายการด้วย ↑↓ + Enter) |
| `ALT+J` | เลือก provider |
| `ALT+M` | เลือกโมเดลของ provider นั้น |
| `ALT+X` | ปรับ effort (`low`/`medium`/`high`) — ถ้าโมเดลไม่รองรับ จะแจ้งบนจอและไม่เปลี่ยนค่า |
| `/lang` | สลับภาษาหน้าจอ ไทย ⇄ English (โปรแกรมจำภาษาที่เลือกไว้ให้ และโมเดลจะตอบตามภาษานั้น) |
| `ALT+A` | เปิดกรอบตรวจ subagent: ดูว่ากำลังรันอยู่กี่ตัว (จากจำนวนสูงสุดที่ตั้งไว้) และรายการที่เคยรันในเครื่อง กด `R` เพื่อรีเฟรช, `Esc` ปิด (สั่งผ่าน `/subagents` ในเมนู `/` ได้เช่นกัน) |
| `ALT+F` | ส่งข้อความที่พิมพ์ไว้ให้ subagent ทำ (ถ้าช่องพิมพ์ว่าง จะถามก่อนว่าจะให้ทำอะไร) |
| `↑` `↓` / `PgUp` `PgDn` | เลื่อนแชต / เลื่อนรายการใน popup |
| `Ctrl+C` | หยุดงานที่กำลังทำ หรือออกจากโปรแกรมถ้าว่างอยู่ |
| คลิกเมาส์ | กดปุ่มรับทราบที่มุมขวาล่างของกรอบคำเตือนโมเดลปิดได้ |

> หมายเหตุสำคัญ: **ALT+F ได้ผลพอ ๆ กับการพิมพ์สั่งตรง ๆ ให้สร้าง subagent** — ผลลัพธ์ไม่ต่างกัน ต่างกันแค่ความสะดวกในการสั่งจากช่องพิมพ์
>
> ถ้าเทอร์มินัลบนมือถือของคุณส่งปุ่ม Alt ไม่ได้ ให้ใช้คำสั่งในเมนู `/` แทนได้ครบทุกอย่าง (`/provider`, `/model`, `/effort`, `/subagents`, `/mode`) และสั่ง subagent ด้วยการพิมพ์ตรง ๆ เช่น `ให้ subagent ทำ ...`

## โหมดการทำงาน

| โหมด | ทำอะไรได้ | ข้อจำกัด |
|---|---|---|
| **Plan** | อ่านไฟล์ ค้นหาโค้ด/เว็บ วางแผน เขียน todo ถามผู้ใช้ จำข้อมูล | **ห้ามแก้ไฟล์และห้ามรันคำสั่งที่เปลี่ยนแปลงระบบ** (bash อนุญาตเฉพาะคำสั่งอ่านอย่างเดียว เช่น `ls`, `cat`, `git status`; เครื่องมือเขียนไฟล์จะไม่ถูกส่งให้โมเดลเลย) |
| **Vibe coding** | เขียน/แก้โค้ด ทดสอบ บิลด์ ใช้ Git | ทำได้ทุกอย่างภายใต้กฎความปลอดภัยด้านล่าง |
| **AI build engineer** | ทุกอย่างใน Vibe coding บวกงานสร้าง AI: เตรียมข้อมูล เทรน ประเมิน ย่อขนาด ส่งออก อัปโหลด และสั่ง GPU ระยะไกล | งานเทรนหนักแนะนำให้รันบน GPU ภายนอกด้วย `remote_gpu` มือถือมีไว้สั่งงานและติดตามผล |

### คำเตือนโมเดลปิด (สำคัญมาก)

เมื่ออยู่โหมด **AI build engineer** และใช้โมเดลปิด — ไม่ว่าจะตอนเข้าโหมดหรือตอนเปลี่ยนโมเดล — โปรแกรมจะแสดงกรอบคำเตือนนี้พร้อมปุ่ม `ok understood` ที่มุมขวาล่าง (กด Enter หรือคลิกปุ่มเพื่อรับทราบ):

> คุณกำลังใช้โมเดลปิด บริษัทส่วนใหญ่ห้ามนำคำตอบไปเทรนโมเดลแข่ง บัญชีอาจถูกลงโทษ การกดรับทราบไม่ใช่การได้รับอนุญาต โปรดอ่านเงื่อนไขของผู้ให้บริการ

การกดรับทราบจดจำต่อ (provider, โมเดล) นั้นในเซสชันนี้เท่านั้น และ **ไม่ใช่การได้รับอนุญาตใด ๆ** — โปรดอ่านเงื่อนไขของผู้ให้บริการโมเดลของคุณเองเสมอ การแยก "โมเดลเปิด/ปิด" ดูจากรายชื่อเปิด/ปิดใน config ของแต่ละ provider เป็นหลัก ถ้าไม่ระบุใช้การเดาจากชื่อโมเดล (เช่น `gpt-*`, `claude-*`, `gemini-*` = ปิด; `llama*`, `qwen*`, `mistral*`, `gemma*` = เปิด) และโมเดล Ollama ในเครื่องถือเป็นเปิดโดยค่าเริ่มต้น

## เครื่องมือ (Tools) ทั้งหมด

โปรแกรมส่งเครื่องมือให้โมเดล **ตามโหมดและเฉพาะเท่าที่จำเป็น** ไม่ส่งทั้งหมดพร้อมกัน:

- **ไฟล์:** `read` `write` `edit` `patch` (unified diff) `move` `delete` `list` `tree`
- **ค้นหา:** `grep` `glob` `find_symbol` `find_references`
- **เทอร์มินัล:** `bash` `run_background` `read_logs` `kill_process`
- **Git:** `git_status` `git_diff` `git_commit` `git_log` `git_branch` `git_undo` `git_push`
- **ตรวจโค้ด:** `test` `lint` `format` `typecheck` `build` (ตรวจจับโปรเจกต์ Rust/Python/Node ให้อัตโนมัติ และบอกตามจริงถ้าไม่มีตัวติดตั้งอยู่)
- **เว็บ:** `web_search` `web_fetch` `read_docs`
- **จัดการงาน:** `todo` `ask_user` `memory` (จำระยะยาวในเครื่อง) `subagent`
- **แพ็กเกจ:** `install_package` `check_versions`
- **Termux:API:** `notify` `clipboard` `battery` `vibrate` (ต้องติดตั้งแอป Termux:API + แพ็กเกจ `termux-api` ใน Termux ก่อน บนเครื่องที่ไม่มีจะแจ้งตามจริงว่าใช้ไม่ได้)
- **งาน AI:** `dataset_search` `dataset_clean` `tokenize` `train` `monitor_training` `evaluate` `checkpoint` `quantize` `export_gguf` `upload_hf` `remote_gpu`
- **ขยายความสามารถ:** `mcp` (เชื่อม MCP server ผ่าน stdio ตามที่ตั้งใน config) และ `skills` (โหลดคำแนะนำจากไฟล์ `SKILL.md` ใน `~/.xenoarg/skills/` หรือ `.xenoarg/skills/` ในโปรเจกต์ — repo นี้มีสกิลตัวอย่างให้ใช้เลยที่ `.xenoarg/skills/termux-dev/SKILL.md`)

## ความปลอดภัย

Xenoarg จะ **ถามผู้ใช้ก่อนเสมอ** ในกรณีต่อไปนี้: ลบไฟล์, `git push`, อัปโหลดขึ้น Hugging Face, ติดตั้งแพ็กเกจ, คำสั่ง bash ที่อันตราย (เช่น `rm -rf`, `sudo`, `curl | sh`), และงานที่อาจเสียเงิน/ใช้เครดิตระยะไกล (เช่น `remote_gpu`, การเริ่มเทรน) — ถ้าตอบไม่ โปรแกรมจะไม่ทำและแจ้งโมเดลให้ทราบ นอกจากนี้:

- จำกัดจำนวนรอบของ agent ด้วย `max_steps` (ค่าเริ่มต้น 25 ตั้งใน config ได้)
- subagent รันพร้อมกันได้ไม่เกินค่าที่ตั้ง (ค่าเริ่มต้น 2, `max_subagents`) และใช้สิทธิ์ตามโหมดปัจจุบันเสมอ (subagent ในโหมด Plan แก้ไฟล์ไม่ได้)
- API key ไม่ออกจากเครื่องไปนอกจากส่งให้ provider ที่ตั้งไว้ และไม่ถูกแสดงบนจอ/log ตามที่อธิบายไว้ด้านบน

## งาน AI build engineer: วิธีทำงานจริง

1. **ค้นหา/เตรียมข้อมูล:** `dataset_search` ค้น dataset บน Hugging Face Hub ผ่าน API สาธารณะ แล้วดาวน์โหลดไฟล์ด้วย `huggingface-cli download` (นอกโปรแกรม) จากนั้น `dataset_clean` ทำความสะอาด (ตัดบรรทัดว่าง/ซ้ำ ขัดข้อมูลอ่อนไหวเช่น อีเมล เบอร์โทร เลขบัตร) และ `tokenize` สร้าง vocab/แปลงข้อความ
2. **เทรน:** มี 2 ทาง — (ก) `train` แบบ n-gram ตัวอักษรในตัวโปรแกรม เป็นโมเดลภาษาตัวจิ๋วแบบสถิติสำหรับสาธิตไปป์ไลน์กับประเมินผล (ไม่ใช่ LLM จริง) และ (ข) `train` แบบ `backend=script` รันคำสั่งเทรนของของคุณเองเป็นงานเบื้องหลัง ติดตามด้วย `monitor_training`/`read_logs` งานเทรนหนักบน GPU ให้ใช้ `remote_gpu` (ผ่าน `ssh` ไปเครื่อง GPU ของคุณ มือถือแค่สั่งและดู log)
3. **ประเมิน/บันทึก:** `evaluate` คำนวณ perplexity จริงของโมเดล n-gram และสร้างตัวอย่างข้อความต่อ, `checkpoint` บันทึก/แสดง/โหลดโมเดลในเครื่อง
4. **ย่อขนาดและส่งออก:** `quantize` ลดขนาดโมเดล (โมเดลในตัวลดเป็นจำนวนเต็ม 2–16 บิต หรือไฟล์ GGUF ด้วย `llama-quantize` ของ llama.cpp ถ้ามีติดตั้ง), `export_gguf` ใช้ตัวแปลงที่ตั้งไว้ใน config (`gguf_converter` หรือ env `XENOARG_GGUF_CONVERTER` — ดูหัวข้อถัดไป) แล้วโปรแกรมตรวจหัวไฟล์ `GGUF` ให้ก่อนบอกว่าสำเร็จ
5. **อัปโหลด:** `upload_hf` ใช้คำสั่ง `hf`/`huggingface-cli` ที่ติดตั้งไว้ (token อยู่ใน env `HF_TOKEN` เท่านั้น) และจะถามยืนยันก่อนอัปโหลดเสมอ

ตั้งค่าตัวแปลง GGUF (สคริปต์ `convert_hf_to_gguf.py` จาก llama.cpp) ใน `config.json`:

```json
{"gguf_converter": "python3 /path/to/convert_hf_to_gguf.py --input {input} --output {output}"}
```

MCP และ skills ตั้งใน `config.json` เช่น:

```json
{
  "mcp_servers": [
    {"name": "filesystem", "command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/work"]}
  ],
  "skills_dirs": ["/path/to/my-skills"]
}
```

## คำสั่งแบบไม่เปิด UI (ใช้ในสคริปต์/ทดสอบ)

```bash
xenoarg chat --mode vibe --provider ollama --model llama3.1 "สรุปไฟล์ README.md ให้หน่อย"
xenoarg doctor            # ภาพรวมระบบ (ไม่แสดง key); เพิ่ม --ping เพื่อทดสอบเชื่อมต่อ provider เริ่มต้น
xenoarg providers         # รายการ provider และสถานะ key แบบไม่เปิดเผย key
xenoarg models [ชื่อ]     # รายการโมเดลจาก provider จริง
xenoarg tools [--mode plan|vibe|build]
xenoarg repl              # REPL สำรอง (บรรทัดคำสั่ง /help /mode /new /doctor /quit)
```

## ข้อมูลที่เก็บในเครื่อง

ทุกอย่างอยู่ใน `~/.xenoarg/` (หรือ `$XENOARG_HOME`): `config.json` (การตั้งค่า), `secrets.json` (API key, สิทธิ์ 0600), `sessions/` (ประวัติแชตหลักเป็นไฟล์ `.jsonl` ส่วนแชตของ subagent เป็นไฟล์ `.xg` โดยเฉพาะ), `memory.json` (ความจำระยะยาว), `todos.json`, `bg_logs/` + `bg_jobs.json` (งานเบื้องหลัง), `checkpoints/` (โมเดลที่บันทึกไว้), `ui-lang.json` (ภาษาหน้าจอ ไทย/English ที่เลือกไว้) ลบโฟลเดอร์นี้ทิ้งคือล้างข้อมูล Xenoarg ทั้งหมด

## ทดสอบด้วยตัวเอง

ใน repo มีเทสต์ครบทั้งสองฝั่งและรันได้บน Termux/proot (ใช้เซิร์ฟเวอร์จำลองในเครื่องแทน API จริง จึงไม่ต้องมี key):

```bash
cargo test                                  # แกน Rust 39 เทสต์: providers ทุกค่าย, tools, โหมด, ความปลอดภัย, AI, MCP, subagent
npm --prefix ui test                        # UI ตัวเบา 47 เทสต์: ปุ่มลัดทุกตัว, การเลื่อนแชต, คำเตือนโมเดลปิด, /lang, กรอบ subagent, จอแคบ
cargo build --release && npm --prefix ui run build
python3 tests/pty_smoke.py "$(pwd)/target/release/xenoarg" "$(pwd)/ui/dist/ui.js"
XENOARG_UI_MODE=proot XENOARG_UI_PROOT="$(pwd)/ui-proot/src/index.tsx" \
  python3 tests/pty_smoke.py "$(pwd)/target/release/xenoarg" /tmp/none.js
# PTY smoke test จะเปิดโปรแกรมในเทอร์มินัลจำลองจอแคบ 40x22 แล้วกด Tab จนเห็นคำเตือนโมเดลปิด,
# กดรับทราบ, เปิด /help, ทดสอบ ALT+F และ ALT+A (กรอบตรวจ subagent) แล้วออกจากโปรแกรม
# รันฉบับแรกคือ UI ตัวเบา ฉบับที่สองคือ UI ตัวเต็มฝั่ง proot (ต้องเห็น PASS ทุกข้อทั้งคู่)
```

สิ่งที่ผู้พัฒนา **ทดสอบแทนในเครื่องพัฒนาไม่ได้** และควรทดสอบบนเครื่องจริงของคุณ: มือถือ Android + Termux/proot จริง, Ollama/บริการ API จริงด้วย key ของคุณ, GPU ระยะไกลเครื่องจริง, การอัปโหลดขึ้น Hugging Face ด้วยบัญชีจริง และการสั่น/แจ้งเตือนผ่าน Termux:API บนมือถือจริง

## สำหรับนักพัฒนาและ AI agent

- **`AGENTS.md`** ที่ root ของ repo คือเอกสารตั้งต้นสำหรับ AI agent/นักพัฒนาที่จะมาทำงานต่อ (สถาปัตยกรรม, วิธีเลือกหน้าจอ, ข้อควรระวังของ UI ฝั่ง proot, กฎความปลอดภัย)
- แผนและสถานะงานล่าสุดอยู่ใน `SPEC.md` และ `PROGRESS.md`
- สกิลตัวอย่างที่ Xenoarg โหลดใช้ได้ทันทีอยู่ใน `.xenoarg/skills/termux-dev/SKILL.md` (วิธีพัฒนาบน Termux/proot ให้ถูกวิธี)

## ข้อจำกัดที่ควรรู้

- โมเดลเทรนในตัว (`train` แบบ n-gram) เป็นโมเดลสถิติตัวจิ๋วสำหรับสาธิตไปป์ไลน์เท่านั้น งานจริงให้ใช้ `backend=script` หรือ `remote_gpu`
- `export_gguf` และ `upload_hf` ต้องพึ่งเครื่องมือภายนอก (llama.cpp / huggingface_hub) ที่คุณติดตั้งเองและตั้งค่าไว้ โปรแกรมจะไม่แกล้งบอกว่าสำเร็จถ้าไฟล์ผลลัพธ์ไม่มีอยู่จริง
- `web_search` พึ่งบริการค้นหาที่ดึงข้อมูลอัตโนมัติได้ (DuckDuckGo HTML); ถ้าเครือข่ายบล็อก จะแจ้งข้อผิดพลาดตามจริงและใช้ `web_fetch` ตรง ๆ แทนได้
- การแยกโมเดลเปิด/ปิดและการรองรับ effort ใช้ค่าที่ตั้งใน config เป็นหลัก ชื่อโมเดลที่ตั้งชื่อกำกวมอาจถูกจัดกลุ่มไม่ตรง — ระบุ `open_models`/`closed_models`/`supports_effort` ใน provider ของคุณให้ชัดเจนจะแม่นที่สุด
