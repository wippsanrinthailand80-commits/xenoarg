#!/usr/bin/env bun
import { createCliRenderer } from "@opentui/core";
import { render } from "@opentui/solid";
import App from "./App";

// UI ตัวเต็มสำหรับ proot: OpenTUI (native) + SolidJS ผ่าน Bun
// ตรวจว่าเป็น proot/glibc environment ก่อน (lazy import ฝั่งเช็กในตัวเปิดหลักของ Rust)
const renderer = await createCliRenderer({
  exitOnCtrlC: false,
  useMouse: true,
  backgroundColor: "#0a0a0e",
  width: process.stdout.columns || undefined,
  height: process.stdout.rows || undefined,
});
await render(() => <App renderer={renderer} />, renderer);
