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
        web.addJavascriptInterface(Bridge(), "Awan")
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
                // halaman lain tidak boleh memakai jembatan "Awan"
                return r.url.authority != Uri.parse(prefs.getString("url", "")).authority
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

    inner class Bridge {
        @JavascriptInterface
        fun folders(): String = org.json.JSONArray(Pairs.all(this@MainActivity).keys().asSequence().toList()).toString()
            .replace("\\/", "/")

        @JavascriptInterface
        fun toggle(remote: String) = runOnUiThread { ask(remote) }
    }

    private fun refresh() = web.evaluateJavascript("draw()", null)

    private fun ask(remote: String) {
        val dialog = android.app.AlertDialog.Builder(this)
        if (!Environment.isExternalStorageManager()) {
            Toast.makeText(this, "Izinkan akses semua file, lalu ketuk awan lagi", Toast.LENGTH_LONG).show()
            startActivity(Intent(android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName")))
            return
        }
        if (Pairs.all(this).has(remote)) {
            dialog.setTitle("Hentikan sinkron?")
                .setMessage("$remote\nFile yang sudah ada di HP tetap disimpan.")
                .setPositiveButton("Hentikan") { _, _ -> Pairs.remove(this, remote); refresh() }
                .setNegativeButton("Batal", null)
        } else {
            val auto = "${Environment.getExternalStorageDirectory()}/AwanKita/$remote"
            dialog.setTitle("Sinkron \"$remote\"")
                .setMessage("Seluruh isi folder akan diunduh ke HP. Pastikan ruangnya cukup.")
                .setPositiveButton("Ke folder AwanKita") { _, _ -> enable(remote, auto) }
                .setNeutralButton("Pilih folder HP") { _, _ ->
                    prefs.edit().putString("pending", remote).apply()
                    startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 2)
                }
                .setNegativeButton("Batal", null)
        }
        dialog.show()
    }

    private fun enable(remote: String, local: String) {
        if (android.os.Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 3)
        Pairs.add(this, remote, local)
        refresh()
    }

    private fun picked(tree: Uri) {
        val remote = prefs.getString("pending", null) ?: return
        val id = android.provider.DocumentsContract.getTreeDocumentId(tree)
        val volume = id.substringBefore(':')
        val base = if (volume == "primary") "/storage/emulated/0" else "/storage/$volume"
        val sub = id.substringAfter(':', "")
        if (tree.authority != "com.android.externalstorage.documents" || sub.isEmpty()) {
            Toast.makeText(this, "Pilih sebuah folder di penyimpanan HP", Toast.LENGTH_LONG).show()
        } else {
            enable(remote, "$base/$sub")
        }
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
        if (request == 2 && result == RESULT_OK) data?.data?.let { picked(it) }
        if (request != 1) return
        val many = data?.clipData
        val picked = if (result != RESULT_OK) null
            else if (many != null) Array(many.itemCount) { many.getItemAt(it).uri }
            else data?.data?.let { arrayOf(it) }
        files?.onReceiveValue(picked)
        files = null
    }
}
