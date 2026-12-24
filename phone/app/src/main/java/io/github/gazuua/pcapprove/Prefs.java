package io.github.gazuua.pcapprove;

import android.content.Context;
import android.content.SharedPreferences;

/** 앱이 기억하는 것: 알림 권한을 물었는지 · 마지막으로 알린 소식의 시각 · 마지막으로 따른 「새 버전 받기」의 시각 */
final class Prefs {
    private Prefs() {}

    private static SharedPreferences sp(Context c) {
        return c.getApplicationContext().getSharedPreferences("pcapprove", Context.MODE_PRIVATE);
    }

    static boolean asked(Context c) {
        return sp(c).getBoolean("asked", false);
    }

    static long told(Context c) {
        return sp(c).getLong("told", 0);
    }

    static void setTold(Context c, long at) {
        sp(c).edit().putLong("told", at).apply();
    }

    static long got(Context c) {
        return sp(c).getLong("got", 0);
    }

    static void setGot(Context c, long at) {
        sp(c).edit().putLong("got", at).apply();
    }

    static void setAsked(Context c) {
        sp(c).edit().putBoolean("asked", true).apply();
    }
}
