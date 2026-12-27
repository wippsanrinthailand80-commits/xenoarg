import { TextDecoder } from 'node:util';

export type KeyEvent =
  | { type: 'char'; ch: string }
  | { type: 'alt'; ch: string }
  | { type: 'tab' }
  | { type: 'shift-tab' }
  | { type: 'esc' }
  | { type: 'enter' }
  | { type: 'backspace' }
  | { type: 'delete' }
  | { type: 'home' }
  | { type: 'end' }
  | { type: 'up' }
  | { type: 'down' }
  | { type: 'left' }
  | { type: 'right' }
  | { type: 'pageup' }
  | { type: 'pagedown' }
  | { type: 'ctrl-c' }
  | { type: 'mouse'; x: number; y: number; button: number }
  | { type: 'unknown'; raw: string };

const decoder = new TextDecoder('utf-8');

/** รหัสความยาวอักขระ UTF-8 จากไบต์แรก */
function utf8Len(b: number): number {
  if (b < 0x80) return 1;
  if (b >= 0xc0 && b < 0xe0) return 2;
  if (b >= 0xe0 && b < 0xf0) return 3;
  if (b >= 0xf0 && b < 0xf8) return 4;
  return 1;
}

/**
 * ตัวถอดรหัสปุ่มแบบต่อเนื่อง รองรับข้อมูลที่ถูกตัดกลางลำดับระหว่าง chunk
 * (เช่น ESC มาก่อน Alt+ตัวอักษรตามมาใน chunk ถัดไป)
 */
export class KeyDecoder {
  private buf: Buffer = Buffer.alloc(0);

  feed(chunk: Buffer): KeyEvent[] {
    this.buf = Buffer.concat([this.buf, chunk]);
    const events: KeyEvent[] = [];
    let guard = 0;
    while (this.buf.length > 0 && guard++ < 10000) {
      const consumed = this.consumeOne(events);
      if (consumed <= 0) break; // ข้อมูลยังไม่ครบ รอ chunk ถัดไป (หรือ flush)
    }
    return events;
  }

  /** เคลียร์ค้าง: ESC เดี่ยว ๆ ให้กลายเป็นปุ่ม Esc */
  flush(): KeyEvent[] {
    if (this.buf.length === 1 && this.buf[0] === 0x1b) {
      this.buf = Buffer.alloc(0);
      return [{ type: 'esc' }];
    }
    if (this.buf.length > 0) {
      const raw = this.buf.toString('utf-8');
      this.buf = Buffer.alloc(0);
      return raw ? [{ type: 'unknown', raw }] : [];
    }
    return [];
  }

  private consumeOne(events: KeyEvent[]): number {
    const b = this.buf;
    const b0 = b[0];

    if (b0 === 0x1b) {
      // ESC เดี่ยว ๆ: รอข้อมูลตามมาก่อน (Alt หรือ CSI) ยกเว้นถูก flush
      if (b.length === 1) return 0;
      const b1 = b[1];
      if (b1 === 0x5b) {
        // CSI: ESC [ ... ตัวสุดท้าย 0x40-0x7e
        let i = 2;
        while (i < b.length && !(b[i] >= 0x40 && b[i] <= 0x7e)) i++;
        if (i >= b.length) return 0; // ยังไม่ครบ
        const params = b.subarray(2, i).toString('ascii');
        const final = String.fromCharCode(b[i]);
        const used = i + 1;
        this.buf = b.subarray(used);
        events.push(csiEvent(params, final));
        return used;
      }
      if (b1 === 0x4f) {
        // SS3: ESC O <letter>
        if (b.length < 3) return 0;
        const final = String.fromCharCode(b[2]);
        this.buf = b.subarray(3);
        events.push(ss3Event(final));
        return 3;
      }
      if (b1 === 0x1b) {
        // ESC ESC -> Esc หนึ่งครั้ง กินตัวแรก
        this.buf = b.subarray(1);
        events.push({ type: 'esc' });
        return 1;
      }
      // Alt + อักขระ (อาจเป็น UTF-8 หลายไบต์)
      const len = utf8Len(b1);
      if (b.length < 1 + len) return 0;
      const ch = decoder.decode(b.subarray(1, 1 + len));
      this.buf = b.subarray(1 + len);
      events.push({ type: 'alt', ch });
      return 1 + len;
    }

    if (b0 === 0x09) {
      this.buf = b.subarray(1);
      events.push({ type: 'tab' });
      return 1;
    }
    if (b0 === 0x0d || b0 === 0x0a) {
      this.buf = b.subarray(1);
      events.push({ type: 'enter' });
      return 1;
    }
    if (b0 === 0x7f || b0 === 0x08) {
      this.buf = b.subarray(1);
      events.push({ type: 'backspace' });
      return 1;
    }
    if (b0 === 0x03) {
      this.buf = b.subarray(1);
      events.push({ type: 'ctrl-c' });
      return 1;
    }
    if (b0 < 0x20) {
      this.buf = b.subarray(1);
      events.push({ type: 'unknown', raw: String.fromCharCode(b0) });
      return 1;
    }
    const len = utf8Len(b0);
    if (b.length < len) return 0;
    const ch = decoder.decode(b.subarray(0, len));
    this.buf = b.subarray(len);
    events.push({ type: 'char', ch });
    return len;
  }
}

function csiEvent(params: string, final: string): KeyEvent {
  // เมาส์ SGR: ESC [<b;x;yM
  if (params.startsWith('<')) {
    const nums = params.slice(1).split(';').map((s) => Number(s) || 0);
    const [button = 0, x = 0, y = 0] = nums;
    if (final === 'M') return { type: 'mouse', x, y, button };
    return { type: 'unknown', raw: 'mouse-release' };
  }
  const firstNum = Number(params.split(';')[0] ?? '0') || 0;
  switch (final) {
    case 'A': return { type: 'up' };
    case 'B': return { type: 'down' };
    case 'C': return { type: 'right' };
    case 'D': return { type: 'left' };
    case 'H': return { type: 'home' };
    case 'F': return { type: 'end' };
    case 'Z': return { type: 'shift-tab' };
    case '~':
      switch (firstNum) {
        case 1: case 7: return { type: 'home' };
        case 4: case 8: return { type: 'end' };
        case 5: return { type: 'pageup' };
        case 6: return { type: 'pagedown' };
        case 3: return { type: 'delete' };
        default: return { type: 'unknown', raw: `CSI ${firstNum}~` };
      }
    default:
      return { type: 'unknown', raw: `CSI ${params}${final}` };
  }
}

function ss3Event(final: string): KeyEvent {
  switch (final) {
    case 'A': return { type: 'up' };
    case 'B': return { type: 'down' };
    case 'C': return { type: 'right' };
    case 'D': return { type: 'left' };
    case 'H': return { type: 'home' };
    case 'F': return { type: 'end' };
    default: return { type: 'unknown', raw: `SS3 ${final}` };
  }
}

/** ถอดรหัส buffer ก้อนเดียว (ทดสอบ/ใช้ครั้งเดียว) */
export function decodeKeys(data: Buffer): KeyEvent[] {
  const d = new KeyDecoder();
  return [...d.feed(data), ...d.flush()];
}
