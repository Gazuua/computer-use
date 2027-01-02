package io.github.gazuua.pcphone

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Bundle
import android.os.PowerManager
import android.provider.Settings
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import org.json.JSONObject
import java.lang.ref.WeakReference

/** 등록 번호 · 접근성 켜기 · 폰 쓰기 · 멈춤. 앱 안에 든 화면(assets/web/ctl.html)만 띄우고 바깥 주소는 열지 않는다 */
class MainActivity : Activity() {
    companion object {
        private const val HOME = "https://app.invalid/"
        private var now = WeakReference<MainActivity>(null)
        @Volatile var front = false
            private set

        fun changed() { now.get()?.run { runOnUiThread { web.evaluateJavascript("window.draw&&draw()", null) } } }
    }

    private lateinit var root: FrameLayout
    private lateinit var web: WebView

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        window.setDecorFitsSystemWindows(false)
        root = FrameLayout(this)
        web = WebView(this)
        root.addView(web, FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
        setContentView(root)
        root.setOnApplyWindowInsetsListener { v, i ->
            val b = i.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            v.setPadding(b.left, b.top, b.right, b.bottom)
            WindowInsets.CONSUMED
        }
        theme()
        web.settings.run { javaScriptEnabled = true; allowFileAccess = false; allowContentAccess = false; textZoom = 100 }
        web.addJavascriptInterface(Bridge(), "ctl")
        web.webViewClient = Client()
        web.loadUrl(HOME + "ctl.html")
        now = WeakReference(this)
    }

    override fun onResume() {
        super.onResume()
        front = true
        if (Hands.now == null) Link.hello(applicationContext) else Link.poke()
        changed()
    }

    override fun onPause() {
        front = false
        super.onPause()
    }

    override fun onDestroy() {
        root.removeAllViews()
        web.destroy()
        super.onDestroy()
    }

    override fun onConfigurationChanged(c: Configuration) {
        super.onConfigurationChanged(c)
        getTheme().rebase()
        theme()
        changed()
    }

    private fun night() = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

    private fun theme() {
        val bg = getColor(R.color.bg)
        root.setBackgroundColor(bg)
        web.setBackgroundColor(bg)
        val light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        window.insetsController?.setSystemBarsAppearance(if (night()) 0 else light, light)
    }

    private fun go(i: Intent) = runOnUiThread { runCatching { startActivity(i) } }

    private inner class Client : WebViewClient() {
        private val types = mapOf("html" to "text/html", "css" to "text/css", "js" to "text/javascript", "woff2" to "font/woff2")

        override fun shouldInterceptRequest(v: WebView, r: WebResourceRequest): WebResourceResponse {
            val name = r.url.toString().removePrefix(HOME)
            val type = types[name.substringAfterLast('.')]
            val h = mapOf("Content-Security-Policy" to "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'")
            val file = if (type != null && name.matches(Regex("[A-Za-z0-9.-]+"))) runCatching { assets.open("web/$name") }.getOrNull() else null
            return if (file == null) WebResourceResponse("text/plain", "utf-8", 404, "Not Found", h, ByteArray(0).inputStream())
            else WebResourceResponse(type, if (type!!.startsWith("text/")) "utf-8" else null, 200, "OK", h, file)
        }

        override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest) = true
    }

    /** 화면이 부르는 것 (window.ctl) */
    @SuppressLint("BatteryLife")
    private inner class Bridge {
        @JavascriptInterface
        fun state(): String = JSONObject().put("link", Link.state).put("on", Hands.now != null).put("digits", runCatching { Ident.digits }.getOrDefault(""))
            .put("paused", Hands.paused(this@MainActivity)).put("lent", Hands.lent(this@MainActivity)).put("battery", getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName))
            .put("version", BuildConfig.VERSION_NAME).put("dark", night()).put("scale", resources.configuration.fontScale).toString()

        @JavascriptInterface
        fun access() = go(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))

        @JavascriptInterface
        fun info() = go(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$packageName")))

        @JavascriptInterface
        fun battery() = go(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))

        @JavascriptInterface
        fun set(paused: Boolean, lent: Boolean) = Hands.set(this@MainActivity, paused, lent)

        @JavascriptInterface
        fun retry() { if (front) Link.retry(applicationContext) }
    }
}
