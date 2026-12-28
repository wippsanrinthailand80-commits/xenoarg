---
name: termux-dev
description: พัฒนาและทดสอบโปรแกรมบน Android ผ่าน Termux และ proot ให้ถูกวิธี (bridge env, linker, การติดตั้งแบบบรรทัดเดียว) — ใช้สกิลนี้เมื่อทำงานในสภาพแวดล้อมมือถือ/Termux/proot
---

# สกิล: พัฒนาบน Termux / proot อย่างไรไม่ให้พัง

ใช้สกิลนี้เมื่อโปรเจกต์ต้องรันบน Android (Termux เป็นหลัก, proot สำหรับงานหนัก/เครื่องมือฝั่ง Linux)

## กฎเหล็กของสภาพแวดล้อม

1. ใน proot ให้เปิด bridge environment ของ Termux ก่อน build เสมอ: `eval "$(termux-bridge env)"`
   ไม่งั้น cargo/rustc จะไปใช้ linker ของ Linux ชนกับ Android sysroot แล้วพังแบบ `cannot find -llog`
   หรือไฟล์ build เก่าค้างจนฟ้อง `E0463: can't find crate` (ลบโฟลเดอร์ `target` ทิ้งแล้ว build ใหม่)
2. ห้ามผสม Python สองชุด: `python3` ใน proot คือ Debian/glibc ส่วน Termux Python คือ bionic คนละโลก
   แยกใช้ให้ชัดและห้ามติดตั้ง native module ปนกัน
3. อย่ารัน `pkg`/Termux `apt` จากใน proot (มันปฏิเสธ fake root) — ติดตั้งแพ็กเกจ Termux จากแอป Termux เอง
4. งาน build/native ให้วาง artifact ใน path ของ Termux prefix (`$PREFIX/...`) Android linker โหลด `.so`
   จาก `/root`, `/usr/local`, `/tmp` ไม่ได้

## ขั้นตอนทำงานมาตรฐาน

1. ติดตั้งเครื่องมือครั้งเดียว: Termux `pkg install -y git rust nodejs` / proot `apt install -y git cargo nodejs npm build-essential`
2. Build แล้วทดสอบด้วยเทสต์จริงทุกครั้งก่อนสรุป (ไม่ใช่แค่คอมไพล์ผ่าน): รันเทสต์ของโปรเจกต์และรายงานผลจริง
3. ถ้าต้องเปิดเทอร์มินัลโต้ตอบ ให้ทดสอบผ่าน PTY จำลอง (จอกว้าง/แคบ) แทนการเดาหน้าตาเอาเอง
4. งานที่ต้องใช้เครื่องมือบนมือถือ (แจ้งเตือน/สั่น/คลิปบอร์ด/แบต) ต้องติดตั้งแอป Termux:API + แพ็กเกจ `termux-api` ก่อน
   โปรแกรม และถ้าเครื่องไม่มีให้รายงานตามจริงว่าทำไม่ได้ ห้ามแกล้งบอกว่าสำเร็จ

## การแจกจ่ายให้ผู้ใช้ปลายทาง

- ติดตั้งแบบบรรทัดเดียวด้วยสคริปต์จาก GitHub: `curl -fsSL <url>/install.sh | bash`
  (สคริปต์ต้องตรวจเองว่า clone repo มาหรือรันในโฟลเดอร์โปรเจกต์อยู่แล้ว)
- ไฟล์ที่ติดตั้งต้องอยู่ใน layout เดียวกับ repo (index/โค้ดร่วม import ข้ามโฟลเดอร์ได้) ไม่งั้นจะพังเฉพาะตอนเปิดจากตัวติดตั้งจริง

## ความปลอดภัย

- API key และ token ห้ามอยู่ใน repo, log หรือหน้าจอบันทึก และห้ามแสดงบนหน้าจอ
  เก็บในไฟล์สิทธิ์ 0600 หรือ environment variable เท่านั้น
- คำสั่งที่ลบไฟล์/push/อัปโหลด/ติดตั้งแพ็กเกจ ต้องถามผู้ใช้ก่อนทุกครั้ง
