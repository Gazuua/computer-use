package io.github.gazuua.pcapprove;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.service.notification.StatusBarNotification;

import org.json.JSONObject;

/** 알림: 승인할 것 하나(「승인」 · 「거절」) · 늘 떠 있는 연결 알림 */
final class Notices {
    private Notices() {}

    static final int LINK_ID = 1;
    private static final int ASK_ID = 2; // 꼬리표(tag) = 승인 번호
    private static final int FEW = 4; // 지문 창 하나에 다 보이는 줄 수
    private static final String CH_ASK = "ask", CH_LINK = "link";

    private static NotificationManager nm(Context c) {
        return c.getSystemService(NotificationManager.class);
    }

    static void channels(Context c) {
        NotificationChannel ask = new NotificationChannel(CH_ASK, "승인", NotificationManager.IMPORTANCE_HIGH);
        ask.enableVibration(true);
        nm(c).createNotificationChannel(ask);
        NotificationChannel link = new NotificationChannel(CH_LINK, "연결", NotificationManager.IMPORTANCE_LOW);
        link.setShowBadge(false);
        nm(c).createNotificationChannel(link);
    }

    private static PendingIntent open(Context c, String approve) {
        Intent i = new Intent(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (approve != null) i.putExtra(MainActivity.EXTRA_APPROVE, approve);
        return PendingIntent.getActivity(c, approve == null ? 0 : approve.hashCode(), i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private static Notification.Builder base(Context c, String channel) {
        return new Notification.Builder(c, channel).setSmallIcon(R.drawable.ic_stat).setColor(c.getColor(R.color.pen));
    }

    static void cancel(Context c, String code) {
        nm(c).cancel(code, ASK_ID);
    }

    /** 지금 승인할 것에 알림을 맞춘다: 새것은 띄우고 · 끝난 것은 지운다 */
    static void sync(Context c) {
        JSONObject o = Board.open();
        String code = o == null ? "" : o.optString("code");
        boolean shown = false;
        for (StatusBarNotification s : nm(c).getActiveNotifications()) {
            if (s.getId() != ASK_ID) continue;
            if (code.equals(s.getTag())) shown = true;
            else nm(c).cancel(s.getTag(), ASK_ID);
        }
        if (o == null || shown) return;
        JSONObject b = Board.body(o);
        String facts = Board.facts(b, "\n"), place = b.optString("place");
        Intent deny = new Intent(c, DenyReceiver.class).putExtra(DenyReceiver.EXTRA_CODE, code);
        PendingIntent no = PendingIntent.getBroadcast(c, code.hashCode(), deny, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        Notification.Builder n = base(c, CH_ASK)
                .setContentTitle(b.optString("what"))
                .setContentText(facts.isEmpty() ? place : Board.facts(b, " · "))
                .setSubText(place)
                .setStyle(new Notification.BigTextStyle().bigText(facts.isEmpty() ? place : facts))
                .setCategory(Notification.CATEGORY_REMINDER)
                .setAutoCancel(true)
                .setContentIntent(open(c, null))
                .addAction(new Notification.Action.Builder((Icon) null, "거절", no).build());
        long until = o.optLong("until");
        if (until != 0) n.setTimeoutAfter(Math.max(1, until - System.currentTimeMillis()));
        // 다 보이는 것만 알림에서 바로 지문으로 간다. 많으면 앱에서 전부 보고 승인한다
        if (!Signer.digits().isEmpty() && Signer.digits().equals(Board.phone()) && Board.factCount(b) <= FEW) n.addAction(new Notification.Action.Builder((Icon) null, "승인", open(c, code)).build());
        nm(c).notify(code, ASK_ID, n.build());
    }

    static Notification link(Context c, String state) {
        String text = "ok".equals(state) ? "연결됨" : "ts".equals(state) ? "Tailscale 꺼짐" : "pc".equals(state) ? "PC에 못 닿음" : "eng".equals(state) ? "엔진 꺼짐" : "연결 중";
        return base(c, CH_LINK).setContentTitle("PC 승인").setContentText(text).setOngoing(true).setOnlyAlertOnce(true).setShowWhen(false).setContentIntent(open(c, null)).build();
    }

    static void updateLink(Context c, String state) {
        nm(c).notify(LINK_ID, link(c, state));
    }
}
