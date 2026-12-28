import { filterCommands, slashMenuOpen } from './menu';
import { pickerItems, type UiState } from './appLogic';
import { strings } from './i18n';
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

function messageLines(state: UiState, width: number): string[] {
  const out: string[] = [];
  const t = strings(state.lang);
  // สไตล์ข้อความแบบ OpenCode: ผู้ใช้เป็นบล็อกพื้นหลังเทามีแถบสีซ้าย, assistant โล่ง ๆ, system/tool ตัวจาง
  const pushBlock = (text: string, role: string) => {
    if (role === 'user') {
      const inner = Math.max(5, width - 2);
      for (const line of wrapText(text, inner)) {
        const pad = ' '.repeat(Math.max(0, inner - stringWidth(line)));
        out.push(`${THEME.accent}│${RESET} \x1b[48;5;236m${line}${pad}${RESET}`);
      }
    } else if (role === 'assistant') {
      for (const line of wrapText(text, width)) out.push(line);
    } else if (role === 'subagent') {
      const pw = 2;
      wrapText(text, Math.max(5, width - pw)).forEach((line, idx) => {
        out.push(`${idx === 0 ? '\x1b[35m@ ${RESET}' : ' '.repeat(pw)}${line}`);
      });
    } else {
      const prefix = role === 'tool' ? '↳ ' : '· ';
      const pw = stringWidth(prefix);
      wrapText(text, Math.max(5, width - pw)).forEach((line, idx) => {
        out.push(`${idx === 0 ? `${DIM}${prefix}${RESET}` : ' '.repeat(pw)}${DIM}${line}${RESET}`);
      });
    }
    out.push('');
  };
  if (state.messages.length === 0) {
    // พันบรรทัดต้อนรับให้พอดีจอเสมอ (เดิมบรรทัดยาวกว่าจอแคบทำให้เฟรมเลื่อนตั้งแต่เปิดโปรแกรม)
    const welcomePlain = [`  ▣ XENOARG ${t.welcome1}`, `  ${t.welcome2}`, `  ${t.welcome3}`];
    welcomePlain.forEach((wl, li) => {
      wrapText(wl, width).forEach((seg, si) => {
        out.push(li === 0 && si === 0 ? `${THEME.accent}${BOLD}${seg}${RESET}` : seg);
      });
    });
    out.push('');
    if (!state.provider) {
      wrapText(`  ${t.noProvider}`, width).forEach((seg) => out.push(seg));
      out.push('');
    }
  }
  for (const msg of state.messages) {
    pushBlock(msg.text, msg.role);
  }
  return out;
}

function sidebarLines(state: UiState, t: ReturnType<typeof strings>, modeName: string, rows: number, innerW: number): string[] {
  const toolCount = state.messages.filter((m) => m.role === 'tool').length;
  const raw = [
    `${BOLD}${t.sidebarTitle}${RESET}`,
    '',
    `${DIM}${t.sidebarMode}${RESET}  ${modeName}`,
    `${DIM}provider${RESET}  ${state.provider || '-'}`,
    `${DIM}${t.sidebarModel}${RESET}  ${state.model || t.noModel}`,
    `${DIM}effort${RESET}  ${state.effort}`,
    '',
    `${DIM}${t.sidebarSession}${RESET}  ${state.sessionId ? state.sessionId.slice(-8) : '-'}`,
    `${DIM}${t.sidebarTools}${RESET}  ${toolCount}`,
    `${DIM}${t.sidebarStatus}${RESET}  ${state.busy ? `● ${t.working}` : t.ready}`,
  ];
  const lines = raw.map((l) => (visibleWidth(l) > innerW ? truncateToWidth(stripAnsi(l), innerW, '') : padRightVisible(l, innerW)));
  while (lines.length < rows) lines.push(' '.repeat(innerW));
  return lines.slice(0, rows);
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
  // เว้นขอบขวาไว้ 1 ช่องเสมอ: บรรทัดที่กว้างพอดีจอเป๊ะ ๆ จะทำให้เทอร์มินัล wrap+เลื่อนจอทุกเฟรม
  // (เห็นเป็นเส้น ───── วิ่งซ้ำตลอดเวลาที่ AI ทำงาน บน Termux/proot)
  const width = Math.max(12, state.width - 1);
  const height = Math.max(8, state.height);
  const info = modeInfo(state.mode);
  const t = strings(state.lang);

  // ส่วนล่าง: เมนู slash + กล่องพิมพ์ + แถบสถานะ (แถบข้างเฉพาะจอกว้าง สไตล์ OpenCode)
  const sidebarOn = width >= 100 && height >= 18;
  const sidebarW = 29;
  const chatW = sidebarOn ? width - sidebarW - 1 : width;
  const showSlash = slashMenuOpen(state.input) && !state.picker && state.overlay === 'none';
  const cmds = showSlash ? filterCommands(state.input) : [];
  const slashRows = showSlash ? Math.min(Math.max(1, cmds.length), 6) : 0;
  const noticeRows = state.notice ? 1 : 0;
  const hintRows = height >= 12 ? 1 : 0;
  // กล่องพิมพ์พันบรรทัดให้ครบทุกตัวอักษร (เดิมหน้าต่างบรรทัดเดียวตัดหัวข้อความยาวทิ้งจากจอ)
  const inputAvail = Math.max(5, width - 5);
  const inputCps: string[] = [...state.input];
  const cursorCpIdx = Math.min(state.cursor, inputCps.length);
  const cursorCharCp = inputCps[cursorCpIdx] ?? ' ';
  const plainCps: string[] = [...inputCps.slice(0, cursorCpIdx), cursorCharCp, ...inputCps.slice(cursorCpIdx + 1)];
  const inputSegments: { text: string; start: number }[] = [];
  {
    let seg = '';
    let segW = 0;
    let segStart = 0;
    plainCps.forEach((ch, idx) => {
      const cw = Math.max(1, stringWidth(ch));
      if (segW + cw > inputAvail && seg.length > 0) {
        inputSegments.push({ text: seg, start: segStart });
        seg = '';
        segW = 0;
        segStart = idx;
      }
      seg += ch;
      segW += cw;
    });
    inputSegments.push({ text: seg, start: segStart });
  }
  const bottomRows = slashRows + (inputSegments.length + 2) + hintRows + 1; // กล่องพิมพ์ + คำแนะนำปุ่มลัด + แถบสถานะ
  const headerRows = 1 + noticeRows;
  const chatRows = Math.max(1, height - headerRows - bottomRows);

  state.scroll.setViewport(chatRows);
  const allLines = messageLines(state, chatW);
  state.scroll.setTotalLines(allLines.length);
  const range = state.scroll.visibleRange();
  const chatRaw: string[] = [];
  for (let i = range.start; i < range.end; i++) chatRaw.push(allLines[i] ?? '');
  while (chatRaw.length < chatRows) chatRaw.push('');
  const side = sidebarOn ? sidebarLines(state, t, info.name, chatRows, sidebarW) : [];
  const chat: string[] = chatRaw.map((line, i) =>
    sidebarOn ? `${padRightVisible(line, chatW)}${THEME.muted}│${RESET}${side[i] ?? ' '.repeat(sidebarW)}` : line,
  );

  // หัวจอ
  const sessionShort = state.sessionId ? state.sessionId.slice(-8) : 'session ใหม่';
  const leftTitle = ` ${BOLD}${info.color}▣ XENOARG${RESET}${DIM} · ${sessionShort}${RESET}`;
  const rightTitle = `${DIM}${strings(state.lang).tabHint}${RESET} `;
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
        const line = ` ${marker} ${c.name.padEnd(11)} ${state.lang === 'en' && c.descEn ? c.descEn : c.description}`;
        frames.push(
          selected
            ? `${info.color}${BOLD}${truncateToWidth(stripAnsi(line), width, '')}${RESET}`
            : `${DIM}${truncateToWidth(stripAnsi(line), width, '')}${RESET}`,
        );
      }
    }
  }

  // กล่องพิมพ์ขอบมน (สไตล์ OpenCode) พร้อมชื่อโหมดมุมบน คอร์เซอร์จำลองด้วยบล็อก
  {
    const topPlain = `╭ ${info.name} `;
    const fill = Math.max(0, width - stringWidth(topPlain) - 1);
    frames.push(`${THEME.muted}╭${RESET} ${info.color}${BOLD}${info.name}${RESET}${THEME.muted} ${'─'.repeat(fill)}╮${RESET}`);
  }
  for (let si = 0; si < inputSegments.length; si++) {
    const seg = inputSegments[si];
    const segCps = [...seg.text];
    const cursorLocal = cursorCpIdx - seg.start;
    let segShown = seg.text;
    if (cursorLocal >= 0 && cursorLocal < segCps.length) {
      const beforeSeg = segCps.slice(0, cursorLocal).join('');
      const cursorSeg = segCps[cursorLocal];
      const afterSeg = segCps.slice(cursorLocal + 1).join('');
      segShown = `${beforeSeg}\x1b[7m${cursorSeg}${RESET}${afterSeg}`;
    }
    const prefix = si === 0 ? `${info.color}>${RESET} ` : '  ';
    const line = `${prefix}${segShown}`;
    frames.push(`${THEME.muted}│${RESET} ${padRightVisible(line, width - 3)}${THEME.muted}│${RESET}`);
  }
  frames.push(`${THEME.muted}╰${'─'.repeat(Math.max(0, width - 2))}╯${RESET}`);
  if (hintRows) {
    frames.push(`${DIM} ${truncateToWidth(t.promptHint, width - 2, '')}${RESET}`);
  }

  // แถบสถานะ (แสดงตลอด: โหมด, provider, โมเดล, effort)
  const statusText = ` ${info.name} · ${state.provider || '-'} · ${state.model || t.noModel} · effort:${state.effort}${state.busy ? ` ● ${t.working}` : ''}${state.stepInfo ? ` · ${state.stepInfo}` : ''}`;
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
    const box = boxLines(t.warningTitle, body, innerW);
    const boxW = Math.max(...box.map((l) => visibleWidth(l)));
    const boxH = box.length;
    const bx = Math.max(0, Math.floor((width - boxW) / 2));
    const by = Math.max(0, Math.floor((height - boxH) / 2));
    state.warningRect = warningButtonRect(bx, by, boxW, boxH);
    finalLines = drawOverlay(finalLines, box, width, height);
  } else if (state.overlay === 'help') {
    const allBody = t.helpLines.flatMap((l) => wrapText(l, innerW));
    // กรอบสูงได้มากสุด height-1 (ขอบ 2 + หัวข้อ 2): แสดงเท่าที่พอดีจอ ที่เหลือเลื่อนด้วย ↑↓
    const maxBody = Math.max(1, height - 6);
    const maxStart = Math.max(0, allBody.length - maxBody);
    if (state.helpScroll > maxStart) state.helpScroll = maxStart;
    if (state.helpScroll < 0) state.helpScroll = 0;
    const start = state.helpScroll;
    const end = Math.min(allBody.length, start + maxBody);
    const body = allBody.slice(start, end);
    if (end < allBody.length) body.push(t.helpScroll);
    finalLines = drawOverlay(finalLines, boxLines(t.helpTitle, body, innerW), width, height);
  } else if (state.overlay === 'subagents') {
    const d = state.subagents;
    const body: string[] = [];
    if (!d) {
      body.push(t.pickerLoading);
    } else {
      body.push(`${THEME.accent}${t.subagentsActive(d.active, d.max)}${RESET}`);
      body.push('');
      if (d.sessions.length === 0) {
        body.push(t.subagentsEmpty);
      } else {
        for (const s of d.sessions.slice(0, 10)) {
          const when = s.updated > 0 ? new Date(s.updated * 1000).toLocaleString(state.lang === 'en' ? 'en-US' : 'th-TH') : '-';
          body.push(`- ${s.id.slice(-14)} · ${t.subagentsMessages(s.messages)} · ${when}`);
          if (s.title) body.push(`  ${truncateToWidth(s.title, innerW - 2, '')}`);
        }
        if (d.sessions.length > 10) body.push(`${DIM}(+${d.sessions.length - 10})${RESET}`);
      }
    }
    body.push('', `${DIM}${t.subagentsHint}${RESET}`);
    finalLines = drawOverlay(finalLines, boxLines(t.subagentsTitle, body, innerW), width, height);
  } else if (state.overlay === 'confirm' && state.pendingConfirm) {
    const body = [
      ...wrapText(state.pendingConfirm.prompt, innerW),
      '',
      t.confirmYesNo,
    ];
    finalLines = drawOverlay(finalLines, boxLines(t.confirmTitle, body, innerW), width, height);
  } else if (state.overlay === 'ask' && state.pendingAsk) {
    const body = [...wrapText(state.pendingAsk.question, innerW), '', `> ${state.askBuffer}`, t.askHint];
    finalLines = drawOverlay(finalLines, boxLines(t.askTitle, body, innerW), width, height);
  } else if (state.overlay === 'localask') {
    const body = [t.localAskBody, '', `> ${state.askBuffer}`];
    finalLines = drawOverlay(finalLines, boxLines(t.localAskTitle, body, innerW), width, height);
  } else if (state.picker) {
    const items = pickerItems(state);
    const title =
      state.picker.kind === 'provider'
        ? t.pickerProvider
        : state.picker.kind === 'model'
          ? `${t.pickerModel} · ${state.provider}${state.modelsLoading ? ' …' : ''}`
          : state.picker.kind === 'lang'
            ? t.pickerLang
            : t.pickerEffort;
    let body: string[];
    if (items.length === 0) {
      body = [state.modelsLoading ? t.pickerLoading : t.pickerEmpty];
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
    body.push('', `${DIM}${t.pickerHint}${RESET}`);
    finalLines = drawOverlay(finalLines, boxLines(title, body, innerW), width, height);
  }

  return `${finalLines.join('\r\n')}`;
}
