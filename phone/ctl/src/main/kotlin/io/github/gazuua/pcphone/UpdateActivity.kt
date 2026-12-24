package io.github.gazuua.pcphone

import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.content.pm.PackageInstaller.SessionParams
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.Gravity
import android.widget.TextView
import java.io.IOException
import java.lang.ref.WeakReference
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/**
 * 이 앱의 새 버전을 스스로 받아 깐다. 승인 앱이 대신 깔면 안드로이드가 확인 창을 띄운다
 * - 여는 것은 승인 앱의 「받기」뿐이다 (같은 열쇠로 서명한 앱만 열 수 있다). PC가 시켜서 열리는 길은 두지 않는다.
 *   승인 앱을 못 누르게 막는 것이 이 앱이라, PC가 말없이 바꿀 수 있으면 안 된다
 * - 다 깔리면 안드로이드가 이 앱을 끄고, 앞에 있던 승인 앱이 다시 보인다
 */
class UpdateActivity : Activity() {
    companion object {
        private const val MOST = 64L * 1024 * 1024
        private var now = WeakReference<UpdateActivity>(null)
    }

    private lateinit var text: TextView
    private var begun = false
    private var sent = false // 설치 허용 화면을 띄웠다
    private var front = false
    private var confirm: Intent? = null
    @Volatile private var session = -1

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        text = TextView(this).apply { gravity = Gravity.CENTER; textSize = 17f; setOnClickListener { if (session < 0) finish() } }
        setContentView(text)
        now = WeakReference(this)
    }

    override fun onResume() {
        super.onResume()
        front = true
        when {
            begun -> ask()
            packageManager.canRequestPackageInstalls() -> { begun = true; say("받는 중"); thread { get()?.let { session = -1; say(it) } } }
            !sent -> {
                sent = true
                say("설치 허용이 꺼져 있음")
                runCatching { startActivity(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:$packageName"))) }
            }
        }
    }

    override fun onPause() {
        front = false
        super.onPause()
    }

    private fun say(s: String) = runOnUiThread { text.text = s }

    /** 안드로이드가 그래도 확인을 바라면 그 창을 띄운다 */
    private fun ask() {
        val i = confirm ?: return
        if (!front) return
        confirm = null
        runCatching { startActivity(i) }
    }

    /** 못 했으면 까닭 */
    private fun get(): String? {
        val pi = packageManager.packageInstaller
        pi.mySessions.forEach { runCatching { pi.abandonSession(it.sessionId) } } // 지난번에 끝내지 못한 것
        var c: HttpURLConnection? = null
        var id = -1
        var fail = "PC에 안 닿음"
        try {
            c = URL(BuildConfig.SERVER + "/ctl").openConnection() as HttpURLConnection
            c.connectTimeout = 10_000
            c.readTimeout = 30_000
            c.useCaches = false
            c.setRequestProperty("Accept-Encoding", "identity") // 크기를 알아야 한다
            if (c.responseCode != 200) return "받을 수 없음 (${c.responseCode})"
            val len = c.contentLengthLong
            if (len > MOST) return "파일이 너무 큼"
            val p = SessionParams(SessionParams.MODE_FULL_INSTALL)
            p.setAppPackageName(packageName) // 다른 앱은 이 길로 깔 수 없다
            if (len > 0) p.setSize(len)
            p.setRequireUserAction(SessionParams.USER_ACTION_NOT_REQUIRED)
            fail = "설치 실패"
            id = pi.createSession(p)
            session = id
            pi.openSession(id).use { s ->
                fail = "받다가 끊김"
                c.inputStream.use { from ->
                    s.openWrite("app.apk", 0, if (len > 0) len else -1).use { to ->
                        val buf = ByteArray(64 * 1024)
                        var got = 0L
                        var pct = -1L
                        while (true) {
                            val n = from.read(buf)
                            if (n < 0) break
                            to.write(buf, 0, n)
                            got += n
                            if (got > MOST) throw IOException("너무 큼")
                            if (len > 0 && got * 100 / len != pct) { pct = got * 100 / len; say("받는 중 $pct%") }
                        }
                        if (len > 0 && got != len) throw IOException("덜 받음")
                        s.fsync(to)
                    }
                }
                fail = "설치 실패"
                say("설치 중")
                // 결과를 설치기가 채워 보내므로 바꿀 수 있는 것이어야 한다. 받는 쪽은 이 앱 안의 UpdateReceiver 하나
                val done = Intent(this, UpdateReceiver::class.java).putExtra(PackageInstaller.EXTRA_SESSION_ID, id)
                s.commit(PendingIntent.getBroadcast(this, id, done, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE).intentSender)
            }
            return null
        } catch (e: Exception) {
            if (id >= 0) runCatching { pi.abandonSession(id) }
            return fail
        } finally {
            c?.disconnect()
        }
    }

    private fun result(id: Int, status: Int, i: Intent?) {
        if (id != session) return
        if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) { confirm = i; ask(); return }
        session = -1
        confirm = null
        if (status == PackageInstaller.STATUS_SUCCESS) return finish()
        say(when (status) {
            PackageInstaller.STATUS_FAILURE_ABORTED -> "설치 취소"
            PackageInstaller.STATUS_FAILURE_BLOCKED -> "설치 막힘 · 자동 차단기 확인"
            PackageInstaller.STATUS_FAILURE_STORAGE -> "저장 공간 부족"
            PackageInstaller.STATUS_FAILURE_CONFLICT -> "서명이 다름"
            else -> "설치 실패"
        })
    }

    /** 설치기의 답. 밖에서는 부를 수 없다 (exported=false) */
    class UpdateReceiver : BroadcastReceiver() {
        override fun onReceive(c: Context, i: Intent) {
            now.get()?.result(i.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1), i.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE), i.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java))
        }
    }
}
