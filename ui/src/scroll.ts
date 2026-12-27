/**
 * สถานะการเลื่อนแชต: offsetFromBottom = 0 คืออยู่บรรทัดล่าสุด (follow)
 * Home ไปบนสุด, End กลับมาล่าสุดและกลับไปโหมด follow
 */
export class ScrollState {
  totalLines = 0;
  viewportRows = 10;
  offsetFromBottom = 0;

  constructor(viewportRows = 10) {
    this.viewportRows = Math.max(1, viewportRows);
  }

  get follow(): boolean {
    return this.offsetFromBottom <= 0;
  }

  maxOffset(): number {
    return Math.max(0, this.totalLines - this.viewportRows);
  }

  setViewport(rows: number): void {
    this.viewportRows = Math.max(1, rows);
    this.clamp();
  }

  /** ตั้งจำนวนบรรทัดเนื้อหาทั้งหมด (เรียกทุกครั้งก่อนวาดเฟรม) */
  setTotalLines(n: number): void {
    const prevTotal = this.totalLines;
    this.totalLines = Math.max(0, n);
    if (this.follow) {
      this.offsetFromBottom = 0;
    } else if (this.totalLines > prevTotal) {
      // เนื้อหาใหม่เพิ่มด้านล่าง: คงตำแหน่งบนจอเดิมไว้ (ไม่เด้งตาม AI)
      this.offsetFromBottom += this.totalLines - prevTotal;
    }
    this.clamp();
  }

  /** เพิ่มบรรทัดใหม่เมื่อข้อความยาวขึ้นระหว่างสตรีม */
  appendLines(added: number): void {
    this.setTotalLines(this.totalLines + Math.max(0, added));
  }

  home(): void {
    this.offsetFromBottom = this.maxOffset();
  }

  end(): void {
    this.offsetFromBottom = 0;
  }

  pageUp(lines = 0): void {
    const step = lines > 0 ? lines : Math.max(1, this.viewportRows - 2);
    this.offsetFromBottom += step;
    this.clamp();
  }

  pageDown(lines = 0): void {
    const step = lines > 0 ? lines : Math.max(1, this.viewportRows - 2);
    this.offsetFromBottom -= step;
    this.clamp();
  }

  lineUp(n = 1): void {
    this.offsetFromBottom += n;
    this.clamp();
  }

  lineDown(n = 1): void {
    this.offsetFromBottom -= n;
    this.clamp();
  }

  private clamp(): void {
    if (this.offsetFromBottom < 0) this.offsetFromBottom = 0;
    const max = this.maxOffset();
    if (this.offsetFromBottom > max) this.offsetFromBottom = max;
  }

  /** ช่วงบรรทัดที่ต้องแสดง [start, end) */
  visibleRange(): { start: number; end: number } {
    const end = Math.max(0, this.totalLines - this.offsetFromBottom);
    const start = Math.max(0, end - this.viewportRows);
    return { start, end };
  }
}
