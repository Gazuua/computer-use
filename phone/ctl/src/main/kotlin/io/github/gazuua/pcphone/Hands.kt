package io.github.gazuua.pcphone

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.accessibilityservice.GestureDescription.StrokeDescription
import android.annotation.SuppressLint
import android.app.KeyguardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Path
import android.graphics.Rect
import android.net.Uri
import android.os.Bundle
import android.os.PowerManager
import android.os.SystemClock
import android.text.InputType
import android.view.Display
import android.view.KeyEvent
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.view.accessibility.AccessibilityWindowInfo
import android.view.inputmethod.EditorInfo
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.roundToInt

/**
 * PC가 시킨 일을 이 폰에서 한다. 화면의 요소를 그대로 보내고, 시킨 것을 누른다
 * - 무엇을 보여 주고 무엇을 승인받을지는 PC의 엔진이 정한다 (engine/src/worker/droid.rs)
 * - 여기서 스스로 지키는 것: 승인 앱과 이 앱은 읽지도 누르지도 않는다 · 비밀번호 칸의 글은 보내지 않고 넣지도 않는다 · 사용자가 멈추거나 폰을 쓰는 동안에는 아무것도 하지 않는다
 */
class Hands : AccessibilityService() {
    companion object {
        @Volatile var now: Hands? = null
            private set
        private val HIDDEN = setOf(BuildConfig.APPLICATION_ID, "io.github.gazuua.pcapprove")
        private const val MOST = 1500 // 한 번에 보내는 요소
        private const val GONE = "그 요소가 화면에서 사라짐. look을 다시 하세요"

        private fun kept(c: Context) = c.getSharedPreferences("ctl", MODE_PRIVATE)
        fun paused(c: Context) = kept(c).getBoolean("paused", false)
        /** 「폰 쓰기」를 누르고 아직 「PC 이어서」를 누르지 않았다 */
        fun lent(c: Context) = kept(c).getBoolean("lent", false)
        /** 허용(둘 다 아님) · 멈춤 · 사용자가 폰을 씀 */
        fun set(c: Context, paused: Boolean = false, lent: Boolean = false) {
            kept(c).edit().putBoolean("paused", paused).putBoolean("lent", lent).apply()
            now?.pill?.run { if (lent) lend() else hide() }
            MainActivity.changed()
        }
    }

    // 같은 요소에는 늘 같은 번호를 준다. 앱을 다시 켜도 앞의 번호와 겹치지 않게 시각에서 시작한다
    private val ids = HashMap<AccessibilityNodeInfo, Long>()
    private val nodes = HashMap<Long, AccessibilityNodeInfo>()
    private var count = System.currentTimeMillis() * 1000
    @Volatile private var moved = 0L // 화면이 마지막으로 바뀐 때
    @Volatile private var slid = 0L // 목록이 마지막으로 미끄러진 때
    private var acted = 0L // 마지막으로 누르거나 민 때
    private lateinit var pill: Pill
    private lateinit var wake: PowerManager.WakeLock

    @Suppress("DEPRECATION")
    override fun onServiceConnected() {
        pill = Pill(this, { set(this, lent = true) }, { set(this, paused = true) }, { set(this) })
        if (lent(this)) pill.lend()
        wake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.SCREEN_BRIGHT_WAKE_LOCK or PowerManager.ACQUIRE_CAUSES_WAKEUP, "pcphone:hands")
        wake.setReferenceCounted(false)
        now = this
        Link.start(this)
        MainActivity.changed()
    }

    /** 무엇이 바뀌었는지는 보지 않는다. 화면이 가라앉았는지만 안다 */
    override fun onAccessibilityEvent(e: AccessibilityEvent) {
        if (e.packageName == packageName) return
        moved = SystemClock.uptimeMillis()
        if (e.eventType == AccessibilityEvent.TYPE_VIEW_SCROLLED) slid = moved
    }

    override fun onInterrupt() {}

    override fun onUnbind(i: Intent?): Boolean {
        now = null
        Link.stop()
        pill.hide()
        MainActivity.changed()
        return super.onUnbind(i)
    }

    /** Link 의 스레드 하나에서만 부른다 */
    fun run(op: String, a: JSONObject): Reply {
        if (op == "state") return Reply(state())
        allowed()
        ready()
        if (op == "shot") { pill.clear(); return shot(a.optInt("max", 1600)).also { pill.show() } }
        pill.show()
        val r = when (op) {
            "wake" -> Reply(null)
            "tree" -> Reply(tree(a.optBoolean("settle")))
            "act" -> Reply(act(node(a.getLong("node")), a.getString("do")))
            "write" -> Reply(write(node(a.getLong("node")), a.getString("text"), a.optBoolean("add")))
            "type" -> Reply(type(a.getString("text")))
            "key" -> Reply(key(a.getString("key")))
            "touch" -> Reply(touch(a))
            "scroll" -> Reply(scroll(a))
            "open" -> Reply(open(a.getString("what")))
            else -> throw Stop("폰 앱이 모르는 일: $op. 앱을 새 버전으로 바꾸세요")
        }
        if (op != "tree" && op != "wake" && op != "scroll") acted = SystemClock.uptimeMillis()
        return r
    }

    /** 누르기 직전에도 부른다. 일을 받은 뒤에 사용자가 단추를 눌렀을 수 있다 */
    private fun allowed() {
        if (paused(this)) throw Stop("사용자가 폰에서 멈춤. 폰의 「폰 조작」 앱에서 다시 허용해야 함")
        if (lent(this)) throw Stop("사용자가 폰을 쓰는 중")
    }

    // ---- 상태 ----

    private fun state(): JSONObject {
        val pkg = active()?.root?.packageName?.toString().orEmpty()
        return JSONObject().put("pkg", pkg).put("app", label(pkg)).put("paused", paused(this)).put("lent", lent(this))
            .put("off", !getSystemService(PowerManager::class.java).isInteractive).put("locked", getSystemService(KeyguardManager::class.java).isDeviceLocked)
    }

    private fun ready() {
        val power = getSystemService(PowerManager::class.java)
        val guard = getSystemService(KeyguardManager::class.java)
        if (guard.isDeviceLocked) throw Stop("폰이 잠겨 있음. 사용자가 풀어야 함") // 깨우지 않는다
        wake.acquire(60_000)
        if (!until(1_500) { power.isInteractive }) throw Stop("폰 화면을 켜지 못함. 사용자가 켜야 함")
        // 잠금은 없고 잠금 화면만 떠 있다
        if (guard.isKeyguardLocked) {
            val r = screen()
            gesture(listOf(StrokeDescription(line(r.centerX(), r.height() * 8 / 10, r.centerX(), r.height() * 2 / 10), 0, 250)))
            if (!until(2_000) { !guard.isKeyguardLocked }) throw Stop("잠금 화면이 떠 있음. 사용자가 풀어야 함")
        }
    }

    private fun until(ms: Long, step: Long = 40, ok: () -> Boolean): Boolean {
        val end = SystemClock.uptimeMillis() + ms
        while (!ok()) { if (SystemClock.uptimeMillis() > end) return false; Thread.sleep(step) }
        return true
    }

    private fun screen(): Rect = getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds

    private fun active(): AccessibilityWindowInfo? = windows.run { firstOrNull { it.isActive && it.type != AccessibilityWindowInfo.TYPE_ACCESSIBILITY_OVERLAY } ?: firstOrNull { it.type == AccessibilityWindowInfo.TYPE_APPLICATION } }

    /** 승인 앱이나 이 앱이 보인다. 화면을 나눠 쓰면 앞에 있지 않아도 보인다 */
    private fun hidden(at: (Rect) -> Boolean = { true }) = windows.any {
        it.type != AccessibilityWindowInfo.TYPE_ACCESSIBILITY_OVERLAY && it.root?.packageName?.toString() in HIDDEN && at(Rect().also(it::getBoundsInScreen))
    }

    private fun label(pkg: String): String = runCatching { packageManager.run { getApplicationLabel(getApplicationInfo(pkg, 0)).toString() } }.getOrDefault(pkg)

    // ---- 읽기 ----

    /** 바뀌던 화면이 멎을 때까지. 계속 움직이는 화면도 있으니 3초까지만 */
    private fun settle() {
        val t = SystemClock.uptimeMillis()
        calm(250, 300, t + 3_000)
    }

    /** 화면이 `still`만큼 그대로이고, 마지막으로 한 일에서 `after`가 지날 때까지 */
    private fun calm(still: Long, after: Long, end: Long) {
        while (true) {
            val now = SystemClock.uptimeMillis()
            if (now - moved >= still && now - acted >= after || now > end) return
            Thread.sleep(20)
        }
    }

    private fun tree(settle: Boolean): JSONObject {
        if (settle) settle()
        if (nodes.size > 20_000) { ids.clear(); nodes.clear() }
        val r = screen()
        val top = active()
        val pkg = top?.root?.packageName?.toString().orEmpty()
        val out = JSONObject().put("w", r.width()).put("h", r.height()).put("pkg", pkg).put("app", label(pkg)).put("title", top?.title?.toString().orEmpty())
        if (pkg in HIDDEN) return out.put("hidden", true)
        val list = JSONArray()
        for (w in windows) {
            when (w.type) {
                AccessibilityWindowInfo.TYPE_INPUT_METHOD -> { out.put("ime", true); continue }
                AccessibilityWindowInfo.TYPE_ACCESSIBILITY_OVERLAY -> continue
                // 상태 표시줄과 아래 줄은 뺀다. 알림 창처럼 펼친 것만
                AccessibilityWindowInfo.TYPE_SYSTEM -> { val b = Rect().also(w::getBoundsInScreen); if (!w.isActive && !w.isFocused && b.height() < r.height() / 3) continue }
            }
            val root = w.getRoot(AccessibilityNodeInfo.FLAG_PREFETCH_DESCENDANTS_HYBRID) ?: continue
            if (root.packageName?.toString() in HIDDEN) continue
            walk(root, -1, list, 0)
        }
        return out.put("nodes", list)
    }

    private fun id(n: AccessibilityNodeInfo): Long {
        val i = ids.getOrPut(n) { ++count }
        nodes[i] = n
        return i
    }

    private fun walk(n: AccessibilityNodeInfo, parent: Int, list: JSONArray, depth: Int) {
        if (list.length() >= MOST || depth > 80 || !n.isVisibleToUser) return
        val f = StringBuilder()
        fun flag(on: Boolean, c: Char) { if (on) f.append(c) }
        val range = n.rangeInfo
        flag(n.isClickable, 'c'); flag(n.isLongClickable, 'l'); flag(n.isCheckable, 'k'); flag(n.isEditable, 'E'); flag(n.isScrollable, 'S')
        flag(n.isHeading, 'H'); flag(n.collectionItemInfo != null, 'i'); flag(range != null && n.actionList.contains(AccessibilityAction.ACTION_SET_PROGRESS), 'R')
        val text = if (n.isPassword) null else n.text
        var me = parent
        // 배치만 맡은 껍데기는 보내지 않는다. 안의 것은 그 위에 매단다
        if (f.isNotEmpty() || !text.isNullOrBlank() || !n.contentDescription.isNullOrBlank()) {
            flag(n.isChecked, 'K'); flag(n.isPassword, 'P'); flag(!n.isEnabled, 'D'); flag(n.isFocused, 'f'); flag(n.isSelected, 's'); flag(n.isShowingHintText, 'T')
            val b = Rect().also(n::getBoundsInScreen)
            val o = JSONObject().put("i", id(n)).put("f", f.toString()).put("b", JSONArray(intArrayOf(b.left, b.top, b.right, b.bottom)))
                .put("c", n.className?.toString()?.substringAfterLast('.').orEmpty())
            fun put(k: String, v: CharSequence?) { if (!v.isNullOrBlank()) o.put(k, v.take(2000).toString()) }
            if (parent >= 0) o.put("p", parent)
            put("t", text); put("d", n.contentDescription); put("h", n.hintText); put("s", n.stateDescription)
            put("r", n.extras?.getCharSequence("AccessibilityNodeInfo.roleDescription")); put("v", n.viewIdResourceName?.substringAfterLast('/'))
            if (range != null && range.max > range.min) put("g", "${((range.current - range.min) * 100 / (range.max - range.min)).roundToInt()}%")
            me = list.length()
            list.put(o)
        }
        for (i in 0 until n.childCount) walk(n.getChild(i) ?: continue, me, list, depth + 1)
    }

    private fun node(id: Long): AccessibilityNodeInfo {
        val n = nodes[id] ?: throw Stop(GONE)
        if (!n.refresh()) throw Stop(GONE)
        if (n.packageName?.toString() in HIDDEN) throw Stop("승인 앱과 「폰 조작」 앱은 누르지 않음")
        return n
    }

    // ---- 누르기 ----

    private fun act(n: AccessibilityNodeInfo, what: String): Any? {
        if (!n.isEnabled) throw Stop("비활성 상태라 누를 수 없음")
        val a = if (what == "long") AccessibilityNodeInfo.ACTION_LONG_CLICK else AccessibilityNodeInfo.ACTION_CLICK
        if (!n.performAction(a)) throw Stop("앱이 받지 않음. \"mouse\":true로 (손가락으로 누름)")
        return null
    }

    private fun line(x: Int, y: Int, x2: Int, y2: Int) = Path().apply { moveTo(x.toFloat(), y.toFloat()); lineTo(x2.toFloat(), y2.toFloat()) }

    private fun gesture(strokes: List<StrokeDescription>) {
        val done = CountDownLatch(1)
        var ok = false
        val g = GestureDescription.Builder().apply { strokes.forEach(::addStroke) }.build()
        val sent = dispatchGesture(g, object : GestureResultCallback() {
            override fun onCompleted(d: GestureDescription) { ok = true; done.countDown() }
            override fun onCancelled(d: GestureDescription) { done.countDown() }
        }, null)
        done.await(if (sent) strokes.maxOf { it.startTime + it.duration } + 2_000 else 0, TimeUnit.MILLISECONDS)
        if (ok) return
        // 사용자의 손가락이 닿으면 끊긴다. 누른 것이 「폰 쓰기」였는지 보고 말한다
        Thread.sleep(300)
        allowed()
        throw Stop("손가락 누르기가 끊김. 사용자가 폰을 만지는 중일 수 있음")
    }

    private fun touch(a: JSONObject): Any? {
        val p = a.getJSONArray("path").let { v -> List(v.length()) { i -> v.getJSONArray(i).let { it.getInt(0) to it.getInt(1) } } }
        val ms = a.getLong("ms")
        val hold = a.optLong("hold")
        val all = screen()
        for ((x, y) in p) {
            if (!all.contains(x, y)) throw Stop("화면 밖의 자리")
            if (hidden { it.contains(x, y) }) throw Stop("승인 앱과 「폰 조작」 앱은 누르지 않음")
            pill.yield(x, y)
        }
        allowed()
        val (x, y) = p.first()
        if (p.size == 1) {
            val dot = Path().apply { moveTo(x.toFloat(), y.toFloat()) }
            gesture(List(a.optInt("times", 1).coerceIn(1, 3)) { StrokeDescription(dot, it * (ms + 90), ms) })
            return null
        }
        val (x2, y2) = p.last()
        val path = line(x, y, x2, y2)
        if (hold == 0L) { gesture(listOf(StrokeDescription(path, 0, ms))); return null }
        // 길게 눌러 집은 다음 옮긴다
        val first = StrokeDescription(line(x, y, x, y + 1), 0, hold, true)
        gesture(listOf(first))
        gesture(listOf(first.continueStroke(path, 0, ms, false)))
        return null
    }

    /** 몇 화면 넘겼는지. 더 넘어가지 않으면 거기까지 */
    private fun scroll(a: JSONObject): Int {
        val down = a.getBoolean("down")
        val n = if (a.isNull("node")) null else node(a.getLong("node"))
        val b = Rect(screen()).also { r -> n?.getBoundsInScreen(r) }
        var went = 0
        repeat(a.getInt("pages")) {
            allowed()
            val from = SystemClock.uptimeMillis()
            if (a.optBoolean("finger")) {
                val (low, high) = (b.top + b.height() * 3 / 4) to (b.top + b.height() / 4)
                val (y, y2) = if (down) low to high else high to low
                pill.yield(b.centerX(), y)
                // 떼기 전에 잠깐 멈춘다. 그냥 떼면 목록이 미끄러져 몇 줄을 건너뛴다
                val first = StrokeDescription(line(b.centerX(), y, b.centerX(), y2), 0, 350, true)
                gesture(listOf(first))
                gesture(listOf(first.continueStroke(line(b.centerX(), y2, b.centerX(), y2 + 1), 0, 150, false)))
            } else if (n?.performAction(if (down) AccessibilityNodeInfo.ACTION_SCROLL_FORWARD else AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD) != true) return went
            went++
            acted = SystemClock.uptimeMillis()
            // 미끄러지는 동안에는 소식이 이어진다. 그림이 뒤늦게 뜨는 것은 기다리지 않는다. 소식을 주지 않는 앱은 넉넉히 기다린다
            // 안드로이드는 미끄러진다는 소식을 0.1초에 한 번만 준다. 그보다 짧게 기다리면 움직이는 중에 읽는다
            until(350, 10) { slid >= from }
            if (slid >= from) until(900, 10) { SystemClock.uptimeMillis() - slid >= 120 }
        }
        return went
    }

    // ---- 글 ----

    private fun text(n: AccessibilityNodeInfo) = if (n.isShowingHintText) "" else n.text?.toString().orEmpty()

    private fun write(n: AccessibilityNodeInfo, text: String, add: Boolean): String {
        if (n.isPassword) throw Stop("비밀번호 칸은 사용자가 직접 입력해야 함")
        if (!n.isFocused) n.performAction(AccessibilityNodeInfo.ACTION_FOCUS)
        val all = if (add) text(n) + text else text
        val b = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, all) }
        if (!n.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, b)) {
            // 스스로 그리는 칸. 눌러서 자판을 띄운 다음 글을 넣는다
            if (!add && text(n).isNotEmpty()) throw Stop("칸의 글을 바꿀 수 없음. 지운 다음 type으로")
            n.performAction(AccessibilityNodeInfo.ACTION_CLICK)
            until(1_500) { inputMethod?.currentInputConnection != null }
            type(text)
        }
        until(600) { n.refresh() && text(n).contains(text) }
        return text(n)
    }

    private fun input() = inputMethod?.currentInputConnection ?: throw Stop("글을 넣을 칸이 없음. into에 번호를 적으세요")

    private fun type(text: String): Any? {
        val ic = input()
        val kind = inputMethod?.currentInputEditorInfo?.inputType ?: 0
        val sort = kind and InputType.TYPE_MASK_VARIATION
        val secret = when (kind and InputType.TYPE_MASK_CLASS) {
            InputType.TYPE_CLASS_TEXT -> sort == InputType.TYPE_TEXT_VARIATION_PASSWORD || sort == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD || sort == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
            InputType.TYPE_CLASS_NUMBER -> sort == InputType.TYPE_NUMBER_VARIATION_PASSWORD
            else -> false
        }
        if (secret) throw Stop("비밀번호 칸은 사용자가 직접 입력해야 함")
        ic.commitText(text, 1, null)
        return null
    }

    private fun key(k: String): Any? {
        val global = mapOf("back" to GLOBAL_ACTION_BACK, "home" to GLOBAL_ACTION_HOME, "recents" to GLOBAL_ACTION_RECENTS, "notifications" to GLOBAL_ACTION_NOTIFICATIONS)[k]
        if (global != null) { if (!performGlobalAction(global)) throw Stop("폰이 받지 않음"); return null }
        val ic = input()
        if (k == "enter") {
            val o = inputMethod?.currentInputEditorInfo?.imeOptions ?: 0
            val go = o and EditorInfo.IME_MASK_ACTION
            // 검색 · 보내기 · 다음처럼 정해 둔 것이 있으면 그것을, 없으면 줄바꿈
            if (o and EditorInfo.IME_FLAG_NO_ENTER_ACTION == 0 && go != EditorInfo.IME_ACTION_NONE && go != EditorInfo.IME_ACTION_UNSPECIFIED) { ic.performEditorAction(go); return null }
        }
        val code = mapOf("enter" to KeyEvent.KEYCODE_ENTER, "backspace" to KeyEvent.KEYCODE_DEL, "tab" to KeyEvent.KEYCODE_TAB, "up" to KeyEvent.KEYCODE_DPAD_UP,
            "down" to KeyEvent.KEYCODE_DPAD_DOWN, "left" to KeyEvent.KEYCODE_DPAD_LEFT, "right" to KeyEvent.KEYCODE_DPAD_RIGHT)[k] ?: throw Stop("모르는 키: $k")
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code))
        ic.sendKeyEvent(KeyEvent(KeyEvent.ACTION_UP, code))
        return null
    }

    // ---- 열기 ----

    /** 앱 이름 · 패키지 · 웹 주소 */
    @SuppressLint("QueryPermissionsNeeded")
    private fun open(what: String): JSONObject {
        val go: Intent
        var pkg = ""
        if (what.startsWith("https://", true) || what.startsWith("http://", true)) go = Intent(Intent.ACTION_VIEW, Uri.parse(what))
        else {
            val apps = packageManager.queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
                .map { it.activityInfo.packageName to it.loadLabel(packageManager).toString() }.filter { it.first !in HIDDEN }.distinct()
            val tight = { s: String -> s.lowercase().filterNot(Char::isWhitespace) }
            val q = tight(what)
            val hit = apps.filter { it.first == what }.ifEmpty { apps.filter { tight(it.second) == q } }.ifEmpty { apps.filter { tight(it.second).contains(q) } }
            if (hit.isEmpty()) throw Stop("그런 앱이 없음: $what")
            if (hit.size > 1) throw Stop("여러 앱이 맞음. 하나를 고르세요: ${hit.take(8).joinToString(" · ") { "${it.second} (${it.first})" }}")
            pkg = hit[0].first
            go = packageManager.getLaunchIntentForPackage(pkg) ?: throw Stop("열 수 없는 앱: $what")
        }
        val before = active()?.root?.packageName?.toString()
        try { startActivity(go.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } catch (e: Exception) { throw Stop("열지 못함: ${e.message}") }
        until(5_000) { active()?.root?.packageName?.toString().let { if (pkg.isEmpty()) it != before else it == pkg } }
        val now = active()?.root?.packageName?.toString().orEmpty()
        return JSONObject().put("pkg", now).put("app", label(now))
    }

    // ---- 찍기 ----

    private fun shot(max: Int): Reply {
        if (hidden()) throw Stop("승인 앱과 「폰 조작」 앱은 찍지 않음")
        val done = CountDownLatch(1)
        var pic: Bitmap? = null
        var why = 0
        takeScreenshot(Display.DEFAULT_DISPLAY, { it.run() }, object : TakeScreenshotCallback {
            override fun onSuccess(r: ScreenshotResult) {
                r.hardwareBuffer.use { h -> pic = Bitmap.wrapHardwareBuffer(h, r.colorSpace)?.copy(Bitmap.Config.ARGB_8888, false) }
                done.countDown()
            }
            override fun onFailure(code: Int) { why = code; done.countDown() }
        })
        done.await(5, TimeUnit.SECONDS)
        val full = pic ?: throw Stop("화면을 찍지 못함 ($why)")
        val k = minOf(1.0, max.toDouble() / maxOf(full.width, full.height))
        val b = Bitmap.createScaledBitmap(full, (full.width * k).roundToInt(), (full.height * k).roundToInt(), true)
        // 찍기를 막은 앱은 검게만 나온다. 위아래 줄은 빼고 본다
        val black = (1..20).all { y -> (0..9).all { x -> b.getPixel(b.width * (x * 2 + 1) / 20, b.height * (y + 3) / 27) and 0xffffff == 0 } }
        val out = ByteArrayOutputStream()
        b.compress(Bitmap.CompressFormat.JPEG, 82, out)
        return Reply(JSONObject().put("w", b.width).put("h", b.height).put("scale", b.width.toDouble() / full.width).put("black", black), out.toByteArray())
    }
}
