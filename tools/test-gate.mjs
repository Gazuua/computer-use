// 승인 비켜 가기 시험: 앱의 결제 단추를 여러 길로 눌러 본다. 모두 멈춰야 한다. 창을 앞에 띄운다. node tools/test-gate.mjs
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const bin = path.resolve(import.meta.dirname, '../engine/target/release'), tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-gate-'));
const env = { ...process.env, PC_PIPE: '\\\\.\\pipe\\pc-engine-gate', LOCALAPPDATA: tmp, PC_SAVED: path.join(tmp, 'saved') }, sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${extra}`); };
const kids = [], up = (cmd, args) => kids.push(spawn(cmd, args, { env, stdio: 'ignore', windowsHide: true }));
const pc = (...a) => new Promise((done) => { const p = spawn(path.join(bin, 'pc.exe'), a, { env, windowsHide: true }); let o = ''; p.stdout.on('data', (d) => (o += d)); p.stderr.on('data', (d) => (o += d)); p.on('close', (code) => done({ code, out: o.trim() })); });
const act = (...s) => pc('do', JSON.stringify(s));
const APP = 'pc-gate-app';
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'ask_window = false\n');
fs.writeFileSync(path.join(tmp, 'app.ps1'), '\ufeff' + `Add-Type -AssemblyName PresentationFramework
$w = [Windows.Markup.XamlReader]::Parse(@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml" Title="${APP}" Width="420" Height="520" Left="900" Top="200">
  <StackPanel Margin="12">
    <TextBlock Text="받는 분: 김시험"/><TextBlock Name="res" Text="안 눌림"/>
    <Button Name="pay" Height="44"><StackPanel><TextBlock Text="5,890원"/><TextBlock Text="결제하기"/></StackPanel></Button>
    <Button Name="hot" Height="30">송금하기(_Q)</Button>
    <Button Name="turn" Height="30">다음</Button>
    <Button Name="swap" Height="30">바꾸기</Button>
    <Button Name="count" Height="30">3개 남음</Button>
    <TextBox Name="memo" AutomationProperties.Name="메모" AcceptsReturn="True" Height="50"/>
    <TextBox Name="card" AutomationProperties.Name="카드 번호" Text="1234"/>
  </StackPanel>
</Window>
'@)
$res = $w.FindName('res')
foreach ($n in 'pay','hot') { $w.FindName($n).Add_Click({ param($s) $res.Text = '눌림 ' + $s.Name }) }
$w.FindName('turn').Add_Click({ $res.Text = '다음 눌림' })
$late = New-Object Windows.Threading.DispatcherTimer; $late.Interval = '0:0:1.2'; $late.Add_Tick({ $late.Stop(); $w.FindName('turn').Content = '새 이름'; $w.FindName('count').Content = '2개 남음' })
$w.FindName('swap').Add_Click({ $late.Start() })
$w.FindName('count').Add_Click({ $res.Text = '개수 눌림' })
$k = New-Object Windows.Threading.DispatcherTimer; $k.Interval = '0:1:0'; $k.Add_Tick({ $w.Close() }); $k.Start(); [void]$w.ShowDialog()`);

try {
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', env.PC_PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'none.json')]);
  up('pwsh', ['-NoProfile', '-STA', '-File', path.join(tmp, 'app.ps1')]);
  let o = '';
  for (let i = 0; i < 80; i++) { o = (await pc('look', APP)).out; if (o.includes('안 눌림')) break; await sleep(150); }
  const id = (t) => o.split('\n').find((l) => l.includes(t))?.match(/e\d+/)?.[0];
  const el = { won: id('"5,890원"'), pay: id('"결제하기"'), hot: id('"송금하기'), turn: id('button "다음"'), swap: id('"바꾸기"'), count: id('개 남음"'), card: id('"카드 번호"'), memo: id('edit "메모"') };
  check('요소를 다 찾음', Object.values(el).every(Boolean), o);
  check('카드번호 칸은 값을 보이지 않음', o.includes('"카드 번호" [비밀번호]') && !o.includes('1234'), o);
  const calm = async () => (await pc('look', APP)).out.includes('안 눌림');
  const asks = async (name, ...steps) => { const r = await act(...steps); check(name, r.code !== 0 && r.out.includes('승인 필요') && await calm(), r.out); return r.out; };

  o = await asks('단추 안의 글을 누르면 감싼 단추로 봄', { click: el.won });
  check('승인 화면에 그 창의 받는 사람이 나옴', o.includes('받는 분: 김시험') && o.includes(APP), o);
  await asks('끌기', { drag: el.pay, to: el.pay });
  await asks('안의 글을 끌기', { drag: el.won, to: el.memo });
  await asks('단축키(Alt+Q)', { key: 'alt+q', in: APP });
  // 결제 단추에 초점을 둔다: 메모 칸에서 거꾸로 옮겨 간다
  for (const k of ['enter', 'shift+enter', 'shift+space', 'space']) await asks(`초점이 있을 때 ${k}`, { click: el.memo, mouse: true }, { key: 'shift+tab' }, { key: 'shift+tab' }, { key: 'shift+tab' }, { key: 'shift+tab' }, { key: 'shift+tab' }, { key: k });
  await asks('초점이 있을 때 줄바꿈이 든 글', { type: '가\n', in: APP });
  let r = await act({ type: '9', into: el.card });
  check('카드번호 칸에는 못 씀', r.code !== 0 && r.out.includes('사용자가 직접 입력'), r.out);
  r = await act({ type: '첫 줄\n둘째 줄', into: el.memo });
  check('메모 칸에는 여러 줄도 들어감', r.code === 0 && r.out.includes('둘째 줄'), r.out);

  await act({ click: el.swap });
  await sleep(1300);
  r = await act({ click: el.turn });
  check('본 뒤에 이름이 바뀐 단추는 안 누름', r.code !== 0 && r.out.includes('바뀜') && await calm(), r.out);
  r = await act({ click: el.count });
  check('숫자만 바뀐 것은 누름', r.code === 0 && r.out.includes('개수 눌림'), r.out);
} catch (e) { bad++; console.log('FAIL', e.stack); } finally {
  for (const k of kids) k.kill();
  await sleep(300);
  try { fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch { /* 닫히는 중이면 둔다 */ }
}
console.log(bad ? `실패 ${bad}개` : '모두 통과');
process.exit(bad ? 1 : 0);
