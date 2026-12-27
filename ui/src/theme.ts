export type ModeId = 'plan' | 'vibe' | 'build';

export interface ModeInfo {
  id: ModeId;
  name: string;
  /** รหัสสี ANSI ของโหมด */
  color: string;
  /** สีพื้นหลังแถบสถานะ */
  bg: string;
}

export const MODES: ModeInfo[] = [
  { id: 'plan', name: 'Plan', color: '\x1b[96m', bg: '\x1b[44m' },
  { id: 'vibe', name: 'Vibe coding', color: '\x1b[92m', bg: '\x1b[42m' },
  { id: 'build', name: 'AI build engineer', color: '\x1b[38;5;208m', bg: '\x1b[45m' },
];

export function modeInfo(id: ModeId): ModeInfo {
  return MODES.find((m) => m.id === id) ?? MODES[1];
}

export function nextMode(id: ModeId): ModeId {
  const i = MODES.findIndex((m) => m.id === id);
  return MODES[(i + 1) % MODES.length].id;
}

export function prevMode(id: ModeId): ModeId {
  const i = MODES.findIndex((m) => m.id === id);
  return MODES[(i - 1 + MODES.length) % MODES.length].id;
}

export const RESET = '\x1b[0m';
export const BOLD = '\x1b[1m';
export const DIM = '\x1b[2m';
export const INVERSE = '\x1b[7m';

export function styled(text: string, ...codes: string[]): string {
  if (codes.length === 0) return text;
  return `${codes.join('')}${text}${RESET}`;
}

/** ธีมมืดเป็นค่าเริ่มต้นของ Xenoarg */
export const THEME = {
  dark: true,
  fg: '\x1b[37m',
  bg: '\x1b[40m',
  accent: '\x1b[36m',
  warn: '\x1b[93m',
  danger: '\x1b[91m',
  ok: '\x1b[92m',
  muted: '\x1b[2;37m',
} as const;
