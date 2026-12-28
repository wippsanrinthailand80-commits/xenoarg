import type { CoreClientLike } from './coreClient';
import type { KeyEvent } from './keys';
import { filterCommands, parseSlashCommand, slashMenuOpen, type SlashCommand } from './menu';
import { ScrollState } from './scroll';
import { nextMode, prevMode, type ModeId } from './theme';
import { ackKey, needsClosedWarning, WARNING_BUTTON_LABEL, type ButtonRect } from './warning';
import { strings, type Lang } from './i18n';

export const EFFORT_LEVELS = ['low', 'medium', 'high'] as const;

export interface ProviderInfo {
  name: string;
  type: string;
  base_url: string;
  has_key: boolean;
  supports_effort: boolean;
  default_model?: string;
}

export interface ChatMessage {
  role: 'user' | 'assistant' | 'system' | 'tool' | 'subagent';
  text: string;
}

export type OverlayKind = 'none' | 'help' | 'warning' | 'confirm' | 'ask' | 'localask' | 'subagents';

export interface SubagentSessionInfo {
  id: string;
  title: string;
  messages: number;
  updated: number;
}

export interface SubagentsInfo {
  active: number;
  max: number;
  sessions: SubagentSessionInfo[];
}
export type PickerKind = 'provider' | 'model' | 'effort' | 'lang';

export interface UiState {
  mode: ModeId;
  provider: string;
  model: string;
  effort: string;
  lang: Lang;
  providers: ProviderInfo[];
  models: string[];
  modelsLoading: boolean;
  messages: ChatMessage[];
  input: string;
  cursor: number;
  busy: boolean;
  sessionId: string;
  scroll: ScrollState;
  overlay: OverlayKind;
  picker: { kind: PickerKind; index: number } | null;
  slashIndex: number;
  notice: string | null;
  effortSupported: boolean | null;
  closedModel: boolean;
  ackedClosed: Set<string>;
  pendingConfirm: { id: string; prompt: string } | null;
  pendingAsk: { id: string; question: string } | null;
  askBuffer: string;
  subagents: SubagentsInfo | null;
  streamingIndex: number;
  stepInfo: string;
  width: number;
  height: number;
  warningRect: ButtonRect | null;
  helpScroll: number;
  shouldQuit: boolean;
}

export function createInitialState(): UiState {
  return {
    mode: 'vibe',
    provider: '',
    model: '',
    effort: 'medium',
    lang: 'th',
    providers: [],
    models: [],
    modelsLoading: false,
    messages: [],
    input: '',
    cursor: 0,
    busy: false,
    sessionId: '',
    scroll: new ScrollState(10),
    overlay: 'none',
    picker: null,
    slashIndex: 0,
    notice: null,
    effortSupported: null,
    closedModel: false,
    ackedClosed: new Set(),
    pendingConfirm: null,
    pendingAsk: null,
    askBuffer: '',
    subagents: null,
    streamingIndex: -1,
    stepInfo: '',
    width: 80,
    height: 24,
    warningRect: null,
    helpScroll: 0,
    shouldQuit: false,
  };
}

export function pickerItems(state: UiState): { label: string; hint?: string }[] {
  if (!state.picker) return [];
  if (state.picker.kind === 'provider') {
    return state.providers.map((p) => ({ label: p.name, hint: p.type }));
  }
  if (state.picker.kind === 'model') {
    return state.models.map((m) => ({ label: m }));
  }
  if (state.picker.kind === 'lang') {
    return [
      { label: 'ไทย (Thai)', hint: state.lang === 'th' ? 'ปัจจุบัน' : undefined },
      { label: 'English', hint: state.lang === 'en' ? 'current' : undefined },
    ];
  }
  return EFFORT_LEVELS.map((e) => ({ label: e }));
}

export function openPicker(state: UiState, kind: PickerKind): void {
  state.picker = { kind, index: 0 };
  if (kind === 'provider') {
    const i = state.providers.findIndex((p) => p.name === state.provider);
    if (i >= 0) state.picker.index = i;
  } else if (kind === 'model') {
    const i = state.models.indexOf(state.model);
    if (i >= 0) state.picker.index = i;
  } else if (kind === 'lang') {
    state.picker.index = state.lang === 'en' ? 1 : 0;
  } else {
    const i = EFFORT_LEVELS.indexOf(state.effort as (typeof EFFORT_LEVELS)[number]);
    if (i >= 0) state.picker.index = i;
  }
}

export async function fetchModels(state: UiState, core: CoreClientLike): Promise<void> {
  if (!state.provider) return;
  const forProvider = state.provider;
  state.modelsLoading = true;
  try {
    const r = await core.request('list_models', { provider: forProvider });
    if (state.provider === forProvider && Array.isArray(r?.models)) {
      state.models = r.models.map((m: unknown) => String(m));
    }
  } catch (e) {
    if (state.provider === forProvider) {
      state.notice = `ดึงรายการโมเดลของ ${forProvider} ไม่สำเร็จ: ${e instanceof Error ? e.message : String(e)}`;
    }
  } finally {
    if (state.provider === forProvider) state.modelsLoading = false;
  }
}

export async function validateSelection(state: UiState, core: CoreClientLike): Promise<void> {
  if (!state.provider || !state.model) {
    state.closedModel = false;
    return;
  }
  try {
    const r = await core.request('validate_selection', {
      mode: state.mode,
      provider: state.provider,
      model: state.model,
    });
    if (state.provider === r.provider && state.model === r.model) {
      state.closedModel = Boolean(r.closed_model);
      state.effortSupported = Boolean(r.effort_supported);
      if (
        needsClosedWarning(state.mode, state.closedModel, state.provider, state.model, state.ackedClosed)
      ) {
        state.picker = null;
        state.overlay = 'warning';
      }
    }
  } catch {
    /* validate พลาดไม่ควรขัดการใช้งาน */
  }
}

export async function applyMode(state: UiState, core: CoreClientLike, mode: ModeId): Promise<void> {
  state.mode = mode;
  await validateSelection(state, core);
}

export function ackWarning(state: UiState): void {
  state.ackedClosed.add(ackKey(state.provider, state.model));
  if (state.overlay === 'warning') state.overlay = 'none';
}

export async function fetchSubagents(state: UiState, core: CoreClientLike): Promise<void> {
  try {
    const r = await core.request('subagents', {});
    if (r && typeof r === 'object') {
      const sessions = Array.isArray(r.sessions)
        ? r.sessions.map((s: any) => ({
            id: String(s?.id ?? ''),
            title: String(s?.title ?? ''),
            messages: Number(s?.messages ?? 0),
            updated: Number(s?.updated ?? 0),
          }))
        : [];
      state.subagents = {
        active: Number(r.active ?? 0),
        max: Number(r.max ?? 2),
        sessions,
      };
    }
  } catch (e) {
    state.notice = `ดูสถานะ subagent ไม่สำเร็จ: ${e instanceof Error ? e.message : String(e)}`;
  }
}

export async function openSubagents(state: UiState, core: CoreClientLike): Promise<void> {
  state.picker = null;
  state.overlay = 'subagents';
  await fetchSubagents(state, core);
}

export function sendChat(state: UiState, core: CoreClientLike, text: string, subagent: boolean): void {
  const trimmed = text.trim();
  if (!trimmed) return;
  state.messages.push({ role: subagent ? 'subagent' : 'user', text: trimmed });
  state.busy = true;
  state.streamingIndex = -1;
  state.stepInfo = '';
  state.scroll.end();
  core
    .chat({
      message: trimmed,
      mode: state.mode,
      provider: state.provider,
      model: state.model,
      effort: state.effort,
      session_id: state.sessionId || undefined,
      lang: state.lang,
      subagent,
    })
    .then((r) => {
      if (r && typeof r.session_id === 'string') state.sessionId = r.session_id;
    })
    .catch((e) => {
      state.busy = false;
      state.messages.push({
        role: 'system',
        text: `ส่งงานไม่สำเร็จ: ${e instanceof Error ? e.message : String(e)}`,
      });
    });
}

/** ALT+F: ส่งข้อความในช่องพิมพ์ให้ subagent ถ้าว่างให้ถามก่อนว่าจะให้ทำอะไร */
export function altF(state: UiState, core: CoreClientLike): void {
  if (state.busy) {
    state.notice = 'กำลังทำงานอยู่ รอสักครู่หรือกด Esc เพื่อหยุดก่อน';
    return;
  }
  const text = state.input.trim();
  if (text) {
    state.input = '';
    state.cursor = 0;
    sendChat(state, core, text, true);
  } else {
    state.overlay = 'localask';
    state.askBuffer = '';
  }
}

function formatDoctor(r: any): string {
  if (!r || typeof r !== 'object') return String(r ?? '');
  const lines = [
    `${r.name ?? 'Xenoarg'} ${r.version ?? ''}`,
    `home: ${r.home ?? '-'}`,
    `provider เริ่มต้น: ${r.default_provider ?? '-'} · โหมดเริ่มต้น: ${r.default_mode ?? '-'} · effort: ${r.default_effort ?? '-'}`,
    `max_steps: ${r.max_steps} · subagent พร้อมกันสูงสุด: ${r.max_subagents}`,
    `session ที่เก็บในเครื่อง: ${r.sessions} · ความจำ: ${r.memory_items} รายการ`,
    'providers:',
  ];
  if (Array.isArray(r.providers)) {
    for (const p of r.providers) {
      lines.push(`  - ${p.name} (${p.type}) ${p.base_url} key=${p.has_key ? 'มี (ไม่แสดง)' : 'ไม่มี'}`);
    }
  }
  if (r.note) lines.push(String(r.note));
  return lines.join('\n');
}

export async function executeSlash(state: UiState, core: CoreClientLike, cmd: SlashCommand): Promise<void> {
  state.input = '';
  state.cursor = 0;
  state.slashIndex = 0;
  switch (cmd.action) {
    case 'open-model-picker':
      openPicker(state, 'model');
      void fetchModels(state, core);
      break;
    case 'open-provider-picker':
      openPicker(state, 'provider');
      break;
    case 'open-effort-picker':
      openPicker(state, 'effort');
      break;
    case 'open-lang-picker':
      openPicker(state, 'lang');
      break;
    case 'show-subagents':
      await openSubagents(state, core);
      break;
    case 'cycle-mode':
      await applyMode(state, core, nextMode(state.mode));
      break;
    case 'new-session': {
      try {
        const r = await core.request('new_session', {});
        state.sessionId = String(r?.session_id ?? '');
      } catch {
        state.sessionId = '';
      }
      state.messages = [];
      state.scroll.end();
      state.messages.push({ role: 'system', text: 'เริ่มแชตใหม่แล้ว (แชตก่อนหน้าอยู่ในไฟล์ประวัติบนเครื่อง)' });
      break;
    }
    case 'show-tools': {
      try {
        const r = await core.request('tools', { mode: state.mode });
        const names: string[] = Array.isArray(r?.tools) ? r.tools.map(String) : [];
        state.messages.push({
          role: 'system',
          text: `เครื่องมือในโหมดปัจจุบัน (${names.length} รายการ): ${names.join(', ')}`,
        });
      } catch (e) {
        state.messages.push({ role: 'system', text: `ดูรายการเครื่องมือไม่สำเร็จ: ${String(e)}` });
      }
      break;
    }
    case 'doctor': {
      try {
        const r = await core.request('doctor', {});
        state.messages.push({ role: 'system', text: formatDoctor(r) });
      } catch (e) {
        state.messages.push({ role: 'system', text: `ตรวจระบบไม่สำเร็จ: ${String(e)}` });
      }
      break;
    }
    case 'help':
      state.overlay = 'help';
      break;
    case 'clear':
      state.messages = [];
      break;
    case 'quit':
      state.shouldQuit = true;
      break;
  }
}

async function choosePickerItem(state: UiState, core: CoreClientLike): Promise<void> {
  if (!state.picker) return;
  const items = pickerItems(state);
  const item = items[state.picker.index];
  const kind = state.picker.kind;
  state.picker = null;
  if (!item) return;
  if (kind === 'provider') {
    state.provider = item.label;
    state.model = '';
    state.models = [];
    state.closedModel = false;
    state.effortSupported = null;
    await fetchModels(state, core);
  } else if (kind === 'model') {
    state.model = item.label;
    await validateSelection(state, core);
  } else if (kind === 'lang') {
    state.lang = item.label.startsWith('English') ? 'en' : 'th';
  } else if (kind === 'effort') {
    if (state.effortSupported === false) {
      state.notice = strings(state.lang).effortUnsupported(state.model || '-', state.effort);
      return;
    }
    state.effort = item.label;
  }
}

function insertText(state: UiState, text: string): void {
  const before = state.input.slice(0, state.cursor);
  const after = state.input.slice(state.cursor);
  state.input = before + text + after;
  state.cursor = before.length + text.length;
  state.slashIndex = 0;
}

export async function handleKey(state: UiState, key: KeyEvent, core: CoreClientLike): Promise<void> {
  if (state.shouldQuit) return;

  // คลิกเมาส์ที่ปุ่ม ok understood
  if (key.type === 'mouse') {
    const r = state.warningRect;
    if (
      state.overlay === 'warning' && r &&
      key.x >= r.x && key.x < r.x + r.width && key.y >= r.y && key.y < r.y + r.height
    ) {
      ackWarning(state);
    }
    return;
  }

  // คำเตือนโมเดลปิด: ต้องกดรับทราบเท่านั้น (Enter หรือคลิกปุ่ม)
  if (state.overlay === 'warning') {
    if (key.type === 'enter') ackWarning(state);
    return;
  }

  // แจ้งเตือนชั่วคราว (เช่น effort ไม่รองรับ): กดปุ่มใดก็ได้เพื่อปิด
  if (state.notice) {
    if (key.type === 'enter' || key.type === 'esc' || key.type === 'char' || key.type === 'tab') {
      state.notice = null;
      return;
    }
  }

  // ยืนยันอันตราย (ลบ/push/อัปโหลด/ติดตั้ง ฯลฯ)
  if (state.overlay === 'confirm' && state.pendingConfirm) {
    const id = state.pendingConfirm.id;
    if (key.type === 'enter' || (key.type === 'char' && (key.ch === 'y' || key.ch === 'Y'))) {
      core.respond(id, { confirm: true });
      state.pendingConfirm = null;
      state.overlay = 'none';
    } else if (key.type === 'esc' || (key.type === 'char' && (key.ch === 'n' || key.ch === 'N'))) {
      core.respond(id, { confirm: false });
      state.pendingConfirm = null;
      state.overlay = 'none';
    }
    return;
  }

  // คำถามจาก ask_user ของโมเดล
  if (state.overlay === 'ask' && state.pendingAsk) {
    if (key.type === 'enter') {
      core.respond(state.pendingAsk.id, { answer: state.askBuffer });
      state.pendingAsk = null;
      state.askBuffer = '';
      state.overlay = 'none';
    } else if (key.type === 'esc') {
      core.respond(state.pendingAsk.id, { answer: '' });
      state.pendingAsk = null;
      state.askBuffer = '';
      state.overlay = 'none';
    } else if (key.type === 'backspace') {
      state.askBuffer = [...state.askBuffer].slice(0, -1).join('');
    } else if (key.type === 'char') {
      state.askBuffer += key.ch;
    }
    return;
  }

  // ถามงานสำหรับ ALT+F เมื่อช่องพิมพ์ว่าง
  if (state.overlay === 'localask') {
    if (key.type === 'enter') {
      const task = state.askBuffer.trim();
      state.askBuffer = '';
      state.overlay = 'none';
      if (task) sendChat(state, core, task, true);
    } else if (key.type === 'esc') {
      state.askBuffer = '';
      state.overlay = 'none';
    } else if (key.type === 'backspace') {
      state.askBuffer = [...state.askBuffer].slice(0, -1).join('');
    } else if (key.type === 'char') {
      state.askBuffer += key.ch;
    }
    return;
  }

  if (state.overlay === 'subagents') {
    if (key.type === 'esc' || key.type === 'enter') state.overlay = 'none';
    else if (key.type === 'char' && (key.ch === 'r' || key.ch === 'R')) await fetchSubagents(state, core);
    return;
  }

  if (state.overlay === 'help') {
    if (key.type === 'esc' || key.type === 'enter') state.overlay = 'none';
    else if (key.type === 'up') state.helpScroll = Math.max(0, state.helpScroll - 3);
    else if (key.type === 'down') state.helpScroll += 3;
    else if (key.type === 'pageup') state.helpScroll = Math.max(0, state.helpScroll - 10);
    else if (key.type === 'pagedown') state.helpScroll += 10;
    else if (key.type === 'home') state.helpScroll = 0;
    else if (key.type === 'end') state.helpScroll += 50;
    return;
  }

  // ตัวเลือก provider/model/effort
  if (state.picker) {
    const items = pickerItems(state);
    const move = (d: number) => {
      if (items.length === 0) return;
      state.picker!.index = ((state.picker!.index + d) % items.length + items.length) % items.length;
    };
    if (key.type === 'esc') {
      state.picker = null;
    } else if (key.type === 'up' || (key.type === 'char' && key.ch === 'k')) {
      move(-1);
    } else if (key.type === 'down' || key.type === 'tab' || (key.type === 'char' && key.ch === 'j')) {
      move(1);
    } else if (key.type === 'enter') {
      await choosePickerItem(state, core);
    } else if (key.type === 'alt') {
      state.picker = null;
      await handleAltKey(state, key.ch, core);
    }
    return;
  }

  // เมนู slash
  if (slashMenuOpen(state.input)) {
    const cmds = filterCommands(state.input);
    if (key.type === 'up') {
      state.slashIndex = cmds.length ? (state.slashIndex - 1 + cmds.length) % cmds.length : 0;
      return;
    }
    if (key.type === 'down') {
      state.slashIndex = cmds.length ? (state.slashIndex + 1) % cmds.length : 0;
      return;
    }
    if (key.type === 'enter') {
      const chosen = cmds[state.slashIndex] ?? parseSlashCommand(state.input);
      if (chosen) {
        await executeSlash(state, core, chosen);
        return;
      }
      // ไม่ตรงคำสั่งใดเลย: ปล่อยให้ส่งเป็นข้อความแชตตามปกติ
    }
    if (key.type === 'esc') {
      state.input = '';
      state.cursor = 0;
      return;
    }
  }

  switch (key.type) {
    case 'tab':
      await applyMode(state, core, nextMode(state.mode));
      return;
    case 'shift-tab':
      await applyMode(state, core, prevMode(state.mode));
      return;
    case 'ctrl-c':
      if (state.busy) core.cancel();
      else state.shouldQuit = true;
      return;
    case 'esc':
      if (state.busy) {
        core.cancel();
        state.notice = 'หยุดงานที่กำลังทำอยู่…';
      } else {
        state.input = '';
        state.cursor = 0;
      }
      return;
    case 'home':
      state.scroll.home();
      return;
    case 'end':
      state.scroll.end();
      return;
    case 'pageup':
      state.scroll.pageUp();
      return;
    case 'pagedown':
      state.scroll.pageDown();
      return;
    case 'up':
      state.scroll.lineUp(3);
      return;
    case 'down':
      state.scroll.lineDown(3);
      return;
    case 'left':
      state.cursor = Math.max(0, state.cursor - 1);
      return;
    case 'right':
      state.cursor = Math.min(state.input.length, state.cursor + 1);
      return;
    case 'backspace': {
      if (state.cursor > 0) {
        state.input = state.input.slice(0, state.cursor - 1) + state.input.slice(state.cursor);
        state.cursor -= 1;
        state.slashIndex = 0;
      }
      return;
    }
    case 'delete': {
      if (state.cursor < state.input.length) {
        state.input = state.input.slice(0, state.cursor) + state.input.slice(state.cursor + 1);
      }
      return;
    }
    case 'alt':
      await handleAltKey(state, key.ch, core);
      return;
    case 'enter': {
      const text = state.input;
      state.input = '';
      state.cursor = 0;
      const cmd = parseSlashCommand(text);
      if (cmd && !text.includes(' ')) {
        await executeSlash(state, core, cmd);
      } else if (text.trim()) {
        sendChat(state, core, text, false);
      }
      return;
    }
    case 'char':
      insertText(state, key.ch);
      return;
    default:
      return;
  }
}

async function handleAltKey(state: UiState, chRaw: string, core: CoreClientLike): Promise<void> {
  const ch = chRaw.toLowerCase();
  if (ch === 'j') {
    openPicker(state, 'provider');
  } else if (ch === 'm') {
    openPicker(state, 'model');
    void fetchModels(state, core);
  } else if (ch === 'x') {
    openPicker(state, 'effort');
  } else if (ch === 'f') {
    altF(state, core);
  } else if (ch === 'a') {
    await openSubagents(state, core);
  }
}

export function handleCoreEvent(state: UiState, ev: any): void {
  if (!ev || typeof ev !== 'object') return;
  switch (ev.type) {
    case 'token': {
      const text = String(ev.text ?? '');
      if (state.streamingIndex < 0) {
        state.messages.push({ role: 'assistant', text: '' });
        state.streamingIndex = state.messages.length - 1;
      }
      state.messages[state.streamingIndex].text += text;
      break;
    }
    case 'tool_start': {
      state.streamingIndex = -1;
      const args = ev.args ? JSON.stringify(ev.args) : '';
      state.messages.push({ role: 'system', text: `[เครื่องมือ] ${ev.name ?? ''} ${args}`.trim() });
      break;
    }
    case 'tool_result': {
      state.messages.push({ role: 'tool', text: `[ผล ${ev.name ?? ''}] ${String(ev.result ?? '')}` });
      break;
    }
    case 'step':
      state.stepInfo = `รอบ ${ev.step ?? ''}/${ev.max_steps ?? ''} · ${ev.provider ?? ''}:${ev.model ?? ''}`;
      break;
    case 'done': {
      state.busy = false;
      if (typeof ev.session_id === 'string') state.sessionId = ev.session_id;
      const finalText = typeof ev.text === 'string' ? ev.text : '';
      if (state.streamingIndex >= 0) {
        if (!state.messages[state.streamingIndex].text && finalText) {
          state.messages[state.streamingIndex].text = finalText;
        }
      } else if (finalText) {
        state.messages.push({ role: 'assistant', text: finalText });
      }
      state.streamingIndex = -1;
      state.stepInfo = '';
      break;
    }
    case 'error':
      state.busy = false;
      state.streamingIndex = -1;
      state.stepInfo = '';
      state.messages.push({ role: 'system', text: `ผิดพลาด: ${String(ev.message ?? 'ไม่ทราบสาเหตุ')}` });
      break;
    case 'confirm_request':
      state.pendingConfirm = { id: String(ev.id ?? ''), prompt: String(ev.prompt ?? '') };
      state.overlay = 'confirm';
      break;
    case 'ask_request':
      state.pendingAsk = { id: String(ev.id ?? ''), question: String(ev.question ?? '') };
      state.askBuffer = '';
      state.overlay = 'ask';
      break;
    default:
      break;
  }
}

export { WARNING_BUTTON_LABEL };
