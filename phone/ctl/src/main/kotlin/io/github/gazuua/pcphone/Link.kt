package io.github.gazuua.pcphone

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.PowerManager
import android.os.SystemClock
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.Inet4Address
import java.net.URL
import java.nio.ByteBuffer
import kotlin.concurrent.thread

/** 할 수 없는 까닭. 그대로 PC에 전해진다 */
class Stop(why: String) : Exception(why)

class Reply(val value: Any?, val blob: ByteArray = ByteArray(0))

/**
 * PC와의 연결. 요청을 하나 걸어 두면 PC가 그 답에 일을 실어 보내고, 결과는 다음 요청에 싣는다 (engine/src/droid.rs)
 * - 끊기면 같은 번호의 일이 다시 온다. 이미 한 것이면 하지 않고 앞의 결과를 준다
 * - 접근성이 켜져 있는 동안만 돈다. 화면이 꺼져 있으면 길게 걸어 두고, 끊겨도 폰을 깨우지 않는다 (잠긴 폰은 어차피 조작할 수 없다)
 */
object Link {
    /** ok 연결됨 · new 등록 전 · ts Tailscale 꺼짐 · pc PC에 못 닿음 · net 인터넷 없음 · wait 연결 중 · off 꺼짐 */
    @Volatile var state = "off"
        private set

    private val lock = Object()
    @Volatile private var run = false
    @Volatile private var cur: HttpURLConnection? = null
    @Volatile private var since = 0L
    @Volatile private var fresh = false // 걸어 둔 요청을 일부러 끊었다. 실패로 치지 않는다
    private var poked = false
    private var worker: Thread? = null
    private var undo: () -> Unit = {}

    private fun say(s: String) {
        if (state != s) { state = s; MainActivity.changed() }
    }

    @Synchronized
    fun start(hands: Hands) {
        if (run) return
        run = true
        say("wait")
        watch(hands)
        worker = thread(name = "pc-phone") { loop(hands) }
    }

    @Synchronized
    fun stop() {
        run = false
        undo()
        undo = {}
        drop()
        worker = null
        synchronized(lock) { lock.notifyAll() }
        say("off")
    }

    private fun drop() { cur?.let { c -> thread { c.disconnect() } } }

    /** 기다리지 말고 지금 다시. 오래 걸어 둔 요청은 죽었을 수 있어 새로 건다 */
    fun poke() {
        synchronized(lock) { poked = true; lock.notifyAll() }
        if (cur != null && SystemClock.elapsedRealtime() - since > 20_000) { fresh = true; drop() }
    }

    /** 사용자가 누른 「다시」. 해 보고 있는 것이 보이게 「연결 중」으로 바꾼다. 결과가 나오면 다시 바뀐다 */
    fun retry(c: Context) {
        if (state == "ts" || state == "pc" || state == "net") say("wait")
        if (run) poke() else hello(c)
    }

    /** 접근성을 켜기 전에도 등록 번호를 PC에 알려 둔다 */
    fun hello(c: Context) = thread { if (!run) try { say(if (join() == null) "new" else "off") } catch (e: Exception) { say(why(c)) } }

    private fun watch(c: Context) {
        val cm = c.getSystemService(ConnectivityManager::class.java)
        val net = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(n: Network) = poke()
        }
        val screen = object : BroadcastReceiver() {
            override fun onReceive(x: Context, i: Intent) = poke()
        }
        cm.registerNetworkCallback(NetworkRequest.Builder().removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN).build(), net)
        c.registerReceiver(screen, IntentFilter(Intent.ACTION_SCREEN_ON).apply { addAction(Intent.ACTION_USER_PRESENT) }, Context.RECEIVER_NOT_EXPORTED)
        undo = { runCatching { cm.unregisterNetworkCallback(net) }; runCatching { c.unregisterReceiver(screen) } }
    }

    private class Raw(val code: Int, val body: ByteArray)

    private fun post(path: String, type: String, data: ByteArray, wait: Int): Raw {
        val c = URL(BuildConfig.SERVER + path).openConnection() as HttpURLConnection
        c.connectTimeout = 8_000
        c.readTimeout = wait * 1000 + 15_000
        c.useCaches = false
        c.requestMethod = "POST"
        c.doOutput = true
        c.setRequestProperty("Content-Type", type)
        c.setRequestProperty("X-Pc-Approve", "1")
        c.setFixedLengthStreamingMode(data.size)
        since = SystemClock.elapsedRealtime()
        cur = c
        try {
            c.outputStream.use { it.write(data) }
            val code = c.responseCode
            return Raw(code, (if (code < 400) c.inputStream else c.errorStream)?.use { it.readBytes() } ?: ByteArray(0))
        } finally {
            cur = null
        }
    }

    /** 새로 붙는다. 등록 전이면 null */
    private fun join(): Session? = Session.make { eph, sig ->
        val b = JSONObject().put("key", Ident.key).put("name", Build.MODEL).put("eph", eph).put("sig", sig)
        val r = post("/api/droid/open", "application/json", b.toString().toByteArray(), 5)
        if (r.code != 200) throw IOException("답 ${r.code}")
        val j = JSONObject(String(r.body))
        if (j.optBoolean("new")) null else j.getString("sid") to j.getString("key")
    }

    private fun pack(j: JSONObject, blob: ByteArray): ByteArray {
        val t = j.toString().toByteArray()
        return ByteBuffer.allocate(4 + t.size + blob.size).putInt(t.size).put(t).put(blob).array()
    }

    private fun loop(hands: Hands) {
        val power = hands.getSystemService(PowerManager::class.java)
        val about = JSONObject().put("about", JSONObject().put("name", Build.MODEL).put("sdk", Build.VERSION.SDK_INT).put("version", BuildConfig.VERSION_NAME))
        var session: Session? = null
        var back = pack(about, ByteArray(0))
        var last = -1L // 마지막으로 한 일의 번호. back 이 그 결과다
        var pause = 0L
        while (run) {
            try {
                val s = session ?: join()
                if (s == null) {
                    say("new")
                    rest(if (MainActivity.front) 3_000 else 60_000)
                    continue
                }
                if (session == null) { session = s; back = pack(about, ByteArray(0)); last = -1 }
                val sealed = s.seal(back)
                // 끊겼다 붙을 때는 걸어 두지 않고 바로 답을 받는다. 걸어 두면 시킬 일이 생길 때까지 이어진 줄 모르고 「못 닿음」으로 남는다
                val wait = if (state != "ok") 0 else if (power.isInteractive) 50 else 600
                val r = post("/api/droid/next?sid=${s.sid}&n=${s.sent}&wait=$wait", "application/octet-stream", sealed, wait)
                if (r.code == 410) { session = null; continue } // PC가 다시 켜졌다
                if (r.code != 200) throw IOException("답 ${r.code}")
                say("ok")
                pause = 0
                val job = JSONObject(String(s.open(r.body)))
                if (!job.has("id")) { back = pack(JSONObject(), ByteArray(0)); continue }
                val id = job.getLong("id")
                if (id == last) continue
                val out = JSONObject().put("id", id)
                var blob = ByteArray(0)
                try {
                    val a = hands.run(job.getString("op"), job)
                    out.put("ok", true).put("value", a.value ?: JSONObject.NULL)
                    blob = a.blob
                } catch (e: Stop) {
                    out.put("ok", false).put("error", e.message)
                } catch (e: Exception) {
                    out.put("ok", false).put("error", "폰 앱 오류: $e")
                }
                back = pack(out, blob)
                last = id
            } catch (e: Exception) {
                if (!run) break
                if (fresh) { fresh = false; continue }
                say(why(hands))
                pause = if (pause == 0L) 1_000 else minOf(pause * 2, if (power.isInteractive) 15_000 else 300_000)
                if (rest(pause)) pause = 0
            }
        }
    }

    /** 깨우면 true */
    private fun rest(ms: Long): Boolean = synchronized(lock) {
        if (!poked && run) lock.wait(ms)
        poked.also { poked = false }
    }

    /** 못 닿는 까닭 */
    @Suppress("DEPRECATION")
    private fun why(c: Context): String {
        val cm = c.getSystemService(ConnectivityManager::class.java)
        val nets = cm.allNetworks
        // 폰에 tailnet 주소(100.64.0.0/10)가 있으면 Tailscale 이 켜진 것
        val ts = nets.any { n -> cm.getLinkProperties(n)?.linkAddresses.orEmpty().any { a -> (a.address as? Inet4Address)?.address?.let { (it[0].toInt() and 0xff) == 100 && (it[1].toInt() and 0xc0) == 64 } == true } }
        val online = nets.any { n -> cm.getNetworkCapabilities(n)?.run { hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN) && hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) } == true }
        return if (!online) "net" else if (!ts) "ts" else "pc"
    }
}
