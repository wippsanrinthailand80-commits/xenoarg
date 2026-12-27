#!/usr/bin/env node
import { CoreClient } from './coreClient';
import { KeyDecoder } from './keys';
import {
  createInitialState,
  fetchModels,
  handleCoreEvent,
  handleKey,
  validateSelection,
  type UiState,
} from './appLogic';
import { renderFrame } from './render';
import { normalizeLang } from './i18n';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

function langFilePath(): string {
  const home = process.env.XENOARG_HOME || join(process.env.HOME || '.', '.xenoarg');
  return join(home, 'ui-lang.json');
}

function loadSavedLang(): string | null {
  try {
    const p = langFilePath();
    if (!existsSync(p)) return null;
    const v = JSON.parse(readFileSync(p, 'utf-8'));
    return normalizeLang(v?.lang);
  } catch {
    return null;
  }
}

function saveLang(lang: string): void {
  try {
    const p = langFilePath();
    mkdirSync(join(p, '..'), { recursive: true });
    writeFileSync(p, JSON.stringify({ lang }));
  } catch {
    /* บันทึกภาษาไม่ได้ไม่ควรทำให้โปรแกรมพัง */
  }
}

const ALT_ENTER = '\x1b[?1049h'; // alternate screen
const ALT_LEAVE = '\x1b[?1049l';
const MOUSE_ON = '\x1b[?1000h\x1b[?1006h';
const MOUSE_OFF = '\x1b[?1000l\x1b[?1006l';
const HIDE_CURSOR = '\x1b[?25l';
const SHOW_CURSOR = '\x1b[?25h';

async function main(): Promise<number> {
  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    process.stderr.write(
      'Xenoarg UI ต้องการเทอร์มินัลแบบโต้ตอบ (เปิดใน Termux/proot ผ่านคำสั่ง xenoarg)\n' +
        'ถ้าไม่มีจอ ใช้คำสั่งแบบไม่เปิด UI ได้ เช่น: xenoarg chat "..." หรือ xenoarg repl\n',
    );
    return 2;
  }

  const coreBin = process.env.XENOARG_CORE_BIN || 'xenoarg';
  const core = new CoreClient(coreBin);
  const state: UiState = createInitialState();
  state.width = process.stdout.columns || 80;
  state.height = process.stdout.rows || 24;

  let cleaned = false;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    try {
      process.stdin.setRawMode(false);
    } catch {
      /* ignore */
    }
    process.stdout.write(`${MOUSE_OFF}${SHOW_CURSOR}${ALT_LEAVE}`);
    core.close();
  };

  const render = () => {
    if (cleaned) return;
    state.width = process.stdout.columns || state.width;
    state.height = process.stdout.rows || state.height;
    const frame = renderFrame(state);
    process.stdout.write(`\x1b[H${frame}\x1b[0m`);
  };

  core.on('event', (ev: any) => {
    handleCoreEvent(state, ev);
    render();
  });
  core.on('fatal', (err: Error) => {
    state.messages.push({ role: 'system', text: `เปิดแกน Xenoarg (${coreBin}) ไม่ได้: ${err.message} — ตรวจว่าไฟล์ xenoarg อยู่ใน PATH หรือติดตั้งด้วย install.sh` });
    render();
  });
  core.on('exit', (code: number | null) => {
    if (!state.shouldQuit) {
      state.messages.push({ role: 'system', text: `แกนโปรแกรมปิดตัวลง (exit ${code ?? '-'}) กด Ctrl+C/Esc หรือปิดเทอร์มินัล` });
      render();
    }
  });

  // สถานะเริ่มต้นจากแกน
  try {
    const st = await core.request('state', {});
    if (st) {
      if (typeof st.mode === 'string') state.mode = st.mode;
      if (typeof st.provider === 'string') state.provider = st.provider;
      if (typeof st.model === 'string') state.model = st.model;
      if (typeof st.effort === 'string') state.effort = st.effort;
      if (typeof st.lang === 'string') state.lang = normalizeLang(st.lang);
      if (Array.isArray(st.providers)) state.providers = st.providers;
      if (typeof st.session_id === 'string') state.sessionId = st.session_id;
    }
  } catch {
    /* แสดงข้อความผิดพลาดใน welcome อยู่แล้ว */
  }

  const savedLang = loadSavedLang();
  if (savedLang) state.lang = normalizeLang(savedLang);
  let lastSavedLang = state.lang;

  process.stdout.write(`${ALT_ENTER}${MOUSE_ON}${HIDE_CURSOR}`);
  process.stdin.setRawMode(true);
  process.stdin.resume();

  const decoder = new KeyDecoder();
  let chain: Promise<void> = Promise.resolve();
  let escTimer: NodeJS.Timeout | null = null;

  const enqueue = (fn: () => Promise<void> | void) => {
    chain = chain.then(async () => {
      await fn();
      if (state.lang !== lastSavedLang) {
        lastSavedLang = state.lang;
        saveLang(state.lang);
      }
      render();
      if (state.shouldQuit) cleanup();
    }).catch(() => {
      render();
    });
  };

  process.stdin.on('data', (chunk: Buffer) => {
    if (cleaned) return;
    const events = decoder.feed(chunk as Buffer);
    if (events.length > 0) {
      if (escTimer) {
        clearTimeout(escTimer);
        escTimer = null;
      }
      for (const ev of events) {
        enqueue(() => handleKey(state, ev, core));
      }
    } else if (escTimer === null) {
      // อาจค้าง ESC เดี่ยว ๆ เพื่อรอ Alt+ตัวอักษร: ถ้าไม่มีอะไรตามมาใน 60ms ให้ถือเป็น Esc
      escTimer = setTimeout(() => {
        escTimer = null;
        for (const ev of decoder.flush()) {
          enqueue(() => handleKey(state, ev, core));
        }
      }, 60);
    }
  });

  process.stdout.on('resize', render);
  process.on('SIGINT', () => {
    if (state.busy) {
      core.cancel();
      render();
    } else {
      state.shouldQuit = true;
      cleanup();
      process.exit(0);
    }
  });
  process.on('SIGTERM', () => {
    cleanup();
    process.exit(0);
  });

  render();
  if (state.provider && !state.model) {
    void fetchModels(state, core).then(() => {
      if (!state.model && state.models.length > 0) {
        state.model = state.models[0];
      }
      void validateSelection(state, core).then(render);
      render();
    });
  }

  // รอจนผู้ใช้สั่งออก
  await new Promise<void>((resolve) => {
    const timer = setInterval(() => {
      if (state.shouldQuit || cleaned) {
        clearInterval(timer);
        resolve();
      }
    }, 100);
  });
  cleanup();
  return 0;
}

main()
  .then((code) => process.exit(code))
  .catch((err) => {
    process.stderr.write(`Xenoarg UI พัง: ${err instanceof Error ? err.message : String(err)}\n`);
    process.exit(1);
  });
