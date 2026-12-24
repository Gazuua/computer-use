package io.github.gazuua.pcapprove;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** 폰을 켰을 때 · 앱을 새 버전으로 덮어 깔았을 때: 상시 연결을 다시 건다 */
public class BootReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context c, Intent i) {
        String a = i == null ? null : i.getAction();
        if (!Intent.ACTION_BOOT_COMPLETED.equals(a) && !Intent.ACTION_MY_PACKAGE_REPLACED.equals(a)) return;
        LinkService.start(c);
        if (Intent.ACTION_MY_PACKAGE_REPLACED.equals(a)) { // 깔리면서 앱이 꺼진다. 눌러서 다시 열 수 있게
            Notices.channels(c);
            Notices.update(c, BuildConfig.VERSION_NAME + "로 바뀜", null);
        }
    }
}
