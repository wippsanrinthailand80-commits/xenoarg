import { test } from 'node:test';
import assert from 'node:assert/strict';
import { KeyDecoder, decodeKeys } from '../src/keys';

const B = (s: string) => Buffer.from(s, 'utf-8');

test('Tab / Enter / Backspace', () => {
  assert.deepEqual(decodeKeys(B('\t')), [{ type: 'tab' }]);
  assert.deepEqual(decodeKeys(B('\r')), [{ type: 'enter' }]);
  assert.deepEqual(decodeKeys(B('\x7f')), [{ type: 'backspace' }]);
});

test('Home / End / PageUp / PageDown แบบ CSI', () => {
  assert.deepEqual(decodeKeys(B('\x1b[H')), [{ type: 'home' }]);
  assert.deepEqual(decodeKeys(B('\x1b[F')), [{ type: 'end' }]);
  assert.deepEqual(decodeKeys(B('\x1b[1~')), [{ type: 'home' }]);
  assert.deepEqual(decodeKeys(B('\x1b[4~')), [{ type: 'end' }]);
  assert.deepEqual(decodeKeys(B('\x1b[5~')), [{ type: 'pageup' }]);
  assert.deepEqual(decodeKeys(B('\x1b[6~')), [{ type: 'pagedown' }]);
});

test('Shift+Tab คือ CSI Z', () => {
  assert.deepEqual(decodeKeys(B('\x1b[Z')), [{ type: 'shift-tab' }]);
});

test('ALT+J/M/X/F เป็น ESC นำหน้าตัวอักษร', () => {
  assert.deepEqual(decodeKeys(B('\x1bj')), [{ type: 'alt', ch: 'j' }]);
  assert.deepEqual(decodeKeys(B('\x1bm')), [{ type: 'alt', ch: 'm' }]);
  assert.deepEqual(decodeKeys(B('\x1bx')), [{ type: 'alt', ch: 'x' }]);
  assert.deepEqual(decodeKeys(B('\x1bf')), [{ type: 'alt', ch: 'f' }]);
});

test('ESC เดี่ยว ๆ กลายเป็น Esc เมื่อ flush', () => {
  assert.deepEqual(decodeKeys(B('\x1b')), [{ type: 'esc' }]);
});

test('ลำดับที่ถูกตัดกลาง chunk ยังถอดได้ (ESC ค้างรอ Alt)', () => {
  const d = new KeyDecoder();
  assert.deepEqual(d.feed(B('\x1b')), []);
  assert.deepEqual(d.feed(B('j')), [{ type: 'alt', ch: 'j' }]);
});

test('CSI ถูกตัดกลาง chunk ยังถอดได้', () => {
  const d = new KeyDecoder();
  assert.deepEqual(d.feed(B('\x1b[')), []);
  assert.deepEqual(d.feed(B('H')), [{ type: 'home' }]);
});

test('อักษรไทยและข้อความผสม', () => {
  const ev = decodeKeys(B('สวัสดี'));
  assert.equal(ev.map((e) => (e.type === 'char' ? e.ch : '?')).join(''), 'สวัสดี');
});

test('คลิกเมาส์ SGR (ปุ่ม ok understood)', () => {
  assert.deepEqual(decodeKeys(B('\x1b[<0;30;12M')), [{ type: 'mouse', x: 30, y: 12, button: 0 }]);
});
