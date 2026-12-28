import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createInitialState } from '../src/appLogic';
import { renderFrame, stripAnsi } from '../src/render';
import { stringWidth } from '../src/wrap';
import { CLOSED_WARNING_TEXT } from '../src/warning';

function visibleLines(frame: string): string[] {
  return stripAnsi(frame).split('\r\n');
}

test('วาดจอกว้าง: มี XENOARG และแถบสถานะ โหมด/provider/โมเดล/effort ตลอด', () => {
  const s = createInitialState();
  s.width = 80;
  s.height = 20;
  s.provider = 'ollama';
  s.model = 'llama3.1:8b';
  s.effort = 'high';
  s.mode = 'vibe';
  const lines = visibleLines(renderFrame(s));
  assert.equal(lines.length, 20);
  assert.ok(lines[0].includes('XENOARG'));
  const status = lines[lines.length - 1];
  assert.ok(status.includes('Vibe coding'), status);
  assert.ok(status.includes('ollama'), status);
  assert.ok(status.includes('llama3.1:8b'), status);
  assert.ok(status.includes('effort:high'), status);
});

test('จอแคบแนวตั้ง 36x18 ไม่ล้นความกว้าง', () => {
  const s = createInitialState();
  s.width = 36;
  s.height = 18;
  s.provider = 'openai';
  s.model = 'gpt-test-very-long-model-name';
  s.messages.push({ role: 'user', text: 'ข้อความยาวมากจากผู้ใช้ที่ต้องพันบรรทัดบนจอแคบของมือถือให้พอดี' });
  s.messages.push({ role: 'assistant', text: 'คำตอบยาว ๆ เช่นกัน ควรถูกตัดให้ไม่เกินความกว้างจอทุกบรรทัด' });
  const lines = visibleLines(renderFrame(s));
  for (const l of lines) {
    assert.ok(stringWidth(l) <= 36, `บรรทัดเกินจอ (${stringWidth(l)}): ${l}`);
  }
  assert.ok(lines.some((l) => l.includes('XENOARG')));
});

test('จอกว้างมี sidebar บริบท (สไตล์ OpenCode) และไม่มีบรรทัดล้นจอ', () => {
  const s = createInitialState();
  s.width = 120;
  s.height = 24;
  s.provider = 'ollama';
  s.model = 'llama3.1:8b';
  s.effort = 'high';
  s.messages.push({ role: 'user', text: 'สวัสดีครับ' });
  s.messages.push({ role: 'assistant', text: 'สวัสดีครับ มีอะไรให้ช่วย' });
  const lines = visibleLines(renderFrame(s));
  const joined = lines.join('\n');
  assert.ok(joined.includes('บริบท'), 'ต้องมี sidebar บริบทบนจอกว้าง');
  assert.ok(joined.includes('llama3.1:8b'));
  for (const l of lines) assert.ok(stringWidth(l) <= 119, `ล้นจอ: ${l}`);
  assert.ok(lines[lines.length - 1].includes('effort:high'));
  // จอแคบต้องไม่มี sidebar
  const narrow = createInitialState();
  narrow.width = 80;
  narrow.height = 20;
  assert.ok(!visibleLines(renderFrame(narrow)).join('\n').includes('บริบท'));
});

test('กล่องพิมพ์มีขอบมนและชื่อโหมด (สไตล์ OpenCode)', () => {
  const s = createInitialState();
  s.width = 60;
  s.height = 16;
  s.mode = 'plan';
  const joined = visibleLines(renderFrame(s)).join('\n');
  assert.ok(joined.includes('╭') && joined.includes('╰'), joined);
  assert.ok(joined.includes('Plan'));
});

test('ข้อความยาวในกล่องพิมพ์แสดงครบทั้งหัวและท้าย (พันบรรทัด ไม่ตัดทิ้ง)', () => {
  const s = createInitialState();
  s.width = 40;
  s.height = 24;
  const long = 'abcdefghij0123456789ABCDEFGHIJ0123456789-end';
  s.input = long;
  s.cursor = long.length;
  const lines = visibleLines(renderFrame(s));
  const joined = lines.join('\n');
  assert.ok(joined.includes('abcdefghij'), 'หัวข้อความต้องเห็น');
  assert.ok(joined.includes('6789-end'), 'ท้ายข้อความต้องเห็น');
  for (const l of lines) assert.ok(stringWidth(l) <= 39, `ล้นจอ: ${l}`);
  const status = lines[lines.length - 1];
  assert.ok(status.includes('Vibe coding'), `แถบสถานะต้องอยู่ล่างสุด: ${status}`);
});

test('ไม่มีบรรทัดไหนกว้างพอดีขอบจอ (กันเทอร์มินัล wrap จนจอเลื่อน)', () => {
  const s = createInitialState();
  s.width = 40;
  s.height = 18;
  s.provider = 'openai';
  s.model = 'gpt-test';
  s.messages.push({ role: 'assistant', text: 'ข้อความยาวที่ต้องพันบรรทัดหลายรอบบนจอแคบ' });
  const lines = visibleLines(renderFrame(s));
  for (const l of lines) {
    assert.ok(stringWidth(l) <= 39, `บรรทัดกว้างพอดีจอ เสี่ยง wrap: (${stringWidth(l)}) ${l}`);
  }
});

test('คำเตือนโมเดลปิดแสดงข้อความเต็มและปุ่ม ok understood มุมขวาล่างกรอบ', () => {
  const s = createInitialState();
  s.width = 72;
  s.height = 24;
  s.mode = 'build';
  s.overlay = 'warning';
  const frame = renderFrame(s);
  const lines = visibleLines(frame);
  const joined = lines.join('\n');
  // ข้อความถูกพันบรรทัดในกรอบ: ตัดอักขระขอบกรอบออกแล้วต่อบรรทัดด้วยช่องว่างเดียว
  const normalized = joined
    .replace(/[│╭╮╰╯─]/g, ' ')
    .replace(/\s*\n\s*/g, ' ')
    .replace(/\s+/g, ' ');
  const expected = CLOSED_WARNING_TEXT.replace(/\s+/g, ' ');
  assert.ok(normalized.includes(expected), 'ข้อความเตือนไม่ครบตามสเปก');
  assert.ok(joined.includes('[ ok understood ]'));
  const btnLineIdx = lines.findIndex((l) => l.includes('[ ok understood ]'));
  assert.ok(btnLineIdx >= 0);
  const btnPos = lines[btnLineIdx].indexOf('[ ok understood ]');
  // ปุ่มชิดขอบขวาของกรอบ (กรอบอยู่กลางจอ) — ต้องอยู่ครึ่งขวาของจอและใกล้ขอบกรอบ
  assert.ok(btnPos + '[ ok understood ]'.length >= 55, `ปุ่มไม่อยู่ขวาล่าง: pos=${btnPos} line=${lines[btnLineIdx]}`);
  // ตำแหน่งที่บันทึกไว้ตรงกับปุ่มที่วาด (พิกัด 1-based ของเมาส์ ≈ +1)
  assert.ok(s.warningRect);
  assert.equal(s.warningRect!.y + 1, btnLineIdx + 1);
});

test('picker แสดงรายการ provider พร้อมตัวชี้ตำแหน่ง', () => {
  const s = createInitialState();
  s.width = 60;
  s.height = 20;
  s.providers = [
    { name: 'ollama', type: 'ollama', base_url: 'http://x', has_key: false, supports_effort: false },
    { name: 'openai', type: 'openai', base_url: 'http://y', has_key: true, supports_effort: true },
  ];
  s.picker = { kind: 'provider', index: 1 };
  const lines = visibleLines(renderFrame(s));
  const joined = lines.join('\n');
  assert.ok(joined.includes('ollama') && joined.includes('openai'));
});

test('help แสดงหมายเหตุ ALT+F ได้ผลพอ ๆ กับการพิมพ์สั่งตรง ๆ', () => {
  const s = createInitialState();
  s.width = 80;
  s.height = 30;
  s.overlay = 'help';
  const joined = visibleLines(renderFrame(s)).join('\n');
  assert.ok(joined.includes('ALT+F ได้ผลพอ ๆ กับการพิมพ์สั่งตรง ๆ ให้สร้าง subagent'));
});

test('help บนจอเตี้ยแสดงหัวข้อและเลื่อนดูต่อได้', () => {
  const s = createInitialState();
  s.width = 40;
  s.height = 14;
  s.overlay = 'help';
  const first = visibleLines(renderFrame(s)).join('\n');
  assert.ok(first.includes('วิธีใช้งาน Xenoarg'), 'หัวข้อ help ต้องเห็นแม้จอเตี้ย');
  assert.ok(first.includes('เลื่อนด้วย'), 'ต้องมีตัวบอกให้เลื่อนดูต่อ');
  const before = s.helpScroll;
  s.helpScroll = before + 5;
  const second = visibleLines(renderFrame(s)).join('\n');
  assert.ok(second.includes('วิธีใช้งาน Xenoarg'));
  assert.notEqual(second, first);
});

test('ภาษา English: ข้อความต้อนรับและแถบสถานะเป็นอังกฤษ', () => {
  const s = createInitialState();
  s.width = 80;
  s.height = 16;
  s.lang = 'en';
  const joined = visibleLines(renderFrame(s)).join('\n');
  assert.ok(joined.includes('ready to help you code on your phone'), joined);
  assert.ok(joined.includes('no model selected'), joined);
  s.overlay = 'help';
  s.helpScroll = 6; // บนจอเตี้ยบรรทัด /lang อยู่หน้าถัดไป เลื่อนไปดูก่อน
  const help = visibleLines(renderFrame(s)).join('\n');
  assert.ok(help.includes('Switch interface language'), help);
});

test('กรอบ subagent แสดงจำนวนที่รันอยู่และรายการย้อนหลัง', () => {
  const s = createInitialState();
  s.width = 80;
  s.height = 20;
  s.overlay = 'subagents';
  s.subagents = {
    active: 1,
    max: 2,
    sessions: [{ id: 's-123456789-sub99', title: 'งานทดสอบย่อย', messages: 3, updated: 1700000000 }],
  };
  const joined = visibleLines(renderFrame(s)).join('\n');
  assert.ok(joined.includes('subagent ที่กำลังทำงาน'), joined);
  assert.ok(joined.includes('กำลังรันอยู่: 1/2'), joined);
  assert.ok(joined.includes('งานทดสอบย่อย'), joined);
});

test('notice (effort ไม่รองรับ) แสดงบนจอให้เห็น', () => {
  const s = createInitialState();
  s.width = 70;
  s.height = 16;
  s.notice = 'โมเดล x ไม่รองรับการปรับ effort';
  const joined = visibleLines(renderFrame(s)).join('\n');
  assert.ok(joined.includes('ไม่รองรับการปรับ effort'));
});
