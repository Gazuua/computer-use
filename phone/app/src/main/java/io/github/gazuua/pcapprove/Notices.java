package io.github.gazuua.pcapprove;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.Icon;
import android.service.notification.StatusBarNotification;

import org.json.JSONArray;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

/** 알림: 승인할 것(「승인」 · 「거절」) · 정해진 시각에 한 일의 결과 · 새 버전 · 늘 떠 있는 연결 알림 */
final class Notices {
    private Notices() {}

    static final int LINK_ID = 1;
    private static final int ASK_ID = 2; // 꼬리표(tag) = 승인 번호
    private static final int HAND_ID = 3; // 직접 할 일 (꼬리표는 같다)
    private static final int NEWS_ID = 4; // 꼬리표는 일의 이름. 같은 일은 새것으로 바뀐다
    private static final int GET_ID = 5; // 새 버전
    private static final long FRESH_MS = 12 * 3600_000L; // 오래 끊겼다 붙으면 지난 소식은 기록에서만 본다
    private static final int FEW = 4; // 지문 창 하나에 다 보이는 줄 수
    private static final String CH_ASK = "ask", CH_NEWS = "news", CH_LINK = "link";

    /** 한 번 알린 번호. 눌러서 열었거나 밀어서 치운 것이 다시 울리지 않게 */
    private static final Set<String> rung = new HashSet<>();

    private static NotificationManager nm(Context c) {
        return c.getSystemService(NotificationManager.class);
    }

    static void channels(Context c) {
        NotificationChannel ask = new NotificationChannel(CH_ASK, "승인", NotificationManager.IMPORTANCE_HIGH);
        ask.enableVibration(true);
        nm(c).createNotificationChannel(ask);
        nm(c).createNotificationChannel(new NotificationChannel(CH_NEWS, "한 일", NotificationManager.IMPORTANCE_DEFAULT));
        NotificationChannel link = new NotificationChannel(CH_LINK, "연결", NotificationManager.IMPORTANCE_LOW);
        link.setShowBadge(false);
        nm(c).createNotificationChannel(link);
    }

    private static PendingIntent open(Context c, String code) {
        return open(c, MainActivity.EXTRA_APPROVE, code);
    }

    private static PendingIntent open(Context c, String extra, String code) {
        Intent i = new Intent(c, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        if (code != null) i.putExtra(extra, code);
        return PendingIntent.getActivity(c, code == null ? 0 : code.hashCode(), i, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    private static Notification.Builder base(Context c, String channel) {
        return new Notification.Builder(c, channel).setSmallIcon(R.drawable.ic_stat).setColor(c.getColor(R.color.pen));
    }

    static void cancel(Context c, String code) {
        nm(c).cancel(code, ASK_ID);
        nm(c).cancel(code, HAND_ID);
    }

    /** 떠 있는 것들의 번호. codes 에 없는 것은 지운다 */
    private static Set<String> keep(Context c, int id, Collection<String> codes) {
        Set<String> shown = new HashSet<>();
        for (StatusBarNotification s : nm(c).getActiveNotifications()) {
            if (s.getId() != id) continue;
            if (codes.contains(s.getTag())) shown.add(s.getTag());
            else nm(c).cancel(s.getTag(), id);
        }
        return shown;
    }

    /** 아직 안 알린 번호인지. 알림이 꺼져 있으면 알린 것으로 치지 않는다 */
    private static boolean first(Context c, String code) {
        return !nm(c).areNotificationsEnabled() || rung.add(code);
    }

    private static PendingIntent deny(Context c, String code) {
        Intent deny = new Intent(c, DenyReceiver.class).putExtra(DenyReceiver.EXTRA_CODE, code);
        return PendingIntent.getBroadcast(c, code.hashCode(), deny, PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    /** 직접 할 일: 누르면 지문을 거쳐 그 화면이 열린다 */
    private static void hand(Context c) {
        JSONObject o = Board.hand();
        String code = o == null ? "" : o.optString("code");
        if (!keep(c, HAND_ID, Collections.singleton(code)).isEmpty() || o == null || !first(c, code)) return;
        JSONObject b = Board.body(o);
        PendingIntent go = open(c, MainActivity.EXTRA_HAND, code);
        nm(c).notify(code, HAND_ID, base(c, CH_ASK).setContentTitle(b.optString("what")).setContentText(b.optString("place")).setSubText("직접 할 일")
                .setCategory(Notification.CATEGORY_REMINDER).setAutoCancel(true).setContentIntent(go)
                .addAction(new Notification.Action.Builder((Icon) null, "안 함", deny(c, code)).build())
                .addAction(new Notification.Action.Builder((Icon) null, "열기", go).build()).build());
    }

    /** 스스로 한 일의 결과: 새것만 한 번씩 */
    private static void news(Context c) {
        JSONArray a = Board.get().optJSONArray("recent");
        long told = Prefs.told(c), last = told;
        for (int i = a == null ? -1 : a.length() - 1; i >= 0; i--) { // 오래된 것부터
            JSONObject o = a.optJSONObject(i);
            long at = o == null || !o.optBoolean("news") ? 0 : o.optLong("at");
            if (at <= told || at < System.currentTimeMillis() - FRESH_MS) continue;
            last = Math.max(last, at);
            String text = o.optString("place");
            nm(c).notify(o.optString("what"), NEWS_ID, base(c, CH_NEWS).setContentTitle(o.optString("what")).setContentText(text)
                    .setStyle(new Notification.BigTextStyle().bigText(text)).setWhen(at).setShowWhen(true).setAutoCancel(true).setContentIntent(open(c, null)).build());
        }
        if (last != told) Prefs.setTold(c, last);
    }

    /** 새 버전: 누르면 안드로이드의 설치 창이 바로 뜬다. 띄울 창이 없으면 글만 알린다 */
    static void update(Context c, String text, Intent install) {
        PendingIntent go = install == null ? open(c, null) : PendingIntent.getActivity(c, GET_ID, new Intent(install).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        nm(c).notify(GET_ID, base(c, CH_NEWS).setContentTitle("새 버전").setContentText(text).setAutoCancel(true).setContentIntent(go).build());
    }

    static void noUpdate(Context c) {
        nm(c).cancel(GET_ID);
    }

    /** 지금 승인할 것에 알림을 맞춘다: 새것은 띄우고 · 끝난 것은 지운다 */
    static synchronized void sync(Context c) {
        JSONArray a = Board.opens();
        List<String> codes = new ArrayList<>();
        for (int i = 0; i < a.length(); i++) codes.add(a.optJSONObject(i).optString("code"));
        JSONObject todo = Board.hand();
        rung.removeIf(x -> !codes.contains(x) && (todo == null || !x.equals(todo.optString("code"))));
        hand(c);
        news(c);
        Set<String> shown = keep(c, ASK_ID, codes);
        for (int i = 0; i < a.length(); i++) if (!shown.contains(codes.get(i)) && first(c, codes.get(i))) ask(c, a.optJSONObject(i), codes.get(i));
    }

    private static void ask(Context c, JSONObject o, String code) {
        JSONObject b = Board.body(o);
        String facts = Board.facts(b, "\n"), place = b.optString("place");
        Notification.Builder n = base(c, CH_ASK)
                .setContentTitle(b.optString("what"))
                .setContentText(facts.isEmpty() ? place : Board.facts(b, " · "))
                .setSubText(place)
                .setStyle(new Notification.BigTextStyle().bigText(facts.isEmpty() ? place : facts))
                .setCategory(Notification.CATEGORY_REMINDER)
                .setAutoCancel(true)
                .setContentIntent(open(c, null))
                .addAction(new Notification.Action.Builder((Icon) null, "거절", deny(c, code)).build());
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
