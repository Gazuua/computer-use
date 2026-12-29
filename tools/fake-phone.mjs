// 가짜 폰: phone/ctl 의 Link.kt · Crypt.kt 와 같은 방식으로 중계에 붙어 시키는 일을 한다. 시험끼리 함께 쓴다.
import crypto from 'node:crypto';
import http from 'node:http';

/** 중계에 앱처럼 말을 건다 */
export const poster = (port, host, login) => (url, data, extra = {}) => {
  let r;
  const p = new Promise((done) => {
    r = http.request({ host: '127.0.0.1', port, method: 'POST', path: url, headers: { Host: host, 'Tailscale-User-Login': login, 'X-Pc-Approve': '1', 'Content-Length': data.length, ...extra } }, (res) => {
      const b = []; res.on('data', (d) => b.push(d)); res.on('end', () => done({ status: res.statusCode, body: Buffer.concat(b) })); res.on('error', () => done({ status: 0 }));
    });
    r.on('error', () => done({ status: 0 })); r.end(data);
  });
  p.cut = () => r.destroy();
  return p;
};
const sha = (...p) => { const h = crypto.createHash('sha256'); for (const x of p) h.update(x); return h.digest(); };
const ec = () => crypto.generateKeyPairSync('ec', { namedCurve: 'P-256' });
const spki = (k) => k.publicKey.export({ type: 'spki', format: 'der' }).toString('hex');

export class Phone {
  constructor(post, id = ec()) { this.post = post; this.id = id; this.done = []; this.runs = 0; this.on = false; }
  async join(sign = this.id) {
    const mine = ec(), eph = spki(mine);
    const sig = crypto.sign('sha256', Buffer.from('pc-droid\n' + eph), sign.privateKey).toString('hex');
    const r = await this.post('/api/droid/open', Buffer.from(JSON.stringify({ key: spki(this.id), name: '시험 폰', eph, sig })));
    const j = JSON.parse(r.body.toString());
    if (j.sid) {
      const shared = crypto.diffieHellman({ privateKey: mine.privateKey, publicKey: crypto.createPublicKey({ key: Buffer.from(j.key, 'hex'), type: 'spki', format: 'der' }) });
      const key = (way) => sha(`pc-hand ${way}\n`, shared, sha(`pc-droid ${j.sid} ${j.key}`), eph);
      this.s = { sid: j.sid, up: key('up'), down: key('down'), n: 0 };
    }
    return { status: r.status, ...j };
  }
  static iv(n) { const b = Buffer.alloc(12); b.writeBigUInt64BE(BigInt(n), 4); return b; }
  seal(json, blob = Buffer.alloc(0)) {
    const t = Buffer.from(JSON.stringify(json)), len = Buffer.alloc(4); len.writeUInt32BE(t.length);
    const c = crypto.createCipheriv('aes-256-gcm', this.s.up, Phone.iv(++this.s.n)); c.setAAD(Buffer.from('input'));
    return Buffer.concat([c.update(Buffer.concat([len, t, blob])), c.final(), c.getAuthTag()]);
  }
  open(b) {
    const n = Number(b.readBigUInt64BE(0)), d = crypto.createDecipheriv('aes-256-gcm', this.s.down, Phone.iv(n));
    d.setAAD(Buffer.from('job')); d.setAuthTag(b.subarray(-16));
    return JSON.parse(Buffer.concat([d.update(b.subarray(8, -16)), d.final()]).toString());
  }
  next(json, blob, wait = 20) { const data = this.seal(json, blob); return this.post(`/api/droid/next?sid=${this.s.sid}&n=${this.s.n}&wait=${wait}`, data); }
  /** 끊길 때까지 시키는 일을 한다 */
  async loop(world) {
    this.on = true;
    let back = [{ about: { name: '시험 폰' } }], wait = 0; // 붙었는지 바로 알게 첫 요청은 걸어 두지 않는다
    while (this.on) {
      const p = this.next(back[0], back[1], wait); this.cur = p; wait = 20;
      const r = await p;
      if (r.status !== 200) { this.end = r.status; break; }
      const j = this.open(r.body);
      if (!j.id) { back = [{}]; continue; }
      if (world.slow) await new Promise((done) => setTimeout(done, world.slow));
      try { const v = world.run(j); back = v?.blob ? [{ id: j.id, ok: true, value: v.value }, v.blob] : [{ id: j.id, ok: true, value: v ?? null }]; }
      catch (e) { back = [{ id: j.id, ok: false, error: String(e.message) }]; }
    }
  }
  stop() { this.on = false; this.cur?.cut(); }
}
