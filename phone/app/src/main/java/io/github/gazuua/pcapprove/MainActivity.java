package io.github.gazuua.pcapprove;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.NotificationManager;
import android.content.Intent;
import android.content.res.Configuration;
import android.graphics.Insets;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.provider.Settings;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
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
import java.util.HashMap;
import java.util.Map;

/**
 * 화면: 앱 안에 든 화면(assets/web)만 띄운다. 바깥 주소는 하나도 열지 않는다
 * - 화면은 그리기만 한다. 승인 · 거절 · 권한은 Bridge 로 여기에 부탁한다
 * - 승인은 지문 창(Signer)을 거쳐야 PC 로 간다
 */
public class MainActivity extends Activity {
    static final String EXTRA_APPROVE = "approve";
    private static final String HOME = "https://app.invalid/";
    private static final int REQ_NOTIFY = 1;
    private static volatile WeakReference<MainActivity> now = new WeakReference<>(null);

    private FrameLayout root;
    private WebView web;
    private boolean front, asking, ready;
    private String want = ""; // 알림의 「승인」으로 열렸다: 그 번호가 오면 바로 지문 창

    /** 상태가 바뀌었다 (어느 스레드에서든) */
    static void changed() {
        final MainActivity a = now.get();
        if (a != null) a.runOnUiThread(a::redraw);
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
            Insets b = in.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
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

    private void take(Intent i) {
        String c = i == null ? null : i.getStringExtra(EXTRA_APPROVE);
        want = c != null && c.matches("[a-z0-9]{4}") ? c : "";
        if (i != null) i.removeExtra(EXTRA_APPROVE);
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
        if (isDestroyed()) return;
        js("window.pcChanged&&pcChanged()");
        if (front && !want.isEmpty() && Board.open(want) != null) {
            String code = want;
            want = "";
            approve(code);
        }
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
            h.put("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'");
            if (type != null && name.matches("[A-Za-z0-9.-]+")) {
                try {
                    return new WebResourceResponse(type, type.startsWith("text/") ? "utf-8" : null, 200, "OK", h, getAssets().open("web/" + name));
                } catch (Exception e) {
                    // 없는 파일
                }
            }
            return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", h, new ByteArrayInputStream(new byte[0]));
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            return true;
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            ready = true;
            redraw();
        }
    }

    /** 화면이 부르는 것 (window.pcApp) */
    private final class Bridge {
        @JavascriptInterface
        public String state() {
            try {
                JSONObject b = Board.get(), open = Board.open();
                JSONObject key = new JSONObject().put("digits", Signer.digits()).put("err", Signer.error());
                return new JSONObject().put("link", LinkService.state).put("open", open == null ? JSONObject.NULL : open)
                        .put("recent", b.optJSONArray("recent")).put("phone", Board.phone()).put("app", b.optInt("app"))
                        .put("key", key).put("notify", notifyOk()).put("battery", batteryOk())
                        .put("version", BuildConfig.VERSION_NAME).put("code", BuildConfig.VERSION_CODE)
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

        @JavascriptInterface
        public void retry() {
            LinkService.fresh(MainActivity.this);
        }

        /** 새 버전은 브라우저가 받는다 */
        @JavascriptInterface
        public void update() {
            runOnUiThread(() -> go(new Intent(Intent.ACTION_VIEW, Uri.parse(Net.SERVER + "/app"))));
        }
    }
}
