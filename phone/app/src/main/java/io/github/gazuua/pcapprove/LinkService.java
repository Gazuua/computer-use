package io.github.gazuua.pcapprove;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ServiceInfo;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;
import android.os.SystemClock;

import org.json.JSONObject;

import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;

/**
 * 상시 연결: tailnet 으로 PC 에 요청 하나를 길게 걸어 둔다 (GET /api/poll · engine/src/bin/relay.rs)
 * - 승인할 것이 생기거나 끝나면 답이 온다 → 상태(Board)를 바꾸고 알림을 맞추고 곧 다음 요청
 * - 못 닿으면 2 · 4 · 8 … 300초 뒤에 다시 · 네트워크가 바뀌거나 화면을 켜거나 앱을 열면 바로 (poke)
 * - 앱을 열면 걸어 둔 요청도 새로 건다 (PC 를 다시 켠 뒤 죽은 연결을 붙잡고 있지 않게)
 * - 폰이 자는 동안에도 다시 붙게 알람이 깨운다
 */
public class LinkService extends Service implements Runnable {
    /** ok 연결됨 · ts Tailscale 꺼짐 · pc PC 에 못 닿음 · wait 연결 중 (처음 · 폰이 인터넷에 없음) · eng 엔진 꺼짐 · off 꺼짐 */
    static volatile String state = "off";

    private static final int WAIT_SEC = 600; // 길수록 폰이 덜 깬다 (relay.rs 의 MAX_WAIT 까지)
    private static final long MAX_BACKOFF_MS = 300_000L;
    private static final long AWAKE_BACKOFF_MS = 16_000L; // 여기까지는 깨어 있는 채로 기다린다 (PC 쪽을 다시 띄우는 몇 초)
    private static final String ACT_RETRY = "retry", ACT_WATCH = "watch", ACT_FRESH = "fresh";

    private final Object lock = new Object();
    private volatile boolean run;
    private volatile HttpURLConnection cur;
    private volatile long reqAt; // 걸어 둔 요청을 시작한 때 (elapsedRealtime · 0 = 없음)
    private volatile boolean poked; // 밖에서 깨웠다 (네트워크 · 화면 켜짐 · 앱 열기) → 기다리지 않고 · 짧은 간격부터 다시
    private volatile boolean fresh; // 걸어 둔 요청을 일부러 끊었다 (앱을 열었다) → 실패로 치지 않는다
    private long rev; // PC 가 준 마지막 상태 번호
    private boolean down, sent; // 엔진이 꺼진 줄 안다 · 내 열쇠를 보냈다
    private ConnectivityManager.NetworkCallback netCb;
    private BroadcastReceiver awake;
    private PowerManager.WakeLock wake;

    static void start(Context c) {
        start(c, null);
    }

    /** 앱을 열었다: 지금 상태를 새로 받는다 */
    static void fresh(Context c) {
        start(c, ACT_FRESH);
    }

    private static void start(Context c, String action) {
        try {
            c.startForegroundService(new Intent(c, LinkService.class).setAction(action));
        } catch (Exception e) {
            // 뒤에서 띄울 수 없는 때 (배터리 제한) — 앱을 열면 다시 건다
        }
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        Notices.channels(this);
        state = "wait";
        try {
            if (Build.VERSION.SDK_INT >= 34) startForeground(Notices.LINK_ID, Notices.link(this, state), ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
            else startForeground(Notices.LINK_ID, Notices.link(this, state));
        } catch (Exception e) {
            // 앞에 세울 수 없으면 그냥 돈다 (안드로이드가 곧 멈출 수 있다 — 앱을 열면 다시)
        }
        wake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pcapprove:link");
        wake.setReferenceCounted(false);
        netCb = new ConnectivityManager.NetworkCallback() {
            @Override
            public void onAvailable(Network n) {
                poke();
            }

            @Override
            public void onLost(Network n) {
                poke();
            }
        };
        try {
            // VPN(Tailscale) 까지 본다 — 켜고 끄는 순간에 바로 다시 붙게
            getSystemService(ConnectivityManager.class).registerNetworkCallback(new NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build(), netCb);
        } catch (Exception e) {
            netCb = null;
        }
        // 화면을 켰다 · 폰이 잠(Doze)에서 깼다 → 바로 다시 붙는다 (긴 다시 시도를 기다리는 동안 옛 상태가 남지 않게)
        awake = new BroadcastReceiver() {
            @Override
            public void onReceive(Context c, Intent i) {
                if (Intent.ACTION_SCREEN_ON.equals(i.getAction())) renew(60_000); // PC 가 갑자기 꺼졌던 것은 끊긴 줄 모른다
                poke();
            }
        };
        try {
            IntentFilter f = new IntentFilter(Intent.ACTION_SCREEN_ON);
            f.addAction(PowerManager.ACTION_DEVICE_IDLE_MODE_CHANGED);
            if (Build.VERSION.SDK_INT >= 33) registerReceiver(awake, f, Context.RECEIVER_NOT_EXPORTED);
            else registerReceiver(awake, f);
        } catch (Exception e) {
            awake = null;
        }
        run = true;
        new Thread(this, "pcapprove-link").start();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String a = intent == null ? null : intent.getAction();
        if (ACT_WATCH.equals(a)) {
            // 걸어 둔 요청이 기다릴 시간을 넘겼다 (폰이 자는 사이 연결이 죽음) → 끊으면 다시 건다
            final HttpURLConnection c = cur;
            long at = reqAt;
            if (c != null && at != 0 && SystemClock.elapsedRealtime() - at > (WAIT_SEC + 30) * 1000L) {
                wake.acquire(20_000);
                new Thread(c::disconnect).start();
            }
            return START_STICKY;
        }
        if (ACT_RETRY.equals(a)) {
            wake.acquire(20_000); // 다시 붙는 동안 깨어 있게
            wakeUp();
        } else {
            if (ACT_FRESH.equals(a)) renew(3_000);
            poke();
        }
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        run = false;
        state = "off";
        if (netCb != null) {
            try {
                getSystemService(ConnectivityManager.class).unregisterNetworkCallback(netCb);
            } catch (Exception e) {
                // 이미 풀림
            }
        }
        if (awake != null) {
            try {
                unregisterReceiver(awake);
            } catch (Exception e) {
                // 이미 풀림
            }
        }
        cancelAlarm(ACT_RETRY);
        cancelAlarm(ACT_WATCH);
        final HttpURLConnection c = cur;
        if (c != null) new Thread(c::disconnect).start(); // 걸어 둔 요청을 끊는다 (메인 스레드에서 네트워크를 건드리지 않게)
        wakeUp();
        super.onDestroy();
    }

    private PendingIntent alarmIntent(String action) {
        return PendingIntent.getService(this, ACT_RETRY.equals(action) ? 1 : 2, new Intent(this, LinkService.class).setAction(action), PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    /** ms 뒤에 이 서비스를 깨운다 (폰이 자고 있어도 · 같은 action 의 앞 알람은 바뀐다) */
    private void alarm(String action, long ms) {
        try {
            getSystemService(AlarmManager.class).setAndAllowWhileIdle(AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + ms, alarmIntent(action));
        } catch (Exception e) {
            // 알람을 못 걸면 폰이 깰 때 다시 붙는다
        }
    }

    private void cancelAlarm(String action) {
        try {
            getSystemService(AlarmManager.class).cancel(alarmIntent(action));
        } catch (Exception e) {
            // 걸린 알람이 없다
        }
    }

    /** 건 지 ms 넘은 요청은 끊고 새로 건다 */
    private void renew(long ms) {
        final HttpURLConnection c = cur;
        if (c == null || SystemClock.elapsedRealtime() - reqAt <= ms) return;
        fresh = true;
        new Thread(c::disconnect).start();
    }

    private void wakeUp() {
        synchronized (lock) {
            lock.notifyAll();
        }
    }

    /** 밖에서 깨운다: 기다리던 다시 시도를 지금 · 다음 간격은 2초부터 */
    private void poke() {
        poked = true;
        wakeUp();
    }

    private void setState(String s) {
        if (!run || s.equals(state)) return;
        state = s;
        Notices.updateLink(this, s);
        MainActivity.changed();
    }

    /** 요청 한 번 → 받았으면 true (다음 요청을 바로) · 못 닿았으면 false */
    private boolean once() throws Exception {
        HttpURLConnection c = (HttpURLConnection) new URL(Net.SERVER + "/api/poll?since=" + rev + "&wait=" + WAIT_SEC + (down ? "&down=1" : "") + "&app=" + BuildConfig.VERSION_CODE).openConnection();
        cur = c;
        reqAt = SystemClock.elapsedRealtime();
        alarm(ACT_WATCH, (WAIT_SEC + 45) * 1000L);
        try {
            c.setConnectTimeout(15_000);
            c.setReadTimeout((WAIT_SEC + 30) * 1000);
            c.setUseCaches(false);
            c.setRequestProperty("X-Pc-Approve", "1");
            c.connect();
            if (wake.isHeld()) wake.acquire(1_000); // 붙었으면 요청이 나갈 동안만 깨어 있고 · 답을 기다리는 동안은 재운다
            int code = c.getResponseCode();
            if (code == 200) {
                String body;
                try (InputStream in = c.getInputStream()) {
                    body = Net.read(in);
                }
                wake.acquire(5_000); // 알림을 띄우고 다음 요청이 붙을 때까지 (붙으면 바로 줄인다)
                JSONObject j = new JSONObject(body);
                rev = j.optLong("rev");
                down = j.optBoolean("down");
                if (!down) {
                    Signer.prepare(this); // 알림에 「승인」을 붙일지 이 폰의 번호로 정한다
                    Board.set(j);
                    Notices.sync(this);
                    Updater.asked(this);
                    enroll();
                }
                setState(down ? "eng" : "ok");
                MainActivity.changed();
                return true;
            }
            return false;
        } finally {
            cur = null;
            reqAt = 0;
            c.disconnect();
        }
    }

    /** 등록된 폰이 아니면 내 공개 열쇠를 보낸다. 등록은 PC 에서 번호를 맞춰 보고 한다 */
    private void enroll() {
        String mine = Signer.digits();
        if (sent || mine.isEmpty() || mine.equals(Board.phone())) return;
        try {
            JSONObject b = new JSONObject().put("key", Signer.keyHex()).put("name", Build.MODEL);
            sent = Net.post("/api/key", b).optBoolean("ok");
        } catch (Exception e) {
            // 다음 답에서 다시
        }
    }

    @Override
    public void run() {
        long backoff = 0;
        while (run) {
            boolean ok = false;
            try {
                ok = !Net.SERVER.isEmpty() && once();
            } catch (Exception e) {
                ok = false;
            }
            if (!run) break;
            if (ok) {
                if (backoff != 0) cancelAlarm(ACT_RETRY);
                backoff = 0;
                continue;
            }
            if (fresh) { // 일부러 끊었다 → 바로 새로
                fresh = false;
                rev = 0;
                continue;
            }
            rev = 0; // 다시 붙으면 기다리지 않고 지금 상태부터 받는다
            sent = false;
            boolean ts = Net.tailscaleOn(this);
            // 폰이 인터넷에 없으면 PC 탓이 아니다 → 「연결 중」
            setState(!ts ? "ts" : Net.online(this) ? "pc" : "wait");
            if (poked) {
                poked = false;
                backoff = 0;
            }
            backoff = backoff == 0 ? 2_000 : Math.min(backoff * 2, MAX_BACKOFF_MS);
            // 폰이 자면 아래의 기다림이 멈춘다 → 짧은 것은 깨어 있는 채로 · 긴 것은 알람으로
            // Tailscale 이 꺼져 있으면 깨우지 않는다 (켜는 순간 네트워크 알림이 깨운다)
            if (backoff <= AWAKE_BACKOFF_MS) wake.acquire(backoff + 3_000);
            else if (ts) alarm(ACT_RETRY, backoff);
            synchronized (lock) {
                try {
                    if (!poked) lock.wait(backoff); // 그새 깨웠으면 기다리지 않는다 (놓친 notify)
                } catch (InterruptedException e) {
                    break;
                }
            }
        }
    }
}
