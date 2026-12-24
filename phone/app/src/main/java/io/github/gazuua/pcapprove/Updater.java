package io.github.gazuua.pcapprove;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageInstaller;
import android.os.Build;

import org.json.JSONObject;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * 새 버전을 앱이 직접 받아 안드로이드 설치기에 넘긴다 (브라우저를 거치지 않는다) · 「폰 조작」 앱도 여기서 깐다
 * - 받은 것은 설치기의 임시 자리에만 둔다. 같은 열쇠로 서명한 것만 덮어 깔린다 (안드로이드가 확인한다)
 * - 앱에서 「받기」를 누르면 확인 창 없이 깐다 (안드로이드가 안 된다고 하면 확인 창이 뜬다). 폰 조작 앱은 그 앱이 스스로 깐다. Claude는 이 앱을 누를 수 없으니 누른 것은 사용자다
 * - 확인 창은 앱이 앞에 있을 때만 뜬다. 뒤에 있으면 알림을 누르거나 앱으로 돌아왔을 때 띄운다 (MainActivity.redraw)
 * - PC에서도 받게 할 수 있다 (pc app). 그때는 확인 창을 꼭 띄운다. PC가 이 앱을 말없이 바꾸지 못하게 (사용자 결정 2026-12-24)
 */
final class Updater {
    private Updater() {}

    private static final long MAX = 64L * 1024 * 1024;
    static final String CTL = "io.github.gazuua.pcphone";

    /** 받은 만큼(%). 받는 중이 아니면 -1 */
    static volatile int pct = -1;
    static volatile String what = ""; // 받고 있는 것: app · ctl
    private static int session = -1; // 지금 설치. 버린 설치의 늦은 결과를 거른다
    private static Intent confirm;
    private static boolean asked; // PC가 시킨 것. 안 됐을 때도 알림으로 알린다
    private static final long ASK_MS = 10 * 60_000L; // 오래 끊겼다 붙으면 지난 것은 하지 않는다

    /** PC가 「새 버전 받기」를 시켰으면 한 번 받는다 */
    static void asked(Context c) {
        JSONObject g = Board.get().optJSONObject("get");
        long at = g == null ? 0 : g.optLong("at");
        if (at <= Prefs.got(c) || at < System.currentTimeMillis() - ASK_MS) return;
        Prefs.setGot(c, at);
        String kind = "ctl".equals(g.optString("what")) ? "ctl" : "app";
        if (Board.get().optLong(kind) > code(c, kind)) start(c, kind, true);
        else Notices.update(c, "이미 새 버전", null);
    }

    /** 「폰 조작」 앱이 스스로 업데이트하게 연다. 남의 앱을 대신 깔면 확인 창이 뜬다. 앱이 없거나 1.7 이하면 false */
    static boolean bySelf(Activity a) {
        try {
            a.startActivity(new Intent().setClassName(CTL, CTL + ".UpdateActivity"));
            return true;
        } catch (ActivityNotFoundException | SecurityException e) {
            return false;
        }
    }

    /** 깔려 있는 버전 번호. 없으면 0 */
    private static long code(Context c, String kind) {
        if (!kind.equals("ctl")) return BuildConfig.VERSION_CODE;
        try {
            return c.getPackageManager().getPackageInfo(CTL, 0).getLongVersionCode();
        } catch (Exception e) {
            return 0;
        }
    }

    static void start(Context c, String kind) {
        start(c, kind, false);
    }

    private static void start(Context c, String kind, boolean byPc) {
        synchronized (Updater.class) {
            if (pct >= 0) return;
            asked = byPc;
            what = kind;
            pct = 0;
            session = -1;
            confirm = null;
        }
        final Context app = c.getApplicationContext();
        new Thread(() -> {
            String why = run(app, kind, byPc);
            pct = -1;
            if (why != null) tell(app, why);
            MainActivity.changed();
        }).start();
    }

    /** 띄울 확인 창 (한 번만 준다) */
    static synchronized Intent confirm(Context c) {
        Intent i = confirm;
        if (i != null) Notices.noUpdate(c);
        confirm = null;
        return i;
    }

    /** 앱이 앞에 있으면 화면에, 아니고 PC가 시킨 것이면 알림으로 */
    private static void tell(Context c, String text) {
        if (asked && !MainActivity.shown()) Notices.update(c, text, null);
        else MainActivity.say(text);
    }

    /** 설치기의 답 */
    static void result(Context c, int id, int status, Intent ask) {
        synchronized (Updater.class) {
            if (id != session) return;
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) confirm = ask;
            else {
                session = -1;
                confirm = null; // 알림에서 이미 답한 창을 앱을 열 때 또 띄우지 않게
            }
        }
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION && ask != null) {
            if (MainActivity.shown()) MainActivity.changed();
            else Notices.update(c, (what.equals("ctl") ? "폰 조작 앱" : "승인 앱") + " · 눌러서 설치", ask);
            return;
        }
        Notices.noUpdate(c);
        tell(c, status == PackageInstaller.STATUS_SUCCESS ? "설치됨" : why(status)); // 이 앱을 깔았으면 새 버전으로 바뀌며 꺼진다
    }

    private static String why(int status) {
        switch (status) {
            case PackageInstaller.STATUS_FAILURE_ABORTED: return "설치 취소";
            case PackageInstaller.STATUS_FAILURE_BLOCKED: return "설치 막힘 · 자동 차단기 확인";
            case PackageInstaller.STATUS_FAILURE_STORAGE: return "저장 공간 부족";
            case PackageInstaller.STATUS_FAILURE_CONFLICT: return "서명이 다름";
            default: return "설치 실패";
        }
    }

    /** 못 했으면 까닭 */
    private static String run(Context app, String kind, boolean byPc) {
        PackageInstaller pi = app.getPackageManager().getPackageInstaller();
        for (PackageInstaller.SessionInfo s : pi.getMySessions()) drop(pi, s.getSessionId()); // 지난번에 확인하지 않은 것
        HttpURLConnection c = null;
        int id = -1;
        String fail = "PC에 안 닿음";
        try {
            c = (HttpURLConnection) new URL(Net.SERVER + "/" + kind).openConnection();
            c.setConnectTimeout(10_000);
            c.setReadTimeout(30_000);
            c.setUseCaches(false);
            c.setRequestProperty("Accept-Encoding", "identity"); // 크기를 알아야 한다
            if (c.getResponseCode() != 200) return "받을 수 없음 (" + c.getResponseCode() + ")";
            long len = c.getContentLengthLong();
            if (len > MAX) return "파일이 너무 큼";
            PackageInstaller.SessionParams p = new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
            p.setAppPackageName(kind.equals("ctl") ? CTL : app.getPackageName());
            if (len > 0) p.setSize(len);
            if (Build.VERSION.SDK_INT >= 31) p.setRequireUserAction(byPc ? PackageInstaller.SessionParams.USER_ACTION_REQUIRED : PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED);
            fail = "설치 실패";
            id = pi.createSession(p);
            synchronized (Updater.class) {
                session = id;
            }
            try (PackageInstaller.Session s = pi.openSession(id)) {
                fail = "받다가 끊김";
                try (InputStream in = c.getInputStream(); OutputStream out = s.openWrite("app.apk", 0, len > 0 ? len : -1)) {
                    byte[] buf = new byte[64 * 1024];
                    long got = 0;
                    for (int n; (n = in.read(buf)) > 0; ) {
                        out.write(buf, 0, n);
                        got += n;
                        if (got > MAX) throw new IOException("너무 큼");
                        int now = len > 0 ? (int) Math.min(100, got * 100 / len) : 0;
                        if (now != pct) {
                            pct = now;
                            MainActivity.changed();
                        }
                    }
                    if (len > 0 && got != len) throw new IOException("덜 받음");
                    s.fsync(out);
                }
                fail = "설치 실패";
                // 결과를 설치기가 채워 보내므로 바꿀 수 있는 것이어야 한다. 받는 쪽은 이 앱 안의 UpdateReceiver 하나
                Intent done = new Intent(app, UpdateReceiver.class).putExtra(PackageInstaller.EXTRA_SESSION_ID, id);
                s.commit(PendingIntent.getBroadcast(app, id, done, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_MUTABLE).getIntentSender());
            }
            return null;
        } catch (Exception e) {
            if (id >= 0) drop(pi, id);
            return fail;
        } finally {
            if (c != null) c.disconnect();
        }
    }

    private static void drop(PackageInstaller pi, int id) {
        try {
            pi.abandonSession(id);
        } catch (Exception e) {
            // 이미 끝났다
        }
    }
}
