package id.awankita.sync

import android.app.Activity
import android.app.DownloadManager
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.util.Base64
import android.webkit.*
import android.widget.Toast

class MainActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("cfg", MODE_PRIVATE) }
    private lateinit var web: WebView
    private var files: ValueCallback<Array<Uri>>? = null
    private var loaded = ""
    private var tried = false

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        web = WebView(this).apply { fitsSystemWindows = true }
        web.settings.javaScriptEnabled = true
        web.settings.domStorageEnabled = true
        web.settings.userAgentString += " AwanKitaApp"
        web.webViewClient = object : WebViewClient() {
            override fun onReceivedHttpAuthRequest(v: WebView, h: HttpAuthHandler, host: String, realm: String) {
                // password hanya dikirim ke server yang diatur
                if (!tried && host == Uri.parse(prefs.getString("url", "")).host) {
                    tried = true
                    h.proceed(prefs.getString("user", ""), prefs.getString("pass", ""))
                } else {
                    h.cancel()
                    settings(true)
                }
            }
            override fun onPageFinished(v: WebView, url: String) { tried = false }
            override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                if (r.url.scheme == "awankita") { settings(); return true }
                return false
            }
        }
        web.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(v: WebView, cb: ValueCallback<Array<Uri>>, p: FileChooserParams): Boolean {
                files?.onReceiveValue(null)
                files = cb
                startActivityForResult(p.createIntent().putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), 1)
                return true
            }
        }
        web.setDownloadListener { url, _, disposition, mime, _ ->
            try {
                val login = prefs.getString("user", "") + ":" + prefs.getString("pass", "")
                val name = URLUtil.guessFileName(url, disposition, mime)
                val request = DownloadManager.Request(Uri.parse(url))
                    .addRequestHeader("Authorization", "Basic " + Base64.encodeToString(login.toByteArray(), Base64.NO_WRAP))
                    .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
                    .setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
                getSystemService(DownloadManager::class.java).enqueue(request)
                Toast.makeText(this, "Mengunduh $name", Toast.LENGTH_SHORT).show()
            } catch (e: Exception) {
                Toast.makeText(this, "Unduhan gagal: ${e.message}", Toast.LENGTH_LONG).show()
            }
        }
        setContentView(web)
        if (prefs.getString("pass", "").isNullOrEmpty()) settings(true)
    }

    private fun settings(r: Boolean = false) = startActivity(Intent(this, if (r) LoginActivity::class.java else SyncActivity::class.java))

    override fun onResume() {
        super.onResume()
        val now = listOf("url", "user", "pass").joinToString("|") { prefs.getString(it, "")!! }
        if (now != loaded && !prefs.getString("pass", "").isNullOrEmpty()) {
            loaded = now
            tried = false
            web.loadUrl(prefs.getString("url", "")!!)
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        if (request != 1) return
        val many = data?.clipData
        val picked = if (result != RESULT_OK) null
            else if (many != null) Array(many.itemCount) { many.getItemAt(it).uri }
            else data?.data?.let { arrayOf(it) }
        files?.onReceiveValue(picked)
        files = null
    }
}
