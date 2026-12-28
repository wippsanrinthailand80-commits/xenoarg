export interface SlashCommand {
  name: string;
  description: string;
  descEn?: string;
  action: string;
}

export const SLASH_COMMANDS: SlashCommand[] = [
  { name: '/model', description: 'เลือกโมเดลของ provider ปัจจุบัน', action: 'open-model-picker' },
  { name: '/provider', description: 'เลือกผู้ให้บริการ (provider)', action: 'open-provider-picker' },
  { name: '/effort', description: 'ปรับ effort (low/medium/high)', action: 'open-effort-picker' },
  { name: '/lang', description: 'สลับภาษาหน้าจอ ไทย ⇄ English', descEn: 'Switch interface language ไทย ⇄ English', action: 'open-lang-picker' },
  { name: '/subagents', description: 'ดู subagent ที่กำลังรันและที่เคยรัน', descEn: 'View running and past subagents', action: 'show-subagents' },
  { name: '/mode', description: 'สลับโหมดถัดไป', action: 'cycle-mode' },
  { name: '/new', description: 'เริ่มแชต/session ใหม่ (ประวัติเดิมยังอยู่เป็นไฟล์)', action: 'new-session' },
  { name: '/tools', description: 'ดูรายการเครื่องมือในโหมดปัจจุบัน', action: 'show-tools' },
  { name: '/doctor', description: 'ตรวจสถานะระบบและการตั้งค่า', action: 'doctor' },
  { name: '/help', description: 'วิธีใช้งานและปุ่มลัดทั้งหมด', action: 'help' },
  { name: '/clear', description: 'ล้างหน้าจอแชตปัจจุบัน', action: 'clear' },
  { name: '/quit', description: 'ออกจาก Xenoarg', action: 'quit' },
];

/** เมนูเปิดเฉพาะเมื่อข้อความขึ้นต้นด้วย / และยังไม่มีช่องว่าง (กำลังพิมพ์คำสั่ง) */
export function slashMenuOpen(input: string): boolean {
  return input.startsWith('/') && !input.includes(' ');
}

export function filterCommands(input: string): SlashCommand[] {
  if (!slashMenuOpen(input)) return [];
  const q = input.toLowerCase();
  if (q === '/') return SLASH_COMMANDS;
  return SLASH_COMMANDS.filter(
    (c) =>
      c.name.startsWith(q) ||
      c.name.includes(q) ||
      c.description.toLowerCase().includes(q.slice(1)) ||
      (c.descEn ?? '').toLowerCase().includes(q.slice(1)),
  );
}

/** แยกคำสั่งจากข้อความทั้งบรรทัด คืนชื่อคำสั่งถ้าตรงเป๊ะ */
export function parseSlashCommand(input: string): SlashCommand | null {
  const t = input.trim();
  if (!t.startsWith('/')) return null;
  const name = t.split(/\s+/)[0].toLowerCase();
  return SLASH_COMMANDS.find((c) => c.name === name) ?? null;
}
