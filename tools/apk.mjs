// 폰 앱 만들기 → %LOCALAPPDATA%\pc-relay\app 의 apk 와 버전(json)
//   node tools/apk.mjs       승인 앱 (pc-approve.apk · app.json)
//   node tools/apk.mjs ctl   폰 조작 앱 (pc-phone.apk · ctl.json)
//   서버 주소는 중계의 config.json 에서 읽어 앱에 넣는다. 버전은 만들 때마다 1씩
//   서명 열쇠 release.jks · keystore.json 은 같은 폴더에 처음 한 번 만든다. 잃으면 새 버전이 덮어 깔리지 않는다
// Gradle 데몬을 남기지 않고 gradlew --stop 은 쓰지 않는다 (이 PC 의 다른 빌드를 끊는다). SDK 에 새로 설치하지 않는다
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const die = (m) => { console.error(m); process.exit(1); };
const json = (f) => { try { return JSON.parse(fs.readFileSync(f, 'utf8')); } catch { return null; } };
const local = process.env.LOCALAPPDATA, relay = path.join(local, 'pc-relay'), out = path.join(relay, 'app');
const host = json(path.join(relay, 'config.json'))?.host || '';
if (!/^[A-Za-z0-9.-]+:\d+$/.test(host)) die('서버 주소 없음: pc-relay --setup 부터');
const env = { ...process.env, JAVA_HOME: process.env.JAVA_HOME || path.join(local, 'Android/jdk'), ANDROID_HOME: process.env.ANDROID_HOME || path.join(local, 'Android/sdk') };
env.ANDROID_SDK_ROOT = env.ANDROID_HOME;
for (const k of ['JAVA_HOME', 'ANDROID_HOME']) if (!fs.existsSync(env[k])) die(`${k} 없음`);

fs.mkdirSync(out, { recursive: true });
const ks = path.join(out, 'release.jks'), meta = path.join(out, 'keystore.json');
if (fs.existsSync(ks) !== fs.existsSync(meta)) die('서명 열쇠가 반만 있음');
if (!fs.existsSync(ks)) {
  const pass = crypto.randomBytes(18).toString('hex');
  const r = spawnSync(path.join(env.JAVA_HOME, 'bin/keytool.exe'), ['-genkeypair', '-keystore', ks, '-storetype', 'PKCS12', '-storepass:env', 'PA_KS_PASS', '-alias', 'approve', '-keyalg', 'RSA', '-keysize', '2048', '-validity', '36500', '-dname', 'CN=pc-approve'], { env: { ...env, PA_KS_PASS: pass }, stdio: ['ignore', 'inherit', 'inherit'] });
  if (r.status !== 0) die('서명 열쇠를 못 만듦');
  fs.writeFileSync(meta, JSON.stringify({ pass }));
}
Object.assign(env, { PA_KS_PATH: ks, PA_KS_PASS: json(meta).pass });

const what = process.argv[2] || 'app', file = { app: 'pc-approve.apk', ctl: 'pc-phone.apk' }[what];
if (!file) die(`모르는 앱: ${what}`);
const code = (json(path.join(out, `${what}.json`))?.code || 0) + 1, version = `1.${code}`;
const dir = path.resolve(import.meta.dirname, '../phone');
const g = spawnSync('cmd.exe', ['/d', '/c', path.join(dir, 'gradlew.bat'), `:${what}:assembleRelease`, `-PpaServer=https://${host}`, `-PpaVersion=${version}`, `-PpaCode=${code}`, '--console=plain', '-q'], { cwd: dir, env, stdio: 'inherit' });
if (g.status !== 0) die('빌드 실패');
const apk = path.join(dir, `${what}/build/outputs/apk/release/${what}-release.apk`);
fs.copyFileSync(apk, path.join(out, file));
fs.writeFileSync(path.join(out, `${what}.json`), JSON.stringify({ version, code }));
console.log(`v${version} · ${Math.round(fs.statSync(apk).size / 1024)}KB`);
