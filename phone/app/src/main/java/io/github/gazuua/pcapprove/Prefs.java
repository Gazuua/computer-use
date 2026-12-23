package io.github.gazuua.pcapprove;

import android.content.Context;
import android.content.SharedPreferences;

/** 앱이 기억하는 것: 알림 권한을 물었는지 */
final class Prefs {
    private Prefs() {}

    private static SharedPreferences sp(Context c) {
        return c.getApplicationContext().getSharedPreferences("pcapprove", Context.MODE_PRIVATE);
    }

    static boolean asked(Context c) {
        return sp(c).getBoolean("asked", false);
    }

    static void setAsked(Context c) {
        sp(c).edit().putBoolean("asked", true).apply();
    }
}
