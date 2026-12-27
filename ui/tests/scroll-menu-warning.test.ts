import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ScrollState } from '../src/scroll';
import { filterCommands, parseSlashCommand, slashMenuOpen } from '../src/menu';
import { ackKey, needsClosedWarning, warningButtonRect, CLOSED_WARNING_TEXT } from '../src/warning';
import { nextMode, prevMode, MODES } from '../src/theme';
import { stringWidth, truncateToWidth, wrapText } from '../src/wrap';

test('Scroll: follow ล่าสุดโดยเริ่มต้น และเนื้อหาใหม่ตามไปอัตโนมัติ', () => {
  const s = new ScrollState(10);
  s.setTotalLines(100);
  assert.equal(s.follow, true);
  assert.deepEqual(s.visibleRange(), { start: 90, end: 100 });
  s.appendLines(5);
  assert.deepEqual(s.visibleRange(), { start: 95, end: 105 });
});

test('Scroll: Home ไปบนสุด, เนื้อหาใหม่ไม่เด้งหน้าจอ, End กลับไปล่าสุด', () => {
  const s = new ScrollState(10);
  s.setTotalLines(100);
  s.home();
  assert.deepEqual(s.visibleRange(), { start: 0, end: 10 });
  s.appendLines(5);
  assert.deepEqual(s.visibleRange(), { start: 0, end: 10 });
  s.end();
  assert.equal(s.follow, true);
  assert.deepEqual(s.visibleRange(), { start: 95, end: 105 });
});

test('Scroll: PageUp/PageDown ขยับเป็นช่วงหน้าจอ', () => {
  const s = new ScrollState(10);
  s.setTotalLines(100);
  s.pageUp();
  assert.ok(s.visibleRange().end < 100);
  s.pageDown();
  s.pageDown();
  assert.equal(s.follow, true);
});

test('โหมดวน Plan → Vibe → Build → Plan และย้อนกลับ', () => {
  assert.equal(nextMode('plan'), 'vibe');
  assert.equal(nextMode('vibe'), 'build');
  assert.equal(nextMode('build'), 'plan');
  assert.equal(prevMode('plan'), 'build');
  assert.deepEqual(MODES.map((m) => m.name), ['Plan', 'Vibe coding', 'AI build engineer']);
  const colors = new Set(MODES.map((m) => m.color));
  assert.equal(colors.size, 3);
});

test('เมนู / เปิดเมื่อขึ้นต้นด้วย / และกรองคำสั่งได้', () => {
  assert.equal(slashMenuOpen('/'), true);
  assert.equal(slashMenuOpen('/mod'), true);
  assert.equal(slashMenuOpen('/model แล้ว'), false);
  assert.equal(slashMenuOpen('hello'), false);
  const names = filterCommands('/mod').map((c) => c.name);
  assert.ok(names.includes('/model') || names.includes('/mode'));
  assert.ok(filterCommands('/').some((c) => c.name === '/help'));
  assert.equal(parseSlashCommand('/help')?.action, 'help');
  assert.equal(parseSlashCommand('ไม่ใช่คำสั่ง'), null);
});

test('คำเตือนโมเดลปิด: เฉพาะโหมด build + โมเดลปิด + ยังไม่รับทราบ', () => {
  const acked = new Set<string>();
  assert.equal(needsClosedWarning('build', true, 'openai', 'gpt-4o', acked), true);
  assert.equal(needsClosedWarning('vibe', true, 'openai', 'gpt-4o', acked), false);
  assert.equal(needsClosedWarning('build', false, 'ollama', 'llama3.1', acked), false);
  acked.add(ackKey('openai', 'gpt-4o'));
  assert.equal(needsClosedWarning('build', true, 'openai', 'gpt-4o', acked), false);
  // เปลี่ยนโมเดลปิดตัวใหม่ -> ต้องเตือนใหม่
  assert.equal(needsClosedWarning('build', true, 'openai', 'gpt-5', acked), true);
});

test('ข้อความเตือนตรงสเปก และปุ่มอยู่มุมขวาล่างของกรอบ', () => {
  assert.ok(CLOSED_WARNING_TEXT.startsWith('คุณกำลังใช้โมเดลปิด'));
  assert.ok(CLOSED_WARNING_TEXT.includes('ไม่ใช่การได้รับอนุญาต'));
  const r = warningButtonRect(10, 5, 60, 12);
  assert.equal(r.x + r.width, 10 + 60 - 1);
  assert.equal(r.y, 5 + 12 - 2);
});

test('wrapText ไม่เกินความกว้าง รวมถึงข้อความไทย', () => {
  const lines = wrapText('สวัสดีชาวโลก นี่คือข้อความยาวมากสำหรับการทดสอบการพันบรรทัดบนจอแคบของมือถือ', 20);
  for (const l of lines) assert.ok(stringWidth(l) <= 20, `เกินกว้าง: "${l}" = ${stringWidth(l)}`);
  assert.ok(lines.length > 1);
  const t = truncateToWidth('ข้อความยาวเกินไป', 5);
  assert.ok(stringWidth(t) <= 5);
});
