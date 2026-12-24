// 터미널 읽기와 디스크 포맷 승인 시험. 시험용 엔진과 터미널 두 종류를 띄운다. node tools/test-term.mjs
// 진짜 포맷은 하지 않는다: 시험 터미널의 format은 글만 찍는 함수로 바꿔 두고, 없는 드라이브 Q:를 쓴다.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

if (fs.existsSync('Q:\\')) { console.log('Q: 드라이브가 있어 시험하지 않음'); process.exit(1); }
const bin = path.resolve(import.meta.dirname, '../engine/target/release');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'pc-term-'));
const env = { ...process.env, PC_PIPE: '\\\\.\\pipe\\pc-engine-term', LOCALAPPDATA: tmp };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let bad = 0;
const check = (name, ok, extra = '') => { if (!ok) bad++; console.log(ok ? 'OK  ' : 'FAIL', name, ok ? '' : `\n${extra}`); };
const pc = (...a) => { const r = spawnSync(path.join(bin, 'pc.exe'), a, { env, encoding: 'utf8' }); return { code: r.status, out: (r.stdout + r.stderr).trim() }; };
const act = (...steps) => pc('do', JSON.stringify(steps));
const write = (f, t) => { fs.writeFileSync(path.join(tmp, f), '\ufeff' + t); return path.join(tmp, f); };
fs.writeFileSync(path.join(tmp, 'policy.toml'), 'stop_on_mouse = false\nask_window = false\n');
const shell = (title) => write(`${title}.ps1`, `$Host.UI.RawUI.WindowTitle = '${title}'
function global:format { "가짜 포맷 $args" }
function global:prompt { 'PS> ' }
"준비 $((Get-Command format).CommandType)"
`);
const form = write('form.ps1', `Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form -Property @{ Text='포맷 로컬 디스크 (Q:)'; Width=360; Height=260; StartPosition='Manual'; Location='900,300' }
$c = New-Object Windows.Forms.ComboBox -Property @{ Top=20; Left=20; Width=200; DropDownStyle='DropDownList' }; [void]$c.Items.Add('NTFS'); $c.SelectedIndex = 0; $f.Controls.Add($c)
$o = New-Object Windows.Forms.Label -Property @{ Text='대기'; Top=60; Left=20; Width=200 }; $f.Controls.Add($o)
$b = New-Object Windows.Forms.Button -Property @{ Text='시작(&S)'; Top=100; Left=20; Width=120 }; $b.Add_Click({ $o.Text = '눌림' }); $f.Controls.Add($b); $f.AcceptButton = $b
$k = New-Object Windows.Forms.Timer -Property @{ Interval=60000 }; $k.Add_Tick({ $f.Close() }); $k.Start()
[void]$f.ShowDialog()`);
const kids = [];
const up = (cmd, args, opt = {}) => { const p = spawn(cmd, args, { env, stdio: 'ignore', ...opt }); kids.push(p); return p; };
const find = async (t) => { for (let i = 0; i < 60; i++) { const w = pc('look').out.split('\n').find((l) => l.includes(`"${t}"`))?.split(' ')[0]; if (w) return w; await sleep(150); } throw new Error(`${t} 창이 없음`); };
const code = (r) => r.out.match(/\[(\w{4})\]/)?.[1];

try {
  up(path.join(bin, 'pc-engine.exe'), ['--pipe', env.PC_PIPE, '--log', path.join(tmp, 'log'), '--policy', path.join(tmp, 'policy.toml'), '--phone-file', path.join(tmp, 'phone.json')]);
  const run = (t) => ['pwsh', '-NoProfile', '-NoLogo', '-NoExit', '-File', shell(t)];
  up('wt.exe', ['-w', 'new', '--title', 'pc-term-wt', '--suppressApplicationTitle', ...run('pc-term-wt')]);
  up('pwsh', ['-NoProfile', '-Command', `Start-Process conhost.exe -ArgumentList '${run('pc-term-old').join(' ')}'`]);
  up('pwsh', ['-NoProfile', '-File', form]);
  for (let i = 0; i < 40 && pc('status').code; i++) await sleep(100); if (pc('status').code) throw new Error('시험용 엔진이 켜지지 않음');
  for (const [name, title] of [['Windows Terminal', 'pc-term-wt'], ['예전 콘솔', 'pc-term-old']]) {
    const w = await find(title);
    let r = await act({ wait_for: '준비', in: w, wait: 8000 }, { wait_for: 'PS>', in: w });
    r = pc('look', w);
    check(`${name}: 화면 읽기`, r.out.includes('  | 준비 Function') && r.out.includes('[터미널]'), r.out);
    if (!r.out.includes('준비 Function')) continue; // 가짜 format이 없으면 아무것도 치지 않는다
    r = act({ type: "echo (6*7) '한글 확인'", in: w }, { key: 'enter' });
    check(`${name}: 친 결과만 돌려줌`, r.code === 0 && r.out.includes('| 42') && r.out.includes('| 한글 확인') && !r.out.includes('준비'), r.out);
    r = act({ type: "1..80 | % { \"줄 $_\" }; sleep 1; '끝' + '났음'", in: w }, { key: 'enter' }, { wait_for: '끝났음', wait: 6000 });
    check(`${name}: 끝날 때까지 기다리기`, r.code === 0 && r.out.includes('| 줄 80') && r.out.includes('| 끝났음'), r.out);
    r = pc('look', w, '--all');
    check(`${name}: 위로 지나간 글`, r.out.includes('| 줄 3\n') && r.out.includes('| 준비 Function'), r.out.slice(0, 600));
    check(`${name}: 글자로 좁히기`, pc('look', w, '--find', '줄 79').out.split('\n').length === 3, pc('look', w, '--find', '줄 79').out);
    r = act({ type: 'format q: /q', in: w }, { key: 'enter' });
    const c = code(r);
    check(`${name}: 포맷은 물음`, r.code !== 0 && !!c && r.out.includes('디스크 포맷: format q: /q') && !pc('look', w).out.includes('가짜 포맷'), r.out);
    r = pc('approve', c, '응');
    check(`${name}: 승인하면 실행`, r.code === 0 && r.out.includes('| 가짜 포맷 q: /q'), r.out);
    r = act({ key: 'up', in: w }, { key: 'enter' });
    check(`${name}: 전에 친 포맷을 다시 불러도 물음`, r.code !== 0 && !!code(r), r.out);
    act({ key: 'esc', in: w });
    r = act({ type: 'echo 1\nformat q:\n', in: w });
    check(`${name}: 여러 줄에 섞여 있어도 물음`, r.code !== 0 && r.out.includes('디스크 포맷: format q:'), r.out);
    r = act({ type: `'x' > '${path.join(tmp, 'del.txt')}'; del '${path.join(tmp, 'del.txt')}'; '지' + '움'`, in: w }, { key: 'enter' });
    check(`${name}: 다른 명령은 안 물음`, r.code === 0 && r.out.includes('| 지움'), r.out);
    r = act({ type: 'exit', in: w }, { key: 'enter' });
    check(`${name}: 닫힌 창`, r.out.includes('창이 닫혔음'), r.out);
  }
  const f = await find('포맷 로컬 디스크 (Q:)');
  let r = pc('look', f);
  const b = r.out.split('\n').find((l) => l.includes('button "시작'))?.split(' ')[0];
  r = act({ click: b });
  check('포맷 창의 「시작」은 물음', r.code !== 0 && r.out.includes('디스크 포맷: 포맷 로컬 디스크 (Q:)') && pc('look', f).out.includes('대기'), r.out);
  r = act({ key: 'enter', in: f });
  check('포맷 창의 Enter도 물음', r.code !== 0 && !!code(r) && pc('look', f).out.includes('대기'), r.out);
  r = act({ key: 'alt+s', in: f });
  check('포맷 창의 Alt+S도 물음', r.code !== 0 && !!code(r) && pc('look', f).out.includes('대기'), r.out);
  r = pc('approve', code(r), '응');
  check('승인하면 눌림', r.code === 0 && r.out.includes('눌림'), r.out);
} catch (e) { bad++; console.log('FAIL', e.message); } finally {
  // 도중에 실패했으면 터미널이 남는다. 남은 창은 다음 시험이 잡는다
  for (const t of ['pc-term-wt', 'pc-term-old']) act({ close: t });
  for (const k of kids) k.kill();
  // 실패하면 콘솔 창이 남는다. 이 시험 폴더의 것만 닫는다
  spawnSync('pwsh', ['-NoProfile', '-Command', `Get-CimInstance Win32_Process -Filter "Name='pwsh.exe'" | Where-Object { $_.ProcessId -ne $PID -and $_.CommandLine -like '*${path.basename(tmp)}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }`]);
  await sleep(300);
  fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  console.log(bad ? `실패 ${bad}개` : '모두 통과');
  process.exit(bad ? 1 : 0);
}
