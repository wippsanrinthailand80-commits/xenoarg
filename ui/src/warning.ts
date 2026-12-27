import type { ModeId } from './theme';

export const CLOSED_WARNING_TEXT =
  'คุณกำลังใช้โมเดลปิด บริษัทส่วนใหญ่ห้ามนำคำตอบไปเทรนโมเดลแข่ง บัญชีอาจถูกลงโทษ การกดรับทราบไม่ใช่การได้รับอนุญาต โปรดอ่านเงื่อนไขของผู้ให้บริการ';

export const WARNING_BUTTON_LABEL = 'ok understood';

export function ackKey(provider: string, model: string): string {
  return `${provider}|${model}`;
}

/**
 * ต้องแสดงคำเตือนเมื่อ: โหมด AI build engineer + ใช้โมเดลปิด + ยังไม่กดรับทราบ
 * การกดรับทราบจดจำต่อ (provider, โมเดล) ในเซสชันนี้ ไม่ใช่การอนุญาต
 */
export function needsClosedWarning(
  mode: ModeId,
  closedModel: boolean,
  provider: string,
  model: string,
  acknowledged: ReadonlySet<string>,
): boolean {
  if (mode !== 'build') return false;
  if (!closedModel) return false;
  if (!model) return false;
  return !acknowledged.has(ackKey(provider, model));
}

export interface ButtonRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** ปุ่ม "ok understood" อยู่มุมขวาล่างของกรอบคำเตือน */
export function warningButtonRect(boxX: number, boxY: number, boxW: number, boxH: number): ButtonRect {
  const label = `[ ${WARNING_BUTTON_LABEL} ]`;
  const width = label.length + 2;
  const height = 1;
  return {
    x: Math.max(boxX, boxX + boxW - width - 1),
    y: Math.max(boxY, boxY + boxH - 2),
    width,
    height,
  };
}
