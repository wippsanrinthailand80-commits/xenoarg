import { filterCommands, slashMenuOpen } from './menu';
import { HELP_LINES, pickerItems, type UiState } from './appLogic';
import { modeInfo, BOLD, DIM, RESET, THEME } from './theme';
import { stringWidth, truncateToWidth, wrapText } from './wrap';
import { CLOSED_WARNING_TEXT, warningButtonRect } from './warning';

export function stripAnsi(s: string): string {
  // eslint-disable-next-line no-control-regex
  return s.replace(/\x1b\[[0-9;]*m/g, '');
}

function visibleWidth(s: string): number {
  return stringWidth(stripAnsi(s));
}

function padRightVisible(s: string, width: number): string {
  const w = visibleWidth(s);
  if (w >= width) return truncateToWidth(stripAnsi(s), width, '');
  return s + ' '.repeat(width - w);
}

function sliceVisible(s: string, start: number, len: number): string {
  const plain = stripAnsi(s);
  let out = '';
  let w = 0;
  for (const ch of plain) {
    const cw = stringWidth(ch);
    if (w >= start && w < start + len) out += ch;
    w += cw;
    if (w >= start + len) break;
  }
  return out;
}

const ROLE_PREFIX: Record<string, { prefix: string; color: string }> = {
  user: { prefix: '> ', color: '\x1b[96m' },
  assistant: { prefix: '  ', color: '' },
  system: { prefix: '* ', color: '\x1b[2;37m' },
  tool: { prefix: '->', color: '\x1b[93m' },
  subagent: { prefix: '@ ', color: '\x1b[35m' },
};

function messageLines(state: UiState, width: number): string[] {
  const out: string[] = [];
  const pushBlock = (text: string, prefix: string, color: string) => {
    const pw = stringWidth(prefix);
    const wrapped = wrapText(text, Math.max(5, width - pw));
    wrapped.forEach((line, idx) => {
      const p = idx === 0 ? `${color}${prefix}${RESET}` : ' '.repeat(pw);
      out.push(p + line);
    });
    out.push('');
  };
  if (state.messages.length === 0) {
    out.push(
      `${THEME.accent}${BOLD}  XENOARG${RESET} พร้อมช่วยเขียนโค้ดบนมือถือของคุณ`,
      '  พิมพ์งานที่อยากให้ทำแล้วกด Enter · พิมพ์ /help ดูคำสั่งทั้งหมด',
      '  Tab สลับโหมด · ALT+J เลือก provider · ALT+M เลือกโมเดล · ALT+F ส่งงานให้ subagent',
      '',
    );
    if (!state.provider) {
      out.push('  ยังไม่ได้เลือก provider/โมเดล — กด ALT+J หรือพิมพ์ /provider เพื่อเริ่ม');
      out.push('');
    }
  }
  for (const msg of state.messages) {
    const style = ROLE_PREFIX[msg.role] ?? ROLE_PREFIX.assistant;
    pushBlock(msg.text, style.prefix, style.color);
  }
  return out;
}

function boxLines(title: string, body: string[], innerWidth: number): string[] {
  const border = (l: string, r: string, fill = '─') => `${l}${fill.repeat(innerWidth + 2)}${r}`;
  const lines: string[] = [];
  lines.push(`${THEME.muted}${border('╭', '╮')}${RESET}`);
  if (title) {
    lines.push(`${THEME.muted}│${RESET} ${BOLD}${title}${RESET}${' '.repeat(Math.max(0, innerWidth - stringWidth(title) - 1))} ${THEME.muted}│${RESET}`);
    lines.push(`${THEME.muted}│${RESET} ${'─'.repeat(innerWidth)} ${THEME.muted}│${RESET}`);
  }
  for (const b of body) {
    const plain = stripAnsi(b);
    const vis = stringWidth(plain);
    const pad = Math.max(0, innerWidth - vis);
    lines.push(`${THEME.muted}│${RESET} ${b}${' '.repeat(pad)} ${THEME.muted}│${RESET}`);
  }
  lines.push(`${THEME.muted}${border('╰', '╯')}${RESET}`);
  return lines;
}

function drawOverlay(lines: string[], overlay: string[], width: number, height: number): string[] {
  if (overlay.length === 0 || overlay.length >= height || width < 8) return lines;
  const boxW = Math.max(...overlay.map((l) => visibleWidth(l)));
  const boxH = overlay.length;
  const x = Math.max(0, Math.floor((width - boxW) / 2));
  const y = Math.max(0, Math.floor((height - boxH) / 2));
  const out = [...lines];
  for (let i = 0; i < boxH; i++) {
    const yy = y + i;
    if (yy < 0 || yy >= out.length) continue;
    const left = sliceVisible(out[yy], 0, x).padEnd(x, ' ');
    const rightStart = x + boxW;
    const right = sliceVisible(out[yy], rightStart, Math.max(0, width - rightStart));
    out[yy] = `${THEME.bg}${left}${RESET}${overlay[i]}${right}${RESET}`;
  }
  return out;
}

export function renderFrame(state: UiState): string {
  const width = Math.max(12, state.width);
  const height = Math.max(8, state.height);
  const info = modeInfo(state.mode);

  // ส่วนล่าง: เมนู slash + ช่องพิมพ์ + สถานะ
  const showSlash = slashMenuOpen(state.input) && !state.picker && state.overlay === 'none';
  const cmds = showSlash ? filterCommands(state.input) : [];
  const slashRows = showSlash ? Math.min(Math.max(1, cmds.length), 6) : 0;
  const noticeRows = state.notice ? 1 : 0;
  const bottomRows = slashRows + 2 + 1; // เส้นคั่น + ช่องพิมพ์ + แถบสถานะ
  const headerRows = 1 + noticeRows;
  const chatRows = Math.max(1, height - headerRows - bottomRows);

  state.scroll.setViewport(chatRows);
  const allLines = messageLines(state, width);
  state.scroll.setTotalLines(allLines.length);
  const range = state.scroll.visibleRange();
  const chat: string[] = [];
  for (let i = range.start; i < range.end; i++) chat.push(allLines[i] ?? '');
  while (chat.length < chatRows) chat.push('');

  // หัวจอ
  const sessionShort = state.sessionId ? state.sessionId.slice(-8) : 'session ใหม่';
  const leftTitle = ` ${BOLD}${info.color}XENOARG${RESET}${DIM} · ${sessionShort}${RESET}`;
  const rightTitle = `${DIM}Tab สลับโหมด · / คำสั่ง${RESET} `;
  const titlePlainW = visibleWidth(leftTitle) + visibleWidth(rightTitle);
  const header = padRightVisible(leftTitle, Math.max(0, width - visibleWidth(rightTitle))) + rightTitle;
  void titlePlainW;

  const frames: string[] = [truncateToWidth(stripAnsi(header) === header ? header : header, width, '')];
  // header อาจมี ANSI เกินความกว้างที่มองเห็น: ตัดด้วยจำนวนที่มองเห็นแบบหยาบ
  frames[0] = visibleWidth(header) > width ? truncateToWidth(stripAnsi(header), width, '') : header;

  if (state.notice) {
    frames.push(padRightVisible(`${THEME.warn} ${truncateToWidth(state.notice, width - 2, '')}${RESET}`, width));
  }
  frames.push(...chat);

  // เมนู slash
  if (showSlash) {
    if (cmds.length === 0) {
      frames.push(`${THEME.muted}  ไม่มีคำสั่งที่ตรง${RESET}`);
    } else {
      for (let i = 0; i < slashRows; i++) {
        const c = cmds[i];
        const selected = i === state.slashIndex;
        const marker = selected ? '›' : ' ';
        const line = ` ${marker} ${c.name.padEnd(11)} ${c.description}`;
        frames.push(
          selected
            ? `${info.color}${BOLD}${truncateToWidth(stripAnsi(line), width, '')}${RESET}`
            : `${DIM}${truncateToWidth(stripAnsi(line), width, '')}${RESET}`,
        );
      }
    }
  }

  // เส้นคั่น + ช่องพิมพ์ (คอร์เซอร์จำลองด้วยบล็อก)
  frames.push(`${THEME.muted}${'─'.repeat(width)}${RESET}`);
  const inputText = state.input;
  const cursorChar = inputText[state.cursor] ?? ' ';
  const beforeCursor = inputText.slice(0, state.cursor);
  const afterCursor = inputText.slice(state.cursor + 1);
  const promptStr = `${info.color}>${RESET} `;
  const avail = Math.max(1, width - 3);
  let shownBefore = beforeCursor;
  let shownAfter = afterCursor;
  const totalW = stringWidth(beforeCursor) + Math.max(1, stringWidth(cursorChar)) + stringWidth(afterCursor);
  if (totalW > avail) {
    // เลื่อนหน้าต่างให้เห็นรอบคอร์เซอร์
    const half = Math.floor(avail / 2);
    let b = beforeCursor;
    let a = cursorChar + afterCursor;
    while (stringWidth(b) > half) b = [...b].slice(1).join('');
    while (stringWidth(b) + stringWidth(a) > avail) a = [...a].slice(0, -1).join('');
    shownBefore = b;
    shownAfter = a.slice(Math.max(1, stringWidth(cursorChar)) ? [...a][0] === cursorChar ? 1 : 0 : 0);
    // กรณีตัดง่าย: แสดงตั้งแต่คอร์เซอร์เป็นต้นไปพอให้ไม่ยาวเกิน
    if (stringWidth(shownBefore) + 1 + stringWidth(shownAfter) > avail) {
      shownBefore = '';
      shownAfter = afterCursor;
    }
  }
  const inputLine = `${promptStr}${shownBefore}\x1b[7m${cursorChar}${RESET}${shownAfter}`;
  frames.push(padRightVisible(inputLine, width));

  // แถบสถานะ (แสดงตลอด: โหมด, provider, โมเดล, effort)
  const statusText = ` ${info.name} · ${state.provider || '-'} · ${state.model || 'ยังไม่เลือกโมเดล'} · effort:${state.effort}${state.busy ? ' ● กำลังทำงาน (Esc หยุด)' : ''}${state.stepInfo ? ` · ${state.stepInfo}` : ''}`;
  const statusPlain = truncateToWidth(statusText, width, '');
  const statusPad = ' '.repeat(Math.max(0, width - stringWidth(statusPlain)));
  frames.push(`${info.bg}\x1b[97m${BOLD}${statusPlain}${statusPad}${RESET}`);

  let finalLines = frames.slice(0, height);
  while (finalLines.length < height) finalLines.splice(finalLines.length - 1, 0, '');
  if (finalLines.length > height) finalLines = finalLines.slice(0, height);

  // ---- โอเวอร์เลย์ ----
  const preferredBoxW = Math.max(16, Math.min(width - 4, Math.floor(width * 0.86)));
  const innerW = Math.max(10, preferredBoxW - 4);

  if (state.overlay === 'warning') {
    const bodyText = wrapText(CLOSED_WARNING_TEXT, innerW);
    const label = '[ ok understood ]';
    const blank = '';
    const btnLinePlain = ' '.repeat(Math.max(0, innerW - label.length)) + label;
    const body = [...bodyText, blank, `${info.color}${BOLD}${btnLinePlain}${RESET}`];
    const box = boxLines('คำเตือน: โมเดลปิด', body, innerW);
    const boxW = Math.max(...box.map((l) => visibleWidth(l)));
    const boxH = box.length;
    const bx = Math.max(0, Math.floor((width - boxW) / 2));
    const by = Math.max(0, Math.floor((height - boxH) / 2));
    state.warningRect = warningButtonRect(bx, by, boxW, boxH);
    finalLines = drawOverlay(finalLines, box, width, height);
  } else if (state.overlay === 'help') {
    const allBody = HELP_LINES.flatMap((l) => wrapText(l, innerW));
    // กรอบสูงได้มากสุด height-1 (ขอบ 2 + หัวข้อ 2): แสดงเท่าที่พอดีจอ ที่เหลือเลื่อนด้วย ↑↓
    const maxBody = Math.max(1, height - 6);
    const maxStart = Math.max(0, allBody.length - maxBody);
    if (state.helpScroll > maxStart) state.helpScroll = maxStart;
    if (state.helpScroll < 0) state.helpScroll = 0;
    const start = state.helpScroll;
    const end = Math.min(allBody.length, start + maxBody);
    const body = allBody.slice(start, end);
    if (end < allBody.length) body.push('(เลื่อนด้วย ↑↓ ดูต่อ)');
    finalLines = drawOverlay(finalLines, boxLines('วิธีใช้งาน Xenoarg', body, innerW), width, height);
  } else if (state.overlay === 'confirm' && state.pendingConfirm) {
    const body = [
      ...wrapText(state.pendingConfirm.prompt, innerW),
      '',
      '[y] อนุญาต    [n] ไม่อนุญาต',
    ];
    finalLines = drawOverlay(finalLines, boxLines('ต้องยืนยันก่อน', body, innerW), width, height);
  } else if (state.overlay === 'ask' && state.pendingAsk) {
    const body = [...wrapText(state.pendingAsk.question, innerW), '', `> ${state.askBuffer}`, 'Enter ตอบ · Esc ข้าม'];
    finalLines = drawOverlay(finalLines, boxLines('คำถามจากโมเดล', body, innerW), width, height);
  } else if (state.overlay === 'localask') {
    const body = ['จะให้ subagent ทำอะไร? พิมพ์งานแล้วกด Enter (Esc ยกเลิก)', '', `> ${state.askBuffer}`];
    finalLines = drawOverlay(finalLines, boxLines('งาน subagent', body, innerW), width, height);
  } else if (state.picker) {
    const items = pickerItems(state);
    const title =
      state.picker.kind === 'provider'
        ? 'เลือก provider (ALT+J)'
        : state.picker.kind === 'model'
          ? `เลือกโมเดลของ ${state.provider}${state.modelsLoading ? ' (กำลังโหลด…)' : ''}`
          : 'ปรับ effort (ALT+X)';
    let body: string[];
    if (items.length === 0) {
      body = [state.modelsLoading ? 'กำลังโหลดรายการ…' : 'ไม่มีรายการ — ตรวจสอบ provider/เครือข่าย (ALT+J)'];
    } else {
      const maxShow = 10;
      let start = Math.max(0, Math.min(state.picker.index - Math.floor(maxShow / 2), items.length - maxShow));
      if (items.length <= maxShow) start = 0;
      body = [];
      for (let i = start; i < Math.min(items.length, start + maxShow); i++) {
        const it = items[i];
        const selected = i === state.picker.index;
        const marker = selected ? '›' : ' ';
        const line = `${marker} ${it.label}${it.hint ? `  (${it.hint})` : ''}`;
        body.push(
          selected
            ? `${info.color}${BOLD}${truncateToWidth(line, innerW, '')}${RESET}`
            : truncateToWidth(line, innerW, ''),
        );
      }
      if (items.length > maxShow) body.push(`${DIM}(เลือก ${state.picker.index + 1}/${items.length})${RESET}`);
    }
    body.push('', `${DIM}↑↓ เลือก · Enter ยืนยัน · Esc ปิด${RESET}`);
    finalLines = drawOverlay(finalLines, boxLines(title, body, innerW), width, height);
  }

  return `${finalLines.join('\r\n')}`;
}
