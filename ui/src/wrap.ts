/** ความกว้างตัวอักษรโดยประมาณบนเทอร์มินัล (รองรับอักษรไทย combining และตัวอักษรกว้าง) */
export function charWidth(ch: string): number {
  const cp = ch.codePointAt(0) ?? 0;
  if (cp === 0) return 0;
  // เครื่องหมายกำกับเหนือ/ล่าง (combining) ของไทยและสากล: กินพื้นที่ 0
  if (/\p{M}/u.test(ch)) return 0;
  // อักษรกว้างตามช่วง Unicode ทั่วไป (CJK, ฟูลไวด์, อีโมจิจำนวนมาก)
  if (
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe30 && cp <= 0xfe6f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0x20000 && cp <= 0x3fffd) ||
    (cp >= 0x1f300 && cp <= 0x1faff)
  ) {
    return 2;
  }
  return 1;
}

export function stringWidth(s: string): number {
  let w = 0;
  for (const ch of s) w += charWidth(ch);
  return w;
}

/** ตัดข้อความให้ยาวไม่เกิน width หน่วยจอ (คง combining marks ไว้กับฐาน) */
export function truncateToWidth(s: string, width: number, ellipsis = '…'): string {
  if (width <= 0) return '';
  if (stringWidth(s) <= width) return s;
  const ew = stringWidth(ellipsis);
  let w = 0;
  let out = '';
  for (const ch of s) {
    const cw = charWidth(ch);
    if (w + cw > width - ew) break;
    out += ch;
    w += cw;
  }
  return out + ellipsis;
}

/** พันบรรทัดข้อความยาวให้เป็นหลายบรรทัดกว้างไม่เกิน width โดยคงย่อหน้าตาม \n */
export function wrapText(text: string, width: number): string[] {
  if (width <= 0) return [text];
  const lines: string[] = [];
  for (const paragraph of text.split('\n')) {
    if (paragraph.length === 0) {
      lines.push('');
      continue;
    }
    let cur: string[] = [];
    let curW = 0;
    for (const ch of paragraph) {
      const cw = charWidth(ch);
      if (curW + cw > width && cur.length > 0) {
        const spacePos = cur.lastIndexOf(' ');
        if (spacePos > 0) {
          lines.push(cur.slice(0, spacePos).join(''));
          cur = cur.slice(spacePos + 1);
          curW = stringWidth(cur.join(''));
        } else {
          lines.push(cur.join(''));
          cur = [];
          curW = 0;
        }
      }
      cur.push(ch);
      curW += cw;
    }
    lines.push(cur.join(''));
  }
  return lines;
}
