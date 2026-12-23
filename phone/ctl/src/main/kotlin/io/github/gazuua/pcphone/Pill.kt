package io.github.gazuua.pcphone

import android.accessibilityservice.AccessibilityService
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.WindowInsets
import android.view.WindowManager
import android.view.WindowManager.LayoutParams
import android.widget.TextView
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** 조작하는 동안 위에 떠 있는 표시. 누르면 멈춘다 */
class Pill(private val s: AccessibilityService, private val stop: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val wm = s.getSystemService(WindowManager::class.java)
    private val off = Runnable { remove() }
    private var view: TextView? = null
    @Volatile private var at: Rect? = null
    @Volatile private var up = false

    fun show() {
        up = true
        main.post {
            if (view == null) runCatching { add() }
            main.removeCallbacks(off)
            main.postDelayed(off, 5_000)
        }
    }

    fun hide() { main.post { main.removeCallbacks(off); remove() } }

    /** 누르려는 자리를 가리고 있으면 비킨다. 엔진이 누른 것이 「멈춤」으로 가지 않게 */
    fun yield(x: Int, y: Int) {
        if (at?.contains(x, y) == true) clear()
    }

    /** 치우고, 화면에서 사라질 때까지 기다린다 */
    fun clear() {
        if (!up) return
        val done = CountDownLatch(1)
        main.post { remove(); main.postDelayed({ done.countDown() }, 80) }
        done.await(1, TimeUnit.SECONDS)
    }

    private fun add() {
        val dp = s.resources.displayMetrics.density
        val v = TextView(s).apply {
            text = "PC 조작 중 · 멈춤"
            textSize = 13f
            setTextColor(0xFFFFFFFF.toInt())
            background = GradientDrawable().apply { setColor(0xE6A9532E.toInt()); cornerRadius = 99 * dp }
            setPadding((14 * dp).toInt(), (6 * dp).toInt(), (14 * dp).toInt(), (6 * dp).toInt())
            setOnClickListener { stop(); remove() }
        }
        val top = wm.currentWindowMetrics.windowInsets.getInsetsIgnoringVisibility(WindowInsets.Type.statusBars() or WindowInsets.Type.displayCutout()).top
        val p = LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_LAYOUT_IN_SCREEN or LayoutParams.FLAG_LAYOUT_NO_LIMITS, PixelFormat.TRANSLUCENT)
        p.gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
        p.y = top
        wm.addView(v, p)
        view = v
        up = true
        v.post { val o = IntArray(2); v.getLocationOnScreen(o); at = Rect(o[0], o[1], o[0] + v.width, o[1] + v.height) }
    }

    private fun remove() {
        view?.let { runCatching { wm.removeView(it) } }
        view = null
        at = null
        up = false
    }
}
