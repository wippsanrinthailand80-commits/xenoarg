#!/usr/bin/env bash
# ติดตั้ง Xenoarg บน Termux หรือ proot (Debian/Ubuntu)
# ใช้งาน: ./install.sh [--prefix /usr/local]
set -euo pipefail

SRC_DIR="$(cd "$(dirname "$0")" && pwd)"

# โหมดติดตั้งบรรทัดเดียว (curl ... | bash): ถ้าไม่มีไฟล์โปรเจกต์อยู่ข้างสคริปต์ ให้ clone repo มาก่อนแล้วรันตัวติดตั้งในนั้น
if [ ! -f "$SRC_DIR/Cargo.toml" ] || [ ! -f "$SRC_DIR/ui/package.json" ]; then
  REPO_URL="${XENOARG_REPO_URL:-https://github.com/wippsanrinthailand80-commits/xenoarg.git}"
  CLONE_DIR="$(mktemp -d)/xenoarg"
  echo "กำลังดาวน์โหลด Xenoarg จาก $REPO_URL ..."
  git clone --depth 1 "$REPO_URL" "$CLONE_DIR"
  exec bash "$CLONE_DIR/install.sh" "$@"
fi

PREFIX_OVERRIDE=""

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) PREFIX_OVERRIDE="$2"; shift 2 ;;
    *) echo "ไม่รู้จักตัวเลือก: $1"; exit 2 ;;
  esac
done

if [ -n "$PREFIX_OVERRIDE" ]; then
  PREFIX="$PREFIX_OVERRIDE"
elif [ -d /data/data/com.termux/files/usr ]; then
  PREFIX="/data/data/com.termux/files/usr"
else
  PREFIX="/usr/local"
fi
BIN_DIR="$PREFIX/bin"
LIB_DIR="$PREFIX/lib/xenoarg"

echo "Xenoarg installer"
echo "  โฟลเดอร์ซอร์ส: $SRC_DIR"
echo "  ติดตั้งไปที่ prefix: $PREFIX"

missing=""
for cmd in cargo node npm git; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    missing="$missing $cmd"
  fi
done
if [ -n "$missing" ]; then
  echo ""
  echo "ขาดเครื่องมือจำเป็น:$missing"
  echo "บน Termux:  pkg install rust nodejs git"
  echo "บน proot (Debian/Ubuntu):  apt update && apt install -y cargo nodejs npm git build-essential"
  exit 1
fi

# ใน Termux ตัวเชื่อม (linker) ต้องมาจาก Termux prefix เสมอ
if [ -d /data/data/com.termux/files/usr/bin ]; then
  export PATH="/data/data/com.termux/files/usr/bin:$PATH"
fi

echo "[1/4] บิลด์แกน Rust (release)..."
cargo build --release --manifest-path "$SRC_DIR/Cargo.toml"

echo "[2/4] บิลด์ UI TypeScript..."
npm --prefix "$SRC_DIR/ui" install --ignore-scripts >/dev/null
npm --prefix "$SRC_DIR/ui" run build

# UI ตัวเต็มฝั่ง proot (OpenTUI + Bun): ติดตั้ง dependency ถ้ามี Bun อยู่แล้ว
BUN_BIN=""
if command -v bun >/dev/null 2>&1; then BUN_BIN="bun";
elif [ -x "$HOME/.bun/bin/bun" ]; then BUN_BIN="$HOME/.bun/bin/bun"; fi
if [ -n "$BUN_BIN" ] && [ -f "$SRC_DIR/ui-proot/package.json" ]; then
  echo "ติดตั้ง dependency ของ UI ฝั่ง proot (OpenTUI)..."
  (cd "$SRC_DIR/ui-proot" && "$BUN_BIN" install >/dev/null 2>&1) || echo "  (ข้าม: ติดตั้ง UI proot ไม่สำเร็จ จะใช้ UI เบาแทน)"
else
  echo "  (ข้าม UI proot: ยังไม่มี Bun — ติดตั้งด้วย curl -fsSL https://bun.sh/install | bash แล้วรัน install.sh ใหม่)"
fi

TARGET_DIR="${CARGO_TARGET_DIR:-$SRC_DIR/target}"
BIN_SRC="$TARGET_DIR/release/xenoarg"
if [ ! -f "$BIN_SRC" ]; then
  echo "หาไฟล์บิลด์ไม่พบ: $BIN_SRC"
  exit 1
fi

echo "[3/4] ติดตั้งไฟล์โปรแกรม..."
mkdir -p "$BIN_DIR" "$LIB_DIR/ui"
cp "$BIN_SRC" "$BIN_DIR/xenoarg"
chmod +x "$BIN_DIR/xenoarg"
cp -r "$SRC_DIR/ui/dist" "$LIB_DIR/ui/dist"
# UI ฝั่ง proot import โค้ดร่วมจาก ../../ui/src (appLogic ฯลฯ) ต้องก๊อปซอร์สไปด้วย ไม่งั้นเปิดจากตัวที่ติดตั้งจะหา module ไม่เจอ
if [ -d "$SRC_DIR/ui/src" ]; then
  cp -r "$SRC_DIR/ui/src" "$LIB_DIR/ui/src"
fi
cp "$SRC_DIR/ui/package.json" "$LIB_DIR/ui/package.json" 2>/dev/null || true
if [ -d "$SRC_DIR/ui-proot" ]; then
  mkdir -p "$LIB_DIR/ui-proot"
  cp -r "$SRC_DIR/ui-proot/." "$LIB_DIR/ui-proot/" 2>/dev/null || true
fi
# ถ้าติดตั้งลง Termux prefix แต่เครื่องนี้เปิด proot อยู่ด้วย ให้ลิงก์คำสั่งไว้ใน /usr/local/bin
# เพื่อให้พิมพ์ xenoarg ได้ทั้งใน Termux และในเชลล์ proot (PATH ของ proot ไม่มี Termux prefix)
if [ "$BIN_DIR" != "/usr/local/bin" ] && [ -d /usr/local/bin ] && [ -w /usr/local/bin ]; then
  ln -sf "$BIN_DIR/xenoarg" /usr/local/bin/xenoarg 2>/dev/null || true
fi

echo "[4/4] ตรวจสอบ..."
"$BIN_DIR/xenoarg" --version

cat <<EOF

ติดตั้งเสร็จแล้ว เปิดโปรแกรมด้วยคำสั่ง:

  xenoarg

ตรวจระบบครั้งแรก:
  xenoarg doctor
  xenoarg providers

ไฟล์ตั้งค่าอยู่ที่ ~/.xenoarg/ (config.json และ secrets.json ซึ่งเก็บ API key แบบไม่แสดงบนจอ)
อ่านวิธีตั้งค่าทั้งหมดใน README.md
EOF
