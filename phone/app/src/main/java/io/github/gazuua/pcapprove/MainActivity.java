package io.github.gazuua.pcapprove;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.view.HapticFeedbackConstants;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.window.OnBackInvokedDispatcher;

import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;

/**
 * 화면: 앱 안에 든 화면(assets/web)만 띄운다. 바깥 주소는 하나도 열지 않는다
 * - 화면은 그리기만 한다. 승인 · 거절 · 권한은 Bridge 로 여기에 부탁한다
 * - 승인은 지문 창(Signer)을 거쳐야 PC 로 간다
 */
public class MainActivity extends Activity {
    static final String EXTRA_APPROVE = "approve", EXTRA_HAND = "hand";
    private static final String HOME = "https://app.invalid/";
    private static final int REQ_NOTIFY = 1;
    private static volatile WeakReference<MainActivity> now = new WeakReference<>(null);

    private FrameLayout root;
    private WebView web;
    private volatile boolean front;
    private static final long IDLE_MS = 5 * 60_000L; // 원격 화면을 켜 둔 채 내려놓으면 이만큼 뒤에 폰이 꺼지게 둔다
    private boolean asking, ready;
    private int opening; // 원격 화면을 여는 차례. 여는 중에 그만두면 올라간다
    private final Runnable idle = () -> getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    private String want = ""; // 알림의 「승인」으로 열렸다: 그 번호가 오면 바로 지문 창
    private String wantHand = ""; // 「직접 할 일」 알림으로 열렸다: 화면이 준비되면 그 일을 연다

    /** 상태가 바뀌었다 (어느 스레드에서든) */
    static void changed() {
        final MainActivity a = now.get();
        if (a != null) a.runOnUiThread(a::redraw);
    }

    /** 이 앱이 앞에 있는지 */
    static boolean shown() {
        final MainActivity a = now.get();
        return a != null && a.front;
    }

    /** 화면에 짧은 글 (어느 스레드에서든) */
    static void say(String text) {
        final MainActivity a = now.get();
        if (a != null) a.runOnUiThread(() -> a.toast(text));
    }

    @SuppressLint("SetJavaScriptEnabled")
    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        now = new WeakReference<>(this);
        getWindow().setDecorFitsSystemWindows(false);
        root = new FrameLayout(this);
        web = new WebView(this);
        root.addView(web, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(root);
        root.setOnApplyWindowInsetsListener((v, in) -> {
            Insets b = in.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            v.setPadding(b.left, b.top, b.right, b.bottom);
            return WindowInsets.CONSUMED;
        });
        applyTheme();
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setTextZoom(100); // 글자 크기는 화면이 스스로 맞춘다 (state.scale)
        web.addJavascriptInterface(new Bridge(), "pcApp");
        web.setWebViewClient(new Client());
        web.loadUrl(HOME + "index.html");
        if (Build.VERSION.SDK_INT >= 33) getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        new Thread(() -> {
            Signer.prepare(getApplicationContext());
            changed();
        }).start();
        take(getIntent());
        if (!Prefs.asked(this)) askNotify(); // 처음 한 번: 알림 권한 → 배터리 제한
    }

    private static String code(Intent i, String extra) {
        String c = i == null ? null : i.getStringExtra(extra);
        if (i != null) i.removeExtra(extra);
        return c != null && c.matches("[a-z0-9]{4}") ? c : "";
    }

    private void take(Intent i) {
        want = code(i, EXTRA_APPROVE);
        wantHand = code(i, EXTRA_HAND);
    }

    @Override
    protected void onNewIntent(Intent i) {
        super.onNewIntent(i);
        setIntent(i);
        take(i);
        js("window.pcAsk&&pcAsk()");
    }

    @Override
    protected void onStart() {
        super.onStart();
        web.onResume();
        LinkService.fresh(this);
    }

    @Override
    protected void onStop() {
        web.onPause();
        super.onStop();
    }

    @Override
    protected void onResume() {
        super.onResume();
        front = true;
        redraw();
    }

    @Override
    protected void onPause() {
        front = false;
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (now.get() == this) now = new WeakReference<>(null);
        root.removeAllViews();
        web.destroy();
        super.onDestroy();
    }

    @Override
    public void onConfigurationChanged(Configuration c) {
        super.onConfigurationChanged(c);
        getTheme().rebase();
        applyTheme();
        redraw();
    }

    private void js(String code) {
        if (ready) web.evaluateJavascript(code, null);
    }

    private void redraw() {
        if (isDestroyed() || !front) return; // 앞에 오면 onResume 이 다시 그린다
        js("window.pcChanged&&pcChanged()");
        Intent install = front ? Updater.confirm(this) : null;
        if (install != null) go(install);
        if (front && !want.isEmpty() && Board.open(want) != null) {
            String code = want;
            want = "";
            approve(code);
        }
        JSONObject hand = Board.hand();
        if (front && ready && !wantHand.isEmpty() && hand != null && wantHand.equals(hand.optString("code"))) {
            String code = wantHand;
            wantHand = "";
            js("window.pcHandOpen&&pcHandOpen(" + JSONObject.quote(code) + ")");
        }
    }

    /** 원격 화면이 열리고 닫힐 때. 그동안 폰 화면을 끄지 않고 · 화면 갈무리와 최근 앱 그림에 남기지 않는다 */
    private void handChanged(String why) {
        if (isDestroyed()) return;
        boolean on = Remote.now != null;
        int f = WindowManager.LayoutParams.FLAG_SECURE | WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON;
        getWindow().setFlags(on ? f : 0, f);
        root.removeCallbacks(idle);
        if (on) root.postDelayed(idle, IDLE_MS);
        js("window.pcHand&&pcHand(" + on + "," + JSONObject.quote(why) + ")");
    }

    @Override
    public void onUserInteraction() {
        super.onUserInteraction();
        if (Remote.now == null) return;
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        root.removeCallbacks(idle);
        root.postDelayed(idle, IDLE_MS);
    }

    /** code 가 비면 내가 여는 것: PC 에 번호부터 받는다 · w h 는 그림이 들어갈 자리 */
    private void hand(String code, int w, int h) {
        if (asking || !front) {
            handChanged("");
            return;
        }
        asking = true;
        final int turn = ++opening;
        new Thread(() -> {
            Remote r = null;
            JSONObject card = code.isEmpty() ? null : Board.hand();
            String why = "이미 끝난 요청";
            try {
                if (code.isEmpty()) {
                    JSONObject a = Net.post("/api/hand", new JSONObject());
                    if (a.optBoolean("ok")) card = new JSONObject(a.getString("text"));
                    else why = a.length() == 0 ? "응답 없음" : a.optString("text");
                } else if (card != null && !code.equals(card.optString("code"))) card = null;
                if (card != null) r = new Remote(card);
            } catch (Exception e) {
                why = "안 됨 · 열쇠를 못 만듦";
            }
            final Remote to = r;
            final JSONObject ask = card;
            final String no = why;
            runOnUiThread(() -> {
                if (turn != opening) return; // 그새 그만뒀다
                if (to == null || isDestroyed()) {
                    asking = false;
                    handChanged(no);
                    return;
                }
                Signer.ask(this, ask, "pc-hand\n" + to.text(), (sig, bad) -> {
                    asking = false;
                    if (sig == null) handChanged(bad);
                    else new Thread(() -> {
                        String fail;
                        try {
                            fail = to.open(sig, w, h);
                        } catch (Exception e) {
                            fail = "응답 없음";
                        }
                        if (fail.isEmpty()) Notices.cancel(this, to.code);
                        final String t = fail;
                        runOnUiThread(() -> {
                            if (turn == opening) handChanged(t);
                            else if (t.isEmpty()) end(to, false);
                        });
                    }).start();
                });
            });
        }).start();
    }

    private static void end(Remote r, boolean ok) {
        try {
            r.send(new JSONObject().put("t", "end").put("ok", ok), null);
        } catch (Exception e) {
            // 못 보내면 PC 가 3분 뒤 스스로 끝낸다
        }
        r.close();
    }

    private void toast(String text) {
        if (!isDestroyed()) js("window.pcToast&&pcToast(" + JSONObject.quote(text) + ")");
    }

    private void approve(String code) {
        JSONObject open = Board.open(code);
        if (asking || !front) return;
        if (open == null) {
            toast("이미 끝난 요청");
            return;
        }
        asking = true;
        Signer.ask(this, open, (sig, why) -> {
            asking = false;
            if (sig == null) {
                if (!why.isEmpty()) toast(why);
                return;
            }
            send("/api/sign", code, sig, "승인");
        });
    }

    private void send(String path, String code, String sig, String name) {
        new Thread(() -> {
            JSONObject r = new JSONObject();
            try {
                JSONObject b = new JSONObject().put("code", code);
                if (sig != null) b.put("sig", sig);
                r = Net.post(path, b);
            } catch (Exception e) {
                // 아래에서 응답 없음으로
            }
            // 끊겨서 답을 못 받으면 PC 는 했을 수 있다
            String t = r.length() == 0 ? name + " · 응답 없음" : r.optBoolean("ok") ? r.optString("text") : name + " 안 됨 · " + r.optString("text");
            if (r.length() > 0) Notices.cancel(this, code);
            runOnUiThread(() -> toast(t));
        }).start();
    }

    private boolean night() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    private void applyTheme() {
        int bg = getColor(R.color.bg);
        root.setBackgroundColor(bg);
        web.setBackgroundColor(bg);
        WindowInsetsController c = getWindow().getInsetsController();
        if (c != null) {
            int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
            c.setSystemBarsAppearance(night() ? 0 : light, light);
        }
    }

    private void back() {
        if (!ready) {
            moveTaskToBack(true);
            return;
        }
        web.evaluateJavascript("!!(window.pcBack&&pcBack())", v -> {
            if (!"true".equals(v)) moveTaskToBack(true);
        });
    }

    @Override
    @SuppressWarnings("deprecation")
    @SuppressLint("GestureBackNavigation")
    public void onBackPressed() {
        back(); // 안드로이드 12 까지
    }

    private void go(Intent i) {
        try {
            startActivity(i);
        } catch (Exception e) {
            // 열 화면이 없다
        }
    }

    private boolean notifyOk() {
        return getSystemService(NotificationManager.class).areNotificationsEnabled();
    }

    private boolean batteryOk() {
        return getSystemService(PowerManager.class).isIgnoringBatteryOptimizations(getPackageName());
    }

    /** 깔려 있는 「폰 조작」 앱 { code, version } · 없으면 null */
    private Object ctl() {
        try {
            PackageInfo p = getPackageManager().getPackageInfo(Updater.CTL, 0);
            return new JSONObject().put("code", p.getLongVersionCode()).put("version", p.versionName);
        } catch (Exception e) {
            return JSONObject.NULL;
        }
    }

    /** 알림 권한: 물을 수 있으면 묻고 · 다시 못 묻게 됐으면 이 앱의 알림 설정을 연다 */
    private void askNotify() {
        if (notifyOk()) {
            Prefs.setAsked(this);
            askBattery();
            return;
        }
        boolean canAsk = Build.VERSION.SDK_INT >= 33 && (!Prefs.asked(this) || shouldShowRequestPermissionRationale(Manifest.permission.POST_NOTIFICATIONS));
        Prefs.setAsked(this);
        if (canAsk) requestPermissions(new String[] {Manifest.permission.POST_NOTIFICATIONS}, REQ_NOTIFY);
        else go(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, getPackageName()));
    }

    @SuppressLint("BatteryLife")
    private void askBattery() {
        if (!batteryOk()) go(new Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:" + getPackageName())));
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] perms, int[] results) {
        super.onRequestPermissionsResult(code, perms, results);
        if (code != REQ_NOTIFY) return;
        Notices.updateLink(this, LinkService.state); // 권한이 없던 동안 못 띄운 것
        Notices.sync(this);
        askBattery();
        redraw();
    }

    /** 앱 안의 파일만 준다 */
    private final class Client extends WebViewClient {
        private final Map<String, String> types = new HashMap<>();

        Client() {
            types.put("html", "text/html");
            types.put("css", "text/css");
            types.put("js", "text/javascript");
            types.put("woff2", "font/woff2");
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest r) {
            String u = r.getUrl().toString(), name = u.startsWith(HOME) ? u.substring(HOME.length()) : "";
            String type = types.get(name.substring(name.lastIndexOf('.') + 1));
            Map<String, String> h = new HashMap<>();
            if (name.startsWith("frame?")) return frame(r.getUrl());
            if (name.matches("sheets|sheet\\?id=\\d{1,18}")) return data(name, null);
            if (name.matches("row\\?id=\\d{1,18}&gone=[01]")) return data(name, new JSONObject());
            h.put("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'");
            if (type != null && name.matches("[A-Za-z0-9.-]+")) {
                try {
                    return new WebResourceResponse(type, type.startsWith("text/") ? "utf-8" : null, 200, "OK", h, getAssets().open("web/" + name));
                } catch (Exception e) {
                    // 없는 파일
                }
            }
            return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", h, new ByteArrayInputStream(new byte[0]));
        }

        /** 모아 둔 결과. PC 의 답을 그대로 준다 · body 가 있으면 고치는 것 */
        private WebResourceResponse data(String name, JSONObject body) {
            int code = 503;
            byte[] b = "{}".getBytes(StandardCharsets.UTF_8);
            try {
                Net.Raw got = Net.raw("/api/" + name, body);
                code = got.code;
                b = got.body;
            } catch (Exception e) {
                // 화면이 못 닿음으로 보여 준다
            }
            Map<String, String> h = new HashMap<>();
            h.put("Cache-Control", "no-store");
            return new WebResourceResponse("application/json", "utf-8", code, code == 200 ? "OK" : "No", h, new ByteArrayInputStream(b));
        }

        /** 원격 화면의 그림 한 장. 바뀔 때까지 붙잡혀 있는다 */
        private WebResourceResponse frame(Uri u) {
            int code = 410;
            byte[] b = new byte[0];
            Remote r = Remote.now;
            if (r != null) {
                try {
                    byte[] got = r.frame(Long.parseLong(u.getQueryParameter("s")));
                    if (got != null) {
                        code = 200;
                        b = got;
                    } else if (!r.mine) runOnUiThread(() -> handChanged("PC에서 끝남"));
                } catch (Exception e) {
                    code = 503;
                }
            }
            Map<String, String> h = new HashMap<>();
            h.put("Cache-Control", "no-store");
            return new WebResourceResponse("application/octet-stream", null, code, code == 200 ? "OK" : "No", h, new ByteArrayInputStream(b));
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            return true;
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            ready = true;
            if (Remote.now != null) handChanged(""); // 화면만 다시 만들어졌다
            redraw();
        }
    }

    /** 화면이 부르는 것 (window.pcApp) */
    private final class Bridge {
        @JavascriptInterface
        public String state() {
            try {
                JSONObject b = Board.get(), hand = Board.hand();
                JSONObject key = new JSONObject().put("digits", Signer.digits()).put("err", Signer.error());
                return new JSONObject().put("link", LinkService.state).put("opens", Board.opens())
                        .put("hand", hand == null ? JSONObject.NULL : hand).put("live", b.optString("live"))
                        .put("recent", b.optJSONArray("recent")).put("phone", Board.phone()).put("app", b.optInt("app"))
                        .put("key", key).put("notify", notifyOk()).put("battery", batteryOk())
                        .put("version", BuildConfig.VERSION_NAME).put("code", BuildConfig.VERSION_CODE).put("get", Updater.pct).put("what", Updater.what)
                        .put("ctl", b.optInt("ctl")).put("ctlHas", ctl())
                        .put("dark", night()).put("scale", getResources().getConfiguration().fontScale).toString();
            } catch (Exception e) {
                return "{}";
            }
        }

        @JavascriptInterface
        public void approve(String code) {
            runOnUiThread(() -> MainActivity.this.approve(code));
        }

        @JavascriptInterface
        public void deny(String code) {
            send("/api/deny", code, null, "거절");
        }

        /** 원격 화면을 연다 (code 가 비면 내가 여는 것) */
        @JavascriptInterface
        public void handOpen(String code, int w, int h) {
            runOnUiThread(() -> hand(code, w, h));
        }

        /** 입력 하나. id 가 있으면 답을 pcReply(id, 답) 으로 */
        @JavascriptInterface
        public void handSend(String event, int id) {
            Remote r = Remote.now;
            if (r == null) return;
            try {
                r.send(new JSONObject(event), id == 0 ? null : a -> runOnUiThread(() -> js("window.pcReply&&pcReply(" + id + "," + a + ")")));
            } catch (Exception e) {
                // 형식이 틀린 것은 보내지 않는다
            }
        }

        @JavascriptInterface
        public void handEnd(boolean ok) {
            runOnUiThread(() -> {
                Remote r = Remote.now;
                if (r != null) end(r, ok);
                else { // 아직 여는 중
                    opening++;
                    asking = false;
                }
                handChanged("");
            });
        }

        @JavascriptInterface
        public void keyboard(boolean show) {
            runOnUiThread(() -> {
                InputMethodManager m = getSystemService(InputMethodManager.class);
                if (!show) m.hideSoftInputFromWindow(web.getWindowToken(), 0);
                else {
                    web.requestFocus();
                    m.showSoftInput(web, 0);
                }
            });
        }

        @JavascriptInterface
        public void buzz() {
            runOnUiThread(() -> web.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS));
        }

        @JavascriptInterface
        public void permit() {
            runOnUiThread(MainActivity.this::askNotify);
        }

        @JavascriptInterface
        public void battery() {
            runOnUiThread(MainActivity.this::askBattery);
        }

        @JavascriptInterface
        public void lock() {
            runOnUiThread(() -> go(new Intent(Settings.ACTION_SECURITY_SETTINGS)));
        }

        /** 결과에 적힌 웹 주소를 브라우저로 연다 (사용자가 눌렀을 때만) */
        @JavascriptInterface
        public void link(String url) {
            if (url.matches("https?://\\S+")) runOnUiThread(() -> go(new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addCategory(Intent.CATEGORY_BROWSABLE)));
        }

        @JavascriptInterface
        public void retry() {
            LinkService.fresh(MainActivity.this);
        }

        @JavascriptInterface
        public void update(String what) {
            runOnUiThread(() -> {
                if (!what.equals("ctl") || !Updater.bySelf(MainActivity.this)) Updater.start(MainActivity.this, what.equals("ctl") ? "ctl" : "app");
                changed();
            });
        }

        @JavascriptInterface
        public void openCtl() {
            Intent i = getPackageManager().getLaunchIntentForPackage(Updater.CTL);
            if (i != null) runOnUiThread(() -> go(i));
        }
    }
}
