package io.github.gazuua.pcphone

import android.accessibilityservice.AccessibilityService
import android.annotation.SuppressLint
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.drawable.GradientDrawable
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowInsets
import android.view.WindowManager
import android.view.WindowManager.LayoutParams
import android.widget.LinearLayout
import android.widget.TextView
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.math.abs

/**
 * 위에 떠 있는 표시
 * - 조작하는 동안: 「폰 쓰기」와 「멈춤」. 마지막 조작에서 조금 지나면 사라진다
 * - 사용자가 폰을 쓰는 동안: 「PC 이어서」. 누를 때까지 떠 있고, 가리면 끌어서 옮긴다
 */
class Pill(private val s: AccessibilityService, private val use: () -> Unit, private val stop: () -> Unit, private val back: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val wm = s.getSystemService(WindowManager::class.java)
    private val off = Runnable { if (!lent) remove() }
    private var view: View? = null
    @Volatile private var at: Rect? = null
    @Volatile private var up = false
    @Volatile private var lent = false

    fun show() {
        if (lent) return
        up = true
        main.post {
            if (lent) return@post
            if (view == null) runCatching { add() }
            main.removeCallbacks(off)
            main.postDelayed(off, 15_000)
        }
    }

    /** 사용자가 폰을 쓴다 */
    fun lend() {
        lent = true
        main.post { main.removeCallbacks(off); remove(); if (lent) runCatching { add() } }
    }

    fun hide() {
        lent = false
        main.post { main.removeCallbacks(off); if (!lent) remove() }
    }

    /** 누르려는 자리를 가리고 있으면 비킨다. 엔진이 누른 것이 단추로 가지 않게 */
    fun yield(x: Int, y: Int) {
        if (at?.contains(x, y) == true) clear()
    }

    /** 치우고, 화면에서 사라질 때까지 기다린다. 사용자가 쓰는 동안의 단추는 치우지 않는다 */
    fun clear() {
        if (!up || lent) return
        val done = CountDownLatch(1)
        main.post { if (!lent) remove(); main.postDelayed({ done.countDown() }, 80) }
        done.await(1, TimeUnit.SECONDS)
    }

    private fun text(t: String, left: Int, right: Int, fn: (() -> Unit)?) = TextView(s).apply {
        val dp = s.resources.displayMetrics.density
        text = t
        textSize = 13f
        setTextColor(if (fn == null) 0xCCFFFFFF.toInt() else 0xFFFFFFFF.toInt())
        setPadding((left * dp).toInt(), (9 * dp).toInt(), (right * dp).toInt(), (9 * dp).toInt())
        if (fn != null) setOnClickListener { fn() }
    }

    private fun add() {
        val dp = s.resources.displayMetrics.density
        val v = LinearLayout(s).apply {
            background = GradientDrawable().apply { setColor(if (lent) 0xE0333333.toInt() else 0xE6A9532E.toInt()); cornerRadius = 99 * dp }
            if (lent) addView(text("PC 이어서", 16, 16, back))
            else { addView(text("PC 조작 중", 14, 4, null)); addView(text("폰 쓰기", 10, 10, use)); addView(text("멈춤", 10, 16, stop)) }
        }
        val top = wm.currentWindowMetrics.windowInsets.getInsetsIgnoringVisibility(WindowInsets.Type.statusBars() or WindowInsets.Type.displayCutout()).top
        val p = LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, LayoutParams.TYPE_ACCESSIBILITY_OVERLAY,
            LayoutParams.FLAG_NOT_FOCUSABLE or LayoutParams.FLAG_LAYOUT_IN_SCREEN or LayoutParams.FLAG_LAYOUT_NO_LIMITS, PixelFormat.TRANSLUCENT)
        p.gravity = Gravity.TOP or Gravity.CENTER_HORIZONTAL
        p.y = top
        if (lent) drag(v.getChildAt(0), v, p)
        wm.addView(v, p)
        view = v
        up = true
        v.post { val o = IntArray(2); v.getLocationOnScreen(o); at = Rect(o[0], o[1], o[0] + v.width, o[1] + v.height) }
    }

    /** 끌면 옮기고, 그냥 누르면 누른 것이다 */
    @SuppressLint("ClickableViewAccessibility")
    private fun drag(on: View, all: View, p: LayoutParams) {
        val slop = ViewConfiguration.get(s).scaledTouchSlop
        var (x, y) = 0f to 0f
        var (px, py) = 0 to 0
        var moving = false
        on.setOnTouchListener { v, e ->
            when (e.action) {
                MotionEvent.ACTION_DOWN -> { x = e.rawX; y = e.rawY; px = p.x; py = p.y; moving = false }
                MotionEvent.ACTION_MOVE -> {
                    val (dx, dy) = (e.rawX - x) to (e.rawY - y)
                    if (moving || abs(dx) > slop || abs(dy) > slop) {
                        moving = true
                        val b = wm.currentWindowMetrics.bounds
                        val side = (b.width() - all.width) / 2
                        p.x = (px + dx.toInt()).coerceIn(-side, side)
                        p.y = (py + dy.toInt()).coerceIn(0, b.height() - all.height)
                        runCatching { wm.updateViewLayout(all, p) }
                    }
                }
                MotionEvent.ACTION_UP -> if (!moving) v.performClick()
            }
            true
        }
    }

    private fun remove() {
        view?.let { runCatching { wm.removeView(it) } }
        view = null
        at = null
        up = false
    }
}
