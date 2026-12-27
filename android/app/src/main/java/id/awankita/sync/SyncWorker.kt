package id.awankita.sync

import android.content.Context
import android.net.Uri
import android.util.Base64
import androidx.documentfile.provider.DocumentFile
import androidx.work.Worker
import androidx.work.WorkerParameters
import java.net.HttpURLConnection
import java.net.URL
import java.text.DateFormat
import java.util.Date

/** Unggah satu arah HP -> server. Tidak pernah menghapus apa pun. */
class SyncWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
    private val cfg = context.getSharedPreferences("cfg", Context.MODE_PRIVATE)
    private val done = context.getSharedPreferences("done", Context.MODE_PRIVATE)
    private var sent = 0

    override fun doWork(): Result = synchronized(lock) {
        try {
            val tree = Uri.parse(cfg.getString("tree", null) ?: return Result.failure())
            val root = DocumentFile.fromTreeUri(applicationContext, tree) ?: return Result.failure()
            var path = ""
            for (part in cfg.getString("remote", "")!!.split('/').filter { it.isNotEmpty() }) {
                path += "/" + Uri.encode(part)
                makeDir(path)
            }
            walk(root, path)
            report("Berhasil, $sent file baru terkirim")
            Result.success()
        } catch (e: Exception) {
            report("Gagal setelah $sent file: ${e.message}")
            Result.retry()
        }
    }

    private fun walk(dir: DocumentFile, path: String) {
        for (file in dir.listFiles()) {
            if (isStopped) return
            val name = file.name ?: continue
            if (name.startsWith(".")) continue
            val target = path + "/" + Uri.encode(name)
            if (file.isDirectory) {
                makeDir(target)
                walk(file, target)
                continue
            }
            val key = cfg.getString("url", "") + target
            val mark = "${file.length()}:${file.lastModified()}"
            if (done.getString(key, null) == mark) continue
            upload(file, target)
            done.edit().putString(key, mark).apply()
            sent++
        }
    }

    private fun open(path: String, method: String): HttpURLConnection {
        val conn = URL(cfg.getString("url", "") + "/dav" + path).openConnection() as HttpURLConnection
        val login = cfg.getString("user", "") + ":" + cfg.getString("pass", "")
        conn.setRequestProperty("Authorization", "Basic " + Base64.encodeToString(login.toByteArray(), Base64.NO_WRAP))
        conn.connectTimeout = 15000
        conn.readTimeout = 60000
        conn.requestMethod = method
        return conn
    }

    private fun makeDir(path: String) {
        // HttpURLConnection menolak MKCOL, jadi cek dulu lalu buat lewat API web
        val api = URL(cfg.getString("url", "") + "/api/file" + path).openConnection() as HttpURLConnection
        val login = cfg.getString("user", "") + ":" + cfg.getString("pass", "")
        api.setRequestProperty("Authorization", "Basic " + Base64.encodeToString(login.toByteArray(), Base64.NO_WRAP))
        api.setRequestProperty("x-awankita", "1")
        api.requestMethod = "POST"
        val code = api.responseCode
        api.disconnect()
        // 409 = folder sudah ada
        if (code != 201 && code != 409) error("buat folder ditolak ($code)")
    }

    private fun upload(file: DocumentFile, path: String) {
        val conn = open(path, "PUT")
        conn.doOutput = true
        conn.setFixedLengthStreamingMode(file.length())
        applicationContext.contentResolver.openInputStream(file.uri).use { input ->
            conn.outputStream.use { out -> requireNotNull(input).copyTo(out) }
        }
        val code = conn.responseCode
        conn.disconnect()
        if (code !in 200..299) error("unggah ditolak ($code)")
    }

    private fun report(text: String) {
        cfg.edit().putString("last", DateFormat.getDateTimeInstance().format(Date()) + "\n" + text).apply()
    }

    companion object {
        private val lock = Any()
    }
}
