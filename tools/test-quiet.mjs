// 뒤에서 조작하기 시험: 사용자가 다른 창을 쓰고 마우스를 움직이는 동안 앱을 조작한다. 진짜 마우스를 쓴다. node tools/test-quiet.mjs
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const bin = path.resolve(import.meta.dirname, '../engine/target/release'), tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-quiet-'));
const env = { ...process.env, PC_PIPE: '\\\\.\\pipe\\pc-engine-quiet', LOCALAPPDATA: tmp }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${typeof extra === 'string' ? extra : JSON.stringify(extra)}`); };
const kids = [], up = (cmd, args, opt = {}) => { const p = spawn(cmd, args, { env, stdio: 'ignore', ...opt }); kids.push(p); return p; };
const pc = (...a) => new Promise((done) => { const p = spawn(path.join(bin, 'pc.exe'), a, { env }); let o = ''; p.stdout.on('data', (d) => (o += d)); p.stderr.on('data', (d) => (o += d)); p.on('close', (code) => done({ code, out: o.trim() })); });
const act = (...s) => pc('do', JSON.stringify(s));
const script = (n, t) => { const f = path.join(tmp, n); fs.writeFileSync(f, '\ufeff' + t); return f; };
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'ask_window = false\nask = ["결제하기"]\n');

const app = script('app.ps1', `Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form -Property @{ Text='pc-quiet-app'; Width=520; Height=560; StartPosition='Manual'; Location='900,200' }
function add($t, $y, $p) { $c = New-Object "Windows.Forms.$t" -Property $p; $c.Left = 20; $c.Top = $y; $f.Controls.Add($c); $c }
$name = add TextBox 20 @{ Width=200; AccessibleName='이름' }
$ok = add Button 50 @{ Text='저장'; Width=100; Height=30 }
$res = add Label 90 @{ Text='결과 없음'; Width=400 }
$memo = add TextBox 120 @{ Width=300; Height=60; Multiline=$true; AccessibleName='메모' }
$rich = add RichTextBox 190 @{ Width=300; Height=50; AccessibleName='서식' }
$pw = add TextBox 250 @{ Width=200; UseSystemPasswordChar=$true; AccessibleName='암호' }
$chk = add CheckBox 280 @{ Text='동의'; Width=100 }
$list = add ListBox 310 @{ Width=200; Height=90; AccessibleName='목록' }; 1..80 | % { [void]$list.Items.Add("줄 $_") }
$lab = add Label 410 @{ Text='그림 단추'; Width=120; Height=24; BorderStyle='FixedSingle' }
$cnt = add Label 440 @{ Text='진짜 0'; Width=200 }
$pay = add Button 470 @{ Text='결제하기'; Width=100; Height=30 }
$ok.Add_Click({ $res.Text = '저장됨 ' + $name.Text }); $f.AcceptButton = $ok
$script:n = 0; $lab.Add_MouseClick({ $script:n++; $cnt.Text = "진짜 $script:n" })
$pay.Add_Click({ $res.Text = '결제됨' })
$k = New-Object Windows.Forms.Timer -Property @{ Interval=90000 }; $k.Add_Tick({ $f.Close() }); $k.Start(); [void]$f.ShowDialog()`);
// 사용자인 척: 자기 창에 머물고, 시키면 마우스를 움직인다. 엔진이 보낸 입력이 아니므로 엔진은 사용자로 본다
const user = script('user.ps1', `Add-Type -ReferencedAssemblies System.Windows.Forms,System.Drawing,System.Windows.Forms.Primitives,System.ComponentModel.Primitives,System.Threading.Thread,System.Console,System.Drawing.Primitives -TypeDefinition @'
using System; using System.Text; using System.Threading; using System.Windows.Forms; using System.Runtime.InteropServices;
public class U {
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
  [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int c);
  static volatile int until;
  public static void Run() {
    var f = new Form { Text = "pc-quiet-user", Width = 420, Height = 260, StartPosition = FormStartPosition.Manual, Left = 300, Top = 200 };
    var t = new TextBox { Dock = DockStyle.Fill, Multiline = true }; f.Controls.Add(t);
    new Thread(() => { int i = 0; while (true) { if (Environment.TickCount < until) { i++; mouse_event(1, i % 20 < 10 ? 6 : -6, 0, 0, UIntPtr.Zero); } Thread.Sleep(30); } }) { IsBackground = true }.Start();
    new Thread(() => { string l; Thread.Sleep(300); while ((l = Console.ReadLine()) != null) {
      var a = l.Split(' '); string o = "ok";
      if (a[0] == "move") until = Environment.TickCount + int.Parse(a[1]);
      if (a[0] == "at") SetCursorPos(int.Parse(a[1]), int.Parse(a[2]));
      if (a[0] == "min") ShowWindow(FindWindow(null, a[1]), 6);
      if (a[0] == "mine") { mouse_event(1, 0, 0, 0, UIntPtr.Zero); f.Invoke((Action)(() => { SetForegroundWindow(f.Handle); f.Activate(); t.Focus(); })); }
      if (a[0] == "see") { var s = new StringBuilder(200); GetWindowText(GetForegroundWindow(), s, 200); o = s + "|" + Cursor.Position.X + "," + Cursor.Position.Y + "|" + (string)f.Invoke((Func<string>)(() => t.Text)); }
      Console.WriteLine(o); Console.Out.Flush(); }
      Environment.Exit(0); }) { IsBackground = true }.Start();
    Application.Run(f);
  }
}
'@
[Console]::OutputEncoding = [Text.Encoding]::UTF8
[U]::Run()`);

try {
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', env.PC_PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'none.json')]);
  up('pwsh', ['-NoProfile', '-File', app]);
  const u = up('pwsh', ['-NoProfile', '-File', user], { stdio: ['pipe', 'pipe', 'inherit'] });
  let left = '';
  const waits = [];
  u.stdout.setEncoding('utf8');
  u.stdout.on('data', (d) => { const v = (left + d).split(/\r?\n/); left = v.pop(); for (const l of v) waits.shift()?.(l); });
  // 움직이기 시작한 뒤에 돌아온다. 명령이 먼저 닿으면 엔진에게는 손이 멎어 있던 것이 된다
  const tell = (l) => new Promise((r) => { waits.push(r); u.stdin.write(l + '\n'); }).then(async (o) => { if (l.startsWith('move')) await sleep(120); return o; });
  const see = async () => { const [front, at, text] = (await tell('see')).split('|'); return { front, at: at.split(',').map(Number), text }; };
  for (let i = 0; i < 100; i++) { const o = (await pc('look')).out; if (o.includes('pc-quiet-app') && o.includes('pc-quiet-user')) break; await sleep(150); }
  await tell('mine');
  await sleep(200);
  check('준비: 사용자 창이 앞', (await see()).front === 'pc-quiet-user', await see());
  let r = await pc('look', 'pc-quiet-app');
  const id = (t) => r.out.split('\n').find((l) => l.includes(t))?.match(/e\d+/)?.[0];
  const el = { name: id('edit "이름"'), ok: id('button "저장"'), memo: id('"메모"'), rich: id('doc "RichEdit'), pw: id('"암호"'), chk: id('check "동의"'), row: id('item "줄 2"'), lab: id('text "그림 단추"'), pay: id('button "결제하기"') };
  check('요소를 다 찾음', Object.values(el).every(Boolean), r.out);

  // 마우스가 계속 움직이는 동안
  await tell('move 6000');
  let t = Date.now();
  r = await act({ type: '홍길동', into: el.name }, { click: el.ok }, { click: el.chk }, { type: '첫 줄\n둘째 줄', into: el.memo }, { type: '서식 글 - 1', into: el.rich }, { scroll: el.row, amount: 5 });
  check('쓰는 동안에도 멈추지 않음', r.code === 0 && Date.now() - t < 5000, r.out);
  check('뒤에서 쓰고 누름', r.out.includes('저장됨 홍길동') && r.out.includes('check "동의" [켜짐]') && r.out.includes('서식 글 - 1'), r.out);
  check('뒤에서 굴림', /6 scroll: 5칸, 위치 [1-9]/.test(r.out), r.out);
  r = await act({ click: el.name }, { type: '님', in: 'pc-quiet-app' }, { key: 'enter' });
  check('칸을 고르고 이어 치고 엔터', r.code === 0 && r.out.includes('저장됨 홍길동님'), r.out);
  r = await act({ type: 'x', into: el.pw });
  check('비밀번호 칸은 뒤에서도 거절', r.code !== 0 && r.out.includes('사용자가 직접 입력'), r.out);
  r = await act({ click: el.pay });
  check('승인할 것은 뒤에서도 물음', r.code !== 0 && r.out.includes('승인 필요') && !r.out.includes('결제됨'), r.out);
  let s = await see();
  check('사용자 창은 그대로', s.front === 'pc-quiet-user' && s.text === '', s);
  await tell('min pc-quiet-app');
  await sleep(400);
  r = await pc('look', 'pc-quiet-app');
  check('최소화된 창도 뒤에서 읽음', r.out.includes('저장됨 홍길동님') && (await see()).front === 'pc-quiet-user', r.out);

  // 앞에서 해야만 하는 것: 손이 멎기를 기다렸다가 하고 돌려놓는다
  await sleep(300);
  await tell('at 500 420');
  await tell('move 2500');
  t = Date.now();
  r = await act({ click: el.lab });
  const took = Date.now() - t;
  s = await see();
  check('앞에서 할 일은 손이 멎은 뒤에', r.code === 0 && r.out.includes('진짜 1') && took > 3000 && took < 9000, { took, out: r.out });
  check('끝나면 쓰던 창으로', s.front === 'pc-quiet-user', s);
  check('마우스도 제자리로', Math.abs(s.at[0] - 500) < 80 && Math.abs(s.at[1] - 420) < 5, s);
  const going = act({ click: el.lab }, { wait: 1500 }, { click: el.lab });
  for (let i = 0; i < 60 && (await see()).front !== 'pc-quiet-app'; i++) await sleep(50);
  await sleep(200);
  await tell('at 700 600');
  r = await going;
  check('앞에서 하는 동안 마우스를 움직이면 멈춤', r.code !== 0 && r.out.includes('마우스를 움직여 멈춤'), r.out);
  check('멈춰도 쓰던 창으로', (await see()).front === 'pc-quiet-user', await see());
  r = await act({ focus: 'pc-quiet-app' });
  check('앞으로 가져오라고 하면 그대로 둠', (await see()).front === 'pc-quiet-app', r.out);
  await tell('mine');

  // 새로 여는 프로그램
  if (spawnSync('tasklist', ['/FI', 'IMAGENAME eq charmap.exe'], { encoding: 'latin1' }).stdout.includes('charmap')) console.log('문자표가 이미 열려 있어 건너뜀');
  else {
    r = await act({ open: 'charmap.exe' });
    s = await see();
    check('새 창이 떠도 쓰던 창이 앞', r.code === 0 && s.front === 'pc-quiet-user', { out: r.out, s });
    r = await pc('look', 'charmap');
    const box = r.out.split('\n').find((l) => /edit /.test(l))?.match(/e\d+/)?.[0];
    r = await act({ type: 'abc', into: box });
    check('예전 앱의 칸에도 뒤에서', r.code === 0 && r.out.includes('뒤에서') && (await see()).front === 'pc-quiet-user', r.out);
    spawnSync('taskkill', ['/IM', 'charmap.exe', '/F']);
  }

  // 끝까지 손을 떼지 않으면
  await tell('move 23000');
  t = Date.now();
  r = await act({ click: el.lab });
  check('계속 쓰는 중이면 나서지 않음', r.code !== 0 && r.out.includes('계속 쓰는 중') && Date.now() - t > 19_000 && (await see()).front === 'pc-quiet-user', r.out);
  u.stdin.end();
} catch (e) { bad++; console.log('FAIL', e.stack); } finally {
  for (const k of kids) k.kill();
  await sleep(300);
  try { fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { /* 닫히는 중이면 둔다 */ }
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);
