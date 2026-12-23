package io.github.gazuua.pcapprove;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

import org.json.JSONObject;

/** 알림의 「거절」: 앱을 열지 않고 바로 */
public class DenyReceiver extends BroadcastReceiver {
    static final String EXTRA_CODE = "code";

    @Override
    public void onReceive(Context c, Intent i) {
        final String code = i.getStringExtra(EXTRA_CODE);
        final PendingResult r = goAsync();
        new Thread(() -> {
            try {
                boolean ok = Net.post("/api/deny", new JSONObject().put("code", code)).optBoolean("ok");
                if (ok) Notices.cancel(c, code); // 못 닿았으면 알림을 남긴다
            } catch (Exception e) {
                // 알림이 남아 있다
            } finally {
                r.finish();
            }
        }).start();
    }
}
