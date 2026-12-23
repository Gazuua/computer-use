// 글자를 알려 주지 않는 PC 창을 사진에서 읽어 조작하는 시험. 진짜 마우스를 쓴다. node tools/test-photo.mjs
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const bin = path.resolve(import.meta.dirname, '../engine/target/release'), tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-photo-'));
const env = { ...process.env, PC_PIPE: '\\\\.\\pipe\\pc-engine-photo', LOCALAPPDATA: tmp, PC_WHO: 'photo' }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${extra}`); };
const kids = [], up = (cmd, args) => { const p = spawn(cmd, args, { env, stdio: 'ignore', windowsHide: false }); kids.push(p); return p; };
const pc = (...a) => new Promise((done) => { const p = spawn(path.join(bin, 'pc.exe'), a, { env, cwd: tmp }); let o = ''; p.stdout.on('data', (d) => (o += d)); p.stderr.on('data', (d) => (o += d)); p.on('close', (code) => done({ code, out: o.trim() })); });
const act = (...s) => pc('do', JSON.stringify(s)), hits = path.join(tmp, 'hits.txt'), log = () => (fs.existsSync(hits) ? fs.readFileSync(hits, 'utf8').trim().split(/\s+/).filter(Boolean) : []);
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'ask_window = false\nstop_on_mouse = false\n');
fs.writeFileSync(hits, '');

// 모두 직접 그리는 창. 창틀 말고는 요소가 없다
const app = path.join(tmp, 'app.ps1');
fs.writeFileSync(app, '\ufeff' + `Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing,System.Drawing.Common,System.Drawing.Primitives,System.Windows.Forms.Primitives,System.ComponentModel.Primitives,System.Collections,Microsoft.Win32.Primitives @'
using System; using System.Drawing; using System.Windows.Forms;
public class Drawn : Form {
  string page = "home"; Font f = new Font("Malgun Gothic", 10f), big = new Font("Malgun Gothic", 15f, FontStyle.Bold);
  Rectangle send = new Rectangle(250, 150, 150, 40), take = new Rectangle(40, 150, 150, 40), bell = new Rectangle(560, 24, 30, 30), pay = new Rectangle(40, 260, 360, 44), back = new Rectangle(40, 330, 150, 40), wipe = new Rectangle(250, 330, 150, 40), hide = new Rectangle(420, 330, 150, 40);
  [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool SetWindowDisplayAffinity(IntPtr w, uint how);
  public Drawn() { Text = "pc-photo-app"; ClientSize = new Size(620, 420); StartPosition = FormStartPosition.Manual; Location = new Point(500, 260); BackColor = Color.White; DoubleBuffered = true; }
  void Btn(Graphics g, Rectangle r, string t, Color c, Color ink) { using (var b = new SolidBrush(c)) g.FillRectangle(b, r); var s = g.MeasureString(t, f); using (var b = new SolidBrush(ink)) g.DrawString(t, f, b, r.X + (r.Width - s.Width) / 2, r.Y + (r.Height - s.Height) / 2); }
  protected override void OnPaint(PaintEventArgs e) {
    var g = e.Graphics; g.TextRenderingHint = System.Drawing.Text.TextRenderingHint.AntiAliasGridFit; g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
    if (page == "blank") return;
    using (var p = new Pen(Color.FromArgb(40, 45, 55), 2)) { g.DrawArc(p, 566, 28, 18, 20, 180, 180); g.DrawLine(p, 566, 38, 566, 48); g.DrawLine(p, 584, 38, 584, 48); g.DrawLine(p, 562, 48, 588, 48); g.DrawLine(p, 572, 52, 578, 52); }
    if (page == "home") { g.DrawString("모으기 통장", big, Brushes.Black, 36, 24); g.DrawString("잔액", f, Brushes.DimGray, 40, 90); g.DrawString("512,340원", big, Brushes.Black, 200, 82); Btn(g, take, "가져오기", Color.FromArgb(232, 236, 243), Color.DarkBlue); Btn(g, send, "이체하기", Color.FromArgb(232, 236, 243), Color.DarkBlue); g.DrawString("최근 거래 내역이 없습니다", f, Brushes.DimGray, 40, 230); Btn(g, wipe, "빈 화면", Color.FromArgb(232, 236, 243), Color.Black); Btn(g, hide, "화면 가림", Color.FromArgb(232, 236, 243), Color.Black); }
    else if (page == "pin") { g.DrawString("계좌 비밀번호 네 자리", big, Brushes.Black, 36, 24); string k = "4907158362"; for (int i = 0; i < 10; i++) Btn(g, new Rectangle(40 + i % 5 * 100, 120 + i / 5 * 80, 80, 60), k.Substring(i, 1), Color.FromArgb(232, 236, 243), Color.Black); Btn(g, back, "뒤로", Color.FromArgb(232, 236, 243), Color.Black); }
    else { g.DrawString("이체 확인", big, Brushes.Black, 36, 24); string[] a = { "받는 분", "김철수", "이체금액", "50,000원", "수수료", "500원" }; for (int i = 0; i < 3; i++) { g.DrawString(a[i * 2], f, Brushes.DimGray, 40, 90 + i * 40); g.DrawString(a[i * 2 + 1], f, Brushes.Black, 300, 90 + i * 40); } Btn(g, pay, "이체하기", Color.FromArgb(20, 40, 200), Color.White); Btn(g, back, "뒤로", Color.FromArgb(232, 236, 243), Color.Black); }
  }
  protected override void OnMouseDown(MouseEventArgs e) {
    string h = bell.Contains(e.Location) ? "bell" : page == "home" ? (send.Contains(e.Location) ? "send" : take.Contains(e.Location) ? "take" : wipe.Contains(e.Location) ? "wipe" : hide.Contains(e.Location) ? "hide" : "none") : page == "blank" ? "touch" : (pay.Contains(e.Location) ? "paid" : back.Contains(e.Location) ? "back" : "none");
    System.IO.File.AppendAllText(@"${hits}", h + "\\n"); if (h == "wipe") page = "blank"; if (h == "touch") page = "home"; if (h == "hide") SetWindowDisplayAffinity(Handle, 1); if (h == "send") page = "send"; if (h == "back") page = page == "send" ? "pin" : "home"; if (page == "pin" && h == "none" && e.Y > 100 && e.Y < 270) System.IO.File.AppendAllText(@"${hits}", "key\\n"); Invalidate();
  }
}
'@
$k = New-Object Windows.Forms.Timer -Property @{ Interval=80000 }; $w = New-Object Drawn; $k.Add_Tick({ $w.Close() }); $k.Start(); [void]$w.ShowDialog()`);

try {
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', env.PC_PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'phone.json'), '--droid-file', path.join(tmp, 'droid.json')]);
  up('pwsh', ['-NoProfile', '-WindowStyle', 'Hidden', '-File', app]);
  let w;
  for (let i = 0; i < 80 && !w; i++) { w = (await pc('look')).out.split('\n').find((l) => l.includes('"pc-photo-app"'))?.split(' ')[0]; await sleep(150); }
  if (!w) throw new Error('시험 창이 안 뜸');
  await sleep(400);
  let t = Date.now(), o = (await pc('look', w)).out;
  check(`사진에서 읽음 (${Date.now() - t}ms)`, o.includes('[사진에서 읽음]') && o.includes('"512,340원"') && o.includes('"가져오기"') && /image \[이름 없음/.test(o) && o.includes('닫기'), o);
  check('다시 봐도 같은 번호', (await pc('look', w)).out.split('\n').slice(1).join() === o.split('\n').slice(1).join());
  const ref = (t) => o.split('\n').find((l) => l.includes(t))?.split(' ')[0];
  let r = (await act({ click: ref('"가져오기"'), in: w })).out;
  check('번호로 누름', log().join() === 'take', r + log());
  r = (await act({ click: 'text "이체하기"', in: w })).out;
  const c = r.match(/\[(\w{4})\]/)?.[1];
  check('이체하기는 승인을 물음', !!c && r.includes('이체하기') && r.includes('사진에서 읽음') && log().length === 1, r);
  r = (await pc('approve', c, '응')).out;
  check('승인하면 한 번 눌리고 새 화면을 읽음', log().join() === 'take,send' && r.includes('김철수') && r.includes('50,000원'), r + log());
  const s = await pc('shot', w, path.join(tmp, 'a.png')), size = s.out.match(/(\d+)x(\d+)/).slice(1).map(Number);
  // 창틀을 뺀 자리: 제목 표시줄이 위에, 테두리가 옆과 아래에 있다
  const at = (x, y) => [Math.round((size[0] - 620) / 2 + x), Math.round(size[1] - 420 - (size[0] - 620) / 2 + y)];
  r = (await act({ click: at(60, 270), in: w })).out;
  check('좌표로 단추의 빈 곳을 눌러도 승인에 받는 분과 금액', r.includes('승인 필요') && r.includes('김철수') && r.includes('50,000원') && r.includes('500원') && log().length === 2, r);
  r = (await act({ click: at(575, 38), as: '알림', in: w })).out;
  check('아이콘을 누르며 이름을 붙임', log().at(-1) === 'bell' && r.includes('image "알림"'), r + log());
  r = (await act({ click: 'text "뒤로"', in: w })).out;
  check('비밀번호 화면으로', log().at(-1) === 'back' && r.includes('비밀번호'), r + log());
  r = (await act({ click: at(80, 150), in: w })).out;
  const r2 = (await act({ click: at(180, 175), as: '구', in: w })).out;
  check('비밀번호 자판은 좌표로도 안 눌림', r.includes('사용자가 직접') && r2.includes('사용자가 직접') && log().at(-1) === 'back', r + r2 + log());
  r = (await act({ click: 'text "뒤로"', in: w }, { click: 'image "알림"' })).out;
  check('다른 화면에서도 그 이름으로 누름', log().slice(-2).join() === 'back,bell', r + log());
  r = (await act({ wait_for: '최근 거래', in: w })).out;
  check('글이 나타나기를 기다림', r.includes('만에 나타남'), r);
  r = (await act({ click: 'text "뒤로"', in: w, wait: 700 })).out;
  check('없는 것은 못 찾았다고 함', r.includes('실패') && log().at(-1) === 'bell', r);
  r = (await act({ set: ref('"512,340원"'), text: 'a', in: w })).out;
  check('사진에서 읽은 것에는 글을 바로 안 넣음', r.includes('type을 쓰세요'), r);
  r = (await act({ click: at(320, 350), in: w }, { click: at(120, 120) })).out;
  check('한 가지 색인 화면도 좌표로 누름', log().slice(-2).join() === 'wipe,touch', r + log());
  t = Date.now();
  r = (await act({ wait_for: '없는 글', in: w, wait: 1500 })).out;
  check('그대로인 화면은 다시 읽지 않고 기다림', r.includes('실패') && Date.now() - t < 3000, r);
  r = (await act({ click: at(490, 350), in: w })).out;
  const r3 = (await act({ click: at(60, 170), in: w })).out;
  check('찍기를 막은 창은 무엇인지 몰라 안 누름', log().at(-1) === 'hide' && r3.includes('찍기를 막아'), r + r3 + log());
  r = (await pc('save')).out;
  check('해낸 일은 붙인 이름으로 남음', r.includes('image \\"알림\\"') && !r.includes('"as"'), r);
} catch (e) { bad++; console.log('FAIL', e.message); } finally {
  await act({ close: 'pc-photo-app' });
  for (const k of kids) k.kill();
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);
