export type Lang = 'th' | 'en';

export interface UiStrings {
  tabHint: string;
  welcome1: string;
  welcome2: string;
  welcome3: string;
  noProvider: string;
  working: string;
  noModel: string;
  pickerProvider: string;
  pickerModel: string;
  pickerEffort: string;
  pickerLang: string;
  pickerLoading: string;
  pickerEmpty: string;
  pickerHint: string;
  helpTitle: string;
  helpScroll: string;
  warningTitle: string;
  confirmTitle: string;
  confirmYesNo: string;
  askTitle: string;
  askHint: string;
  localAskTitle: string;
  localAskBody: string;
  effortUnsupported: (model: string, current: string) => string;
  promptHint: string;
  sidebarTitle: string;
  sidebarMode: string;
  sidebarModel: string;
  sidebarSession: string;
  sidebarTools: string;
  sidebarStatus: string;
  ready: string;
  subagentsTitle: string;
  subagentsActive: (active: number, max: number) => string;
  subagentsEmpty: string;
  subagentsHint: string;
  subagentsMessages: (n: number) => string;
  helpLines: string[];
}

const TH: UiStrings = {
  tabHint: 'Tab สลับโหมด · / คำสั่ง',
  welcome1: 'พร้อมช่วยเขียนโค้ดบนมือถือของคุณ',
  welcome2: 'พิมพ์งานที่อยากให้ทำแล้วกด Enter · พิมพ์ /help ดูคำสั่งทั้งหมด',
  welcome3: 'Tab สลับโหมด · ALT+J เลือก provider · ALT+M เลือกโมเดล · ALT+F ส่งงานให้ subagent',
  noProvider: 'ยังไม่ได้เลือก provider/โมเดล — กด ALT+J หรือพิมพ์ /provider เพื่อเริ่ม',
  working: 'กำลังทำงาน (Esc หยุด)',
  noModel: 'ยังไม่เลือกโมเดล',
  pickerProvider: 'เลือก provider (ALT+J)',
  pickerModel: 'เลือกโมเดล',
  pickerEffort: 'ปรับ effort (ALT+X)',
  pickerLang: 'เลือกภาษาหน้าจอ (/lang)',
  pickerLoading: 'กำลังโหลดรายการ…',
  pickerEmpty: 'ไม่มีรายการ — ตรวจสอบ provider/เครือข่าย (ALT+J)',
  pickerHint: '↑↓ เลือก · Enter ยืนยัน · Esc ปิด',
  helpTitle: 'วิธีใช้งาน Xenoarg',
  helpScroll: '(เลื่อนด้วย ↑↓ ดูต่อ)',
  warningTitle: 'คำเตือน: โมเดลปิด',
  confirmTitle: 'ต้องยืนยันก่อน',
  confirmYesNo: '[y] อนุญาต    [n] ไม่อนุญาต',
  askTitle: 'คำถามจากโมเดล',
  askHint: 'Enter ตอบ · Esc ข้าม',
  localAskTitle: 'งาน subagent',
  localAskBody: 'จะให้ subagent ทำอะไร? พิมพ์งานแล้วกด Enter (Esc ยกเลิก)',
  effortUnsupported: (model, cur) =>
    `โมเดล ${model} ไม่รองรับการปรับ effort — ค่า effort ยังเป็น ${cur} เหมือนเดิม`,
  promptHint: 'tab สลับโหมด · / คำสั่ง · alt+j provider · alt+m โมเดล · alt+a subagent · esc หยุด',
  sidebarTitle: 'บริบท',
  sidebarMode: 'โหมด',
  sidebarModel: 'โมเดล',
  sidebarSession: 'session',
  sidebarTools: 'เครื่องมือที่ใช้',
  sidebarStatus: 'สถานะ',
  ready: 'พร้อม',
  subagentsTitle: 'subagent ที่กำลังทำงาน',
  subagentsActive: (a, m) => `กำลังรันอยู่: ${a}/${m}`,
  subagentsEmpty: 'ยังไม่มี subagent ที่เคยรันในเครื่องนี้',
  subagentsHint: 'R รีเฟรช · Esc ปิด',
  subagentsMessages: (n) => `${n} ข้อความ`,
  helpLines: [
    'ปุ่มลัด Xenoarg',
    '',
    'Tab            สลับโหมด Plan → Vibe coding → AI build engineer',
    'Shift+Tab      สลับโหมดย้อนกลับ',
    'Home           ไปบนสุดของแชต',
    'End            ไปบรรทัดล่าสุด และเลื่อนตาม AI ต่ออัตโนมัติ',
    'Esc            หยุด AI (หรือปิดหน้าต่างที่เปิดอยู่)',
    '/              เมนูคำสั่ง (/model /provider /effort /lang /subagents /new /help)',
    '/lang          สลับภาษาหน้าจอ ไทย ⇄ English',
    'ALT+J          เลือก provider',
    'ALT+A          ดู subagent ที่กำลังรัน/เคยรัน (หรือพิมพ์ /subagents)',
    'ALT+M          เลือกโมเดลของ provider นั้น',
    'ALT+X          ปรับ effort (ถ้าโมเดลไม่รองรับ จะแจ้งบนจอ)',
    'ALT+F          ส่งข้อความที่พิมพ์ไว้ให้ subagent (ว่าง = ถามก่อนว่าจะให้ทำอะไร)',
    '↑↓ / PgUp PgDn เลื่อนแชตและเลือกในเมนู',
    '',
    'หมายเหตุ: ALT+F ได้ผลพอ ๆ กับการพิมพ์สั่งตรง ๆ ให้สร้าง subagent',
  ],
};

const EN: UiStrings = {
  tabHint: 'Tab switches mode · / commands',
  welcome1: 'ready to help you code on your phone',
  welcome2: 'Type a task and press Enter · type /help for all commands',
  welcome3: 'Tab switches mode · ALT+J provider · ALT+M model · ALT+F sends to subagent',
  noProvider: 'No provider/model selected yet — press ALT+J or type /provider to start',
  working: 'working (Esc to stop)',
  noModel: 'no model selected',
  pickerProvider: 'Select provider (ALT+J)',
  pickerModel: 'Select model',
  pickerEffort: 'Adjust effort (ALT+X)',
  pickerLang: 'Select interface language (/lang)',
  pickerLoading: 'Loading list…',
  pickerEmpty: 'No items — check the provider/network (ALT+J)',
  pickerHint: '↑↓ select · Enter confirm · Esc close',
  helpTitle: 'How to use Xenoarg',
  helpScroll: '(scroll with ↑↓ for more)',
  warningTitle: 'Warning: closed model',
  confirmTitle: 'Confirmation required',
  confirmYesNo: '[y] Allow    [n] Deny',
  askTitle: 'Question from the model',
  askHint: 'Enter to answer · Esc to skip',
  localAskTitle: 'Subagent task',
  localAskBody: 'What should the subagent do? Type the task and press Enter (Esc cancels)',
  effortUnsupported: (model, cur) =>
    `Model ${model} does not support effort adjustment — effort stays at ${cur}`,
  promptHint: 'tab mode · / commands · alt+j provider · alt+m model · alt+a subagent · esc stop',
  sidebarTitle: 'CONTEXT',
  sidebarMode: 'mode',
  sidebarModel: 'model',
  sidebarSession: 'session',
  sidebarTools: 'tools used',
  sidebarStatus: 'status',
  ready: 'ready',
  subagentsTitle: 'Subagents',
  subagentsActive: (a, m) => `Running now: ${a}/${m}`,
  subagentsEmpty: 'No subagent has run on this device yet',
  subagentsHint: 'R refresh · Esc close',
  subagentsMessages: (n) => `${n} messages`,
  helpLines: [
    'Xenoarg shortcuts',
    '',
    'Tab            Switch mode Plan → Vibe coding → AI build engineer',
    'Shift+Tab      Switch mode backwards',
    'Home           Go to the top of the chat',
    'End            Go to the latest line and follow the AI',
    'Esc            Stop the AI (or close the open dialog)',
    '/              Command menu (/model /provider /effort /lang /subagents /new /help)',
    '/lang          Switch interface language ไทย ⇄ English',
    'ALT+J          Select provider',
    'ALT+A          View running/past subagents (or type /subagents)',
    'ALT+M          Select a model of that provider',
    'ALT+X          Adjust effort (the screen tells you if unsupported)',
    'ALT+F          Send typed text to a subagent (empty = asks first)',
    '↑↓ / PgUp PgDn Scroll chat and menu selections',
    '',
    'Note: ALT+F works about the same as typing "create a subagent to..." directly',
  ],
};

export function strings(lang: Lang): UiStrings {
  return lang === 'en' ? EN : TH;
}

export function normalizeLang(v: unknown): Lang {
  return String(v ?? '').toLowerCase().startsWith('en') ? 'en' : 'th';
}
