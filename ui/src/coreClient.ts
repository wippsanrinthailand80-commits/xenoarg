import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import { EventEmitter } from 'node:events';

export interface CoreClientLike {
  request(method: string, params?: Record<string, unknown>): Promise<any>;
  chat(params: Record<string, unknown>): Promise<any>;
  cancel(): void;
  respond(id: string, result: Record<string, unknown>): void;
  close(): void;
}

/**
 * ไคลเอนต์คุยกับแกน Rust (`xenoarg serve`) ทาง stdio แบบ JSON ต่อบรรทัด
 * - คำตอบของ request มี {id, result|error}
 * - เหตุการณ์สตรีม (token/tool/confirm/ask/done/error) ไม่มี method
 */
export class CoreClient extends EventEmitter implements CoreClientLike {
  private proc: ChildProcessWithoutNullStreams;
  private buffer = '';
  private nextId = 1;
  private pending = new Map<number, { resolve: (v: any) => void; reject: (e: Error) => void }>();
  readonly binPath: string;

  constructor(binPath: string) {
    super();
    this.binPath = binPath;
    this.proc = spawn(binPath, ['serve'], { stdio: ['pipe', 'pipe', 'pipe'] });
    this.proc.stdout.setEncoding('utf-8');
    this.proc.stdout.on('data', (chunk: string) => this.onData(chunk));
    this.proc.stderr.on('data', (chunk: string) => {
      this.emit('stderr', chunk);
    });
    this.proc.on('error', (err) => this.emit('fatal', err));
    this.proc.on('exit', (code, signal) => this.emit('exit', code, signal));
  }

  private onData(chunk: string): void {
    this.buffer += chunk;
    let idx: number;
    while ((idx = this.buffer.indexOf('\n')) >= 0) {
      const line = this.buffer.slice(0, idx).trim();
      this.buffer = this.buffer.slice(idx + 1);
      if (!line) continue;
      let obj: any;
      try {
        obj = JSON.parse(line);
      } catch {
        continue;
      }
      const id = obj.id;
      if (typeof id === 'number' && ('result' in obj || 'error' in obj)) {
        const p = this.pending.get(id);
        if (p) {
          this.pending.delete(id);
          if ('error' in obj) p.reject(new Error(String(obj.error)));
          else p.resolve(obj.result);
        }
        continue;
      }
      this.emit('event', obj);
    }
  }

  private send(obj: Record<string, unknown>): void {
    this.proc.stdin.write(JSON.stringify(obj) + '\n');
  }

  request(method: string, params: Record<string, unknown> = {}): Promise<any> {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.send({ id, method, params });
      } catch (e) {
        this.pending.delete(id);
        reject(e instanceof Error ? e : new Error(String(e)));
      }
    });
  }

  chat(params: Record<string, unknown>): Promise<any> {
    return this.request('chat', params);
  }

  cancel(): void {
    try {
      this.send({ method: 'cancel', params: {} });
    } catch {
      /* core อาจปิดอยู่แล้ว */
    }
  }

  /** ตอบคำถาม confirm/ask ของแกน (id เป็นสตริงเฉพาะคำถาม) */
  respond(id: string, result: Record<string, unknown>): void {
    try {
      this.send({ id, result });
    } catch {
      /* ignore */
    }
  }

  close(): void {
    try {
      this.send({ id: this.nextId++, method: 'shutdown', params: {} });
    } catch {
      /* ignore */
    }
    setTimeout(() => {
      try {
        this.proc.kill();
      } catch {
        /* ignore */
      }
    }, 300);
  }
}
