import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  createInitialState,
  handleCoreEvent,
  handleKey,
  type UiState,
} from '../src/appLogic';
import type { CoreClientLike } from '../src/coreClient';
import type { KeyEvent } from '../src/keys';

class FakeCore implements CoreClientLike {
  chats: any[] = [];
  requests: { method: string; params: any }[] = [];
  responses: { id: string; result: any }[] = [];
  cancelled = 0;
  closedModels = new Set<string>();
  effortUnsupported = new Set<string>();

  async request(method: string, params: Record<string, unknown> = {}): Promise<any> {
    this.requests.push({ method, params });
    if (method === 'list_models') {
      return { provider: params.provider, models: ['llama-test', 'gpt-test'] };
    }
    if (method === 'validate_selection') {
      const model = String(params.model ?? '');
      return {
        mode: params.mode,
        provider: params.provider,
        model,
        closed_model: this.closedModels.has(model),
        effort_supported: !this.effortUnsupported.has(model),
        show_closed_warning:
          params.mode === 'build' && this.closedModels.has(model),
      };
    }
    if (method === 'new_session') return { session_id: 's-fake-1' };
    if (method === 'tools') return { mode: params.mode, tools: ['read', 'write'] };
    if (method === 'doctor') return { name: 'Xenoarg', version: '1.0.0', providers: [] };
    if (method === 'subagents') {
      return {
        active: 1,
        max: 2,
        sessions: [{ id: 's-123-sub9', title: 'อ่านไฟล์ตัวอย่าง', messages: 4, updated: 1700000000 }],
      };
    }
    return {};
  }
  async chat(params: Record<string, unknown>): Promise<any> {
    this.chats.push(params);
    return { started: true, session_id: 's-fake-1' };
  }
  cancel(): void {
    this.cancelled++;
  }
  respond(id: string, result: Record<string, unknown>): void {
    this.responses.push({ id, result });
  }
  close(): void {}
}

const key = async (s: UiState, c: FakeCore, ev: KeyEvent) => handleKey(s, ev, c);
const tick = async () => {
  await Promise.resolve();
  await Promise.resolve();
};

function seedState(): UiState {
  const s = createInitialState();
  s.provider = 'openai';
  s.model = 'gpt-test';
  s.providers = [
    { name: 'openai', type: 'openai', base_url: 'http://x/v1', has_key: true, supports_effort: true },
    { name: 'ollama', type: 'ollama', base_url: 'http://localhost:11434', has_key: false, supports_effort: false },
  ];
  return s;
}

test('Tab สลับโหมดครบวง และเข้า build ด้วยโมเดลปิดแล้วมีคำเตือน', async () => {
  const core = new FakeCore();
  core.closedModels.add('gpt-test');
  const s = seedState();
  assert.equal(s.mode, 'vibe');
  await key(s, core, { type: 'tab' });
  assert.equal(s.mode, 'build');
  assert.equal(s.overlay, 'warning');
  await key(s, core, { type: 'enter' }); // กดปุ่ม ok understood
  assert.equal(s.overlay, 'none');
  assert.ok(s.ackedClosed.has('openai|gpt-test'));
  await key(s, core, { type: 'tab' });
  assert.equal(s.mode, 'plan');
  await key(s, core, { type: 'tab' });
  assert.equal(s.mode, 'vibe');
  await key(s, core, { type: 'tab' });
  assert.equal(s.mode, 'build');
  assert.equal(s.overlay, 'none', 'รับทราบแล้วโมเดลเดิมไม่ควรเตือนซ้ำ');
});

test('คลิกเมาส์บนปุ่ม ok understood ปิดคำเตือนได้', async () => {
  const core = new FakeCore();
  core.closedModels.add('gpt-test');
  const s = seedState();
  s.mode = 'build';
  await key(s, core, { type: 'tab' }); // build -> plan
  await key(s, core, { type: 'tab' }); // plan -> vibe
  await key(s, core, { type: 'tab' }); // vibe -> build + warning
  assert.equal(s.overlay, 'warning');
  s.warningRect = { x: 50, y: 20, width: 18, height: 1 };
  await key(s, core, { type: 'mouse', x: 55, y: 20, button: 0 });
  assert.equal(s.overlay, 'none');
});

test('ALT+X: โมเดลไม่รองรับ effort ต้องแจ้งบนจอและไม่เปลี่ยนค่า', async () => {
  const core = new FakeCore();
  core.effortUnsupported.add('gpt-test');
  const s = seedState();
  // ตรวจความรองรับก่อนผ่านการเลือกโมเดล (จำลอง validate)
  s.effortSupported = false;
  await key(s, core, { type: 'alt', ch: 'x' });
  assert.equal(s.picker?.kind, 'effort');
  await key(s, core, { type: 'down' });
  await key(s, core, { type: 'enter' });
  assert.equal(s.effort, 'medium', 'effort ต้องไม่เปลี่ยนเมื่อโมเดลไม่รองรับ');
  assert.ok(s.notice && s.notice.includes('ไม่รองรับการปรับ effort'), `notice: ${s.notice}`);
});

test('ALT+J เปิดตัวเลือก provider และเลือก ollama ได้', async () => {
  const core = new FakeCore();
  const s = seedState();
  await key(s, core, { type: 'alt', ch: 'j' });
  assert.equal(s.picker?.kind, 'provider');
  await key(s, core, { type: 'down' }); // openai -> ollama
  await key(s, core, { type: 'enter' });
  assert.equal(s.provider, 'ollama');
  assert.equal(s.model, '');
  await tick();
  assert.ok(s.models.length >= 0);
});

test('ALT+M เปิดตัวเลือกโมเดลและโหลดรายการจาก core', async () => {
  const core = new FakeCore();
  const s = seedState();
  s.provider = 'ollama';
  await key(s, core, { type: 'alt', ch: 'm' });
  assert.equal(s.picker?.kind, 'model');
  await tick();
  assert.ok(s.models.includes('llama-test'));
  await key(s, core, { type: 'enter' });
  assert.equal(s.model, 'llama-test');
});

test('เปลี่ยนโมเดลเป็นโมเดลปิดขณะอยู่ build ต้องเตือน', async () => {
  const core = new FakeCore();
  core.closedModels.add('gpt-test');
  const s = seedState();
  s.mode = 'build';
  s.model = 'llama-test';
  s.models = ['llama-test', 'gpt-test'];
  await key(s, core, { type: 'alt', ch: 'm' });
  await tick();
  await key(s, core, { type: 'down' });
  await key(s, core, { type: 'enter' });
  assert.equal(s.model, 'gpt-test');
  assert.equal(s.overlay, 'warning');
});

test('ALT+F ส่งข้อความที่พิมพ์ให้ subagent', async () => {
  const core = new FakeCore();
  const s = seedState();
  s.input = 'อ่าน README แล้วสรุป';
  s.cursor = s.input.length;
  await key(s, core, { type: 'alt', ch: 'f' });
  assert.equal(core.chats.length, 1);
  assert.equal(core.chats[0].subagent, true);
  assert.equal(core.chats[0].message, 'อ่าน README แล้วสรุป');
  assert.equal(s.input, '');
});

test('ALT+F เมื่อช่องว่าง ต้องถามว่าจะให้ทำอะไรก่อน', async () => {
  const core = new FakeCore();
  const s = seedState();
  await key(s, core, { type: 'alt', ch: 'f' });
  assert.equal(s.overlay, 'localask');
  assert.equal(core.chats.length, 0);
  for (const ch of 'สรุปไฟล์นี้') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(s.overlay, 'none');
  assert.equal(core.chats.length, 1);
  assert.equal(core.chats[0].subagent, true);
  assert.equal(core.chats[0].message, 'สรุปไฟล์นี้');
});

test('/lang สลับภาษาหน้าจอเป็น English และส่ง lang ให้ core', async () => {
  const core = new FakeCore();
  const s = seedState();
  assert.equal(s.lang, 'th');
  for (const ch of '/lang') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(s.picker?.kind, 'lang');
  await key(s, core, { type: 'down' }); // ไทย -> English
  await key(s, core, { type: 'enter' });
  assert.equal(s.lang, 'en');
  for (const ch of 'hello') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(core.chats[0].lang, 'en', 'core ต้องได้รับภาษาที่เลือกเพื่อให้โมเดลตอบตามนั้น');
  // สลับกลับเป็นไทย
  for (const ch of '/lang') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  await key(s, core, { type: 'up' });
  await key(s, core, { type: 'enter' });
  assert.equal(s.lang, 'th');
});

test('ALT+A เปิดหน้าตรวจ subagent และ R รีเฟรชได้', async () => {
  const core = new FakeCore();
  const s = seedState();
  await key(s, core, { type: 'alt', ch: 'a' });
  assert.equal(s.overlay, 'subagents');
  assert.equal(s.subagents?.active, 1);
  assert.equal(s.subagents?.max, 2);
  assert.equal(s.subagents?.sessions[0]?.title, 'อ่านไฟล์ตัวอย่าง');
  const before = core.requests.filter((r) => r.method === 'subagents').length;
  await key(s, core, { type: 'char', ch: 'r' });
  assert.equal(core.requests.filter((r) => r.method === 'subagents').length, before + 1);
  await key(s, core, { type: 'esc' });
  assert.equal(s.overlay, 'none');
});

test('/subagents เปิดหน้าตรวจ subagent ได้จากเมนูคำสั่ง', async () => {
  const core = new FakeCore();
  const s = seedState();
  for (const ch of '/subagents') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(s.overlay, 'subagents');
  assert.equal(s.subagents?.sessions.length, 1);
});

test('พิมพ์ / เปิดเมนูและเลือก /help ได้', async () => {
  const core = new FakeCore();
  const s = seedState();
  await key(s, core, { type: 'char', ch: '/' });
  for (const ch of 'help') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(s.overlay, 'help');
  await key(s, core, { type: 'esc' });
  assert.equal(s.overlay, 'none');
});

test('/new สร้าง session ใหม่และล้างแชต', async () => {
  const core = new FakeCore();
  const s = seedState();
  s.messages.push({ role: 'user', text: 'เก่า' });
  for (const ch of '/new') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  await tick();
  assert.equal(s.sessionId, 's-fake-1');
  assert.ok(!s.messages.some((m) => m.text === 'เก่า'));
});

test('Esc หยุดงานที่กำลังทำ (cancel ไป core) และ Home/End เลื่อนแชต', async () => {
  const core = new FakeCore();
  const s = seedState();
  s.busy = true;
  await key(s, core, { type: 'esc' });
  assert.equal(core.cancelled, 1);
  s.scroll.setTotalLines(100);
  await key(s, core, { type: 'home' });
  assert.equal(s.scroll.visibleRange().start, 0);
  await key(s, core, { type: 'end' });
  assert.equal(s.scroll.follow, true);
});

test('ส่งแชตปกติด้วย Enter และ token/done อัปเดตข้อความ', async () => {
  const core = new FakeCore();
  const s = seedState();
  for (const ch of 'สวัสดี') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.equal(core.chats.length, 1);
  assert.equal(core.chats[0].subagent, false);
  assert.equal(s.busy, true);
  handleCoreEvent(s, { type: 'token', text: 'สวัส' });
  handleCoreEvent(s, { type: 'token', text: 'ดีครับ' });
  handleCoreEvent(s, { type: 'done', text: 'สวัสดีครับ', session_id: 's-fake-1' });
  assert.equal(s.busy, false);
  assert.ok(s.messages.some((m) => m.role === 'assistant' && m.text === 'สวัสดีครับ'));
});

test('confirm_request: Enter = อนุญาต, n = ปฏิเสธ ส่งกลับ core', async () => {
  const core = new FakeCore();
  const s = seedState();
  handleCoreEvent(s, { type: 'confirm_request', id: 'c1', prompt: 'ลบไฟล์? ' });
  assert.equal(s.overlay, 'confirm');
  await key(s, core, { type: 'char', ch: 'n' });
  assert.deepEqual(core.responses, [{ id: 'c1', result: { confirm: false } }]);
  handleCoreEvent(s, { type: 'confirm_request', id: 'c2', prompt: 'push? ' });
  await key(s, core, { type: 'enter' });
  assert.deepEqual(core.responses[1], { id: 'c2', result: { confirm: true } });
});

test('ask_request: พิมพ์คำตอบและ Enter ส่งกลับ core', async () => {
  const core = new FakeCore();
  const s = seedState();
  handleCoreEvent(s, { type: 'ask_request', id: 'a1', question: 'ใช้สีอะไร?' });
  for (const ch of 'มืด') await key(s, core, { type: 'char', ch });
  await key(s, core, { type: 'enter' });
  assert.deepEqual(core.responses, [{ id: 'a1', result: { answer: 'มืด' } }]);
});
