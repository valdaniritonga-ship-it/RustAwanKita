package id.awankita.sync

import android.app.*
import android.content.*
import android.net.ConnectivityManager
import android.net.Uri
import android.os.IBinder
import android.os.PowerManager
import android.util.Base64
import androidx.documentfile.provider.DocumentFile
import org.json.JSONArray
import java.io.FileInputStream
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

class Boot : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (c.getSharedPreferences("cfg", 0).getBoolean("on", false)) {
            c.startForegroundService(Intent(c, SyncService::class.java))
        }
    }
}

/** Sinkron dua arah. Penghapusan sengaja tidak diteruskan ke sisi lain. */
class SyncService : Service() {
    private val cfg by lazy { getSharedPreferences("cfg", 0) }
    private val base by lazy { getSharedPreferences("state", 0) }
    @Volatile private var running = false
    private var worker: Thread? = null
    private val chunk = 4 * 1024 * 1024

    override fun onBind(i: Intent?): IBinder? = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("sync", "Sinkron", NotificationManager.IMPORTANCE_LOW))
        startForeground(1, note("Menunggu"))
        if (!running) {
            running = true
            val previous = worker
            worker = thread { previous?.join(); loop() }
        }
        return START_STICKY
    }

    override fun onDestroy() { running = false }

    private fun note(text: String) = Notification.Builder(this, "sync")
        .setSmallIcon(android.R.drawable.stat_notify_sync).setContentTitle("AwanKita")
        .setContentText(text).setOnlyAlertOnce(true).build()

    private fun show(text: String) {
        cfg.edit().putString("last", text).apply()
        getSystemService(NotificationManager::class.java).notify(1, note(text))
    }

    private fun loop() {
        val lock = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "awankita:sync")
        lock.setReferenceCounted(false)
        while (running) {
            if (!getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered) {
                try {
                    lock.acquire(60 * 60 * 1000L)
                    val root = DocumentFile.fromTreeUri(this, Uri.parse(cfg.getString("tree", "")))!!
                    var path = ""
                    for (part in cfg.getString("remote", "")!!.split('/').filter { it.isNotEmpty() }) {
                        path += "/" + Uri.encode(part)
                        makeDir(path)
                    }
                    sync(root, path)
                    show("Tersinkron")
                } catch (e: Exception) {
                    if (running) show("Gagal, dicoba lagi: ${e.message}")
                } finally {
                    lock.release()
                }
            }
            Thread.sleep(15000)
        }
    }

    private fun sync(dir: DocumentFile, path: String) {
        val local = dir.listFiles().filter { it.name?.startsWith(".") == false }.associateBy { it.name!! }
        val list = JSONArray(request("/api/list$path").inputStream.bufferedReader().use { it.readText() })
        val remote = (0 until list.length()).map { list.getJSONObject(it) }
            .filter { !it.getString("name").startsWith(".") }.associateBy { it.getString("name") }
        for (name in local.keys + remote.keys) {
            if (!running) error("dihentikan")
            val l = local[name]
            val r = remote[name]
            val target = path + "/" + Uri.encode(name)
            if (l?.isDirectory == true || r?.getBoolean("dir") == true) {
                // jangan campur file dan folder bernama sama
                if (l?.isFile == true || r?.getBoolean("dir") == false) continue
                val key = "dir:$target"
                // folder yang pernah sinkron lalu dihapus di satu sisi tidak dibuat lagi
                if ((l == null || r == null) && base.getBoolean(key, false)) continue
                if (r == null) makeDir(target)
                sync(l ?: dir.createDirectory(name)!!, target)
                base.edit().putBoolean(key, true).apply()
                continue
            }
            // file yang masih ditulis (misalnya sedang merekam) ditunda
            if (l != null && System.currentTimeMillis() - l.lastModified() < 10000) continue
            val lm = l?.let { "${it.length()}:${it.lastModified()}" }
            val rm = r?.let { "${it.getLong("size")}:${it.getLong("modified")}" }
            val old = base.getString(target, null)?.split('|')
            val lNew = lm != null && lm != old?.get(0)
            val rNew = rm != null && rm != old?.get(1)
            when {
                l != null && r != null && old == null && l.length() == r.getLong("size") -> save(target, lm!!, rm!!)
                l != null && r != null && lNew && rNew -> {
                    // bentrok: simpan dua-duanya
                    val dot = name.lastIndexOf('.').let { if (it > 0) it else name.length }
                    val copy = name.substring(0, dot) + " (server ${r.getLong("modified")})" + name.substring(dot)
                    download(dir, copy, target, r.getLong("size"), r.getLong("modified"))
                    upload(l, target, lm!!)
                }
                l != null && lNew -> upload(l, target, lm!!)
                r != null && rNew -> {
                    val file = download(dir, name, target, r.getLong("size"), r.getLong("modified"))
                    save(target, "${file.length()}:${file.lastModified()}", rm!!)
                }
            }
        }
    }

    private fun save(key: String, local: String, remote: String) =
        base.edit().putString(key, "$local|$remote").apply()

    private fun upload(file: DocumentFile, path: String, mark: String) {
        show("Mengunggah ${file.name}")
        val total = file.length()
        val id = "$total-${file.lastModified()}"
        var offset = request("/api/chunk$path?id=$id").inputStream.bufferedReader().use { it.readText() }.toLong()
        var reply = ""
        contentResolver.openFileDescriptor(file.uri, "r")!!.use { fd ->
            val input = FileInputStream(fd.fileDescriptor)
            input.channel.position(offset)
            val buf = ByteArray(chunk)
            do {
                val want = minOf(chunk.toLong(), total - offset).toInt()
                var got = 0
                while (got < want) {
                    val n = input.read(buf, got, want - got)
                    if (n < 0) error("file berubah saat diunggah")
                    got += n
                }
                val conn = request("/api/chunk$path?id=$id&offset=$offset&total=$total", "PUT", buf, got)
                reply = conn.inputStream.bufferedReader().use { it.readText() }
                offset += got
                if (!running) error("dihentikan")
            } while (offset < total)
        }
        if (reply.isNotEmpty()) save(path, mark, reply)
    }

    private fun download(dir: DocumentFile, name: String, path: String, size: Long, modified: Long): DocumentFile {
        show("Mengunduh $name")
        val tmp = ".part-$size-$modified-$name"
        val part = dir.findFile(tmp) ?: dir.createFile("application/octet-stream", tmp)!!
        if (part.length() < size) {
            val conn = request("/api/chunk$path?offset=${part.length()}")
            contentResolver.openOutputStream(part.uri, "wa")!!.use { out -> conn.inputStream.use { it.copyTo(out) } }
        }
        if (part.length() != size) error("unduhan $name belum lengkap")
        dir.findFile(name)?.delete()
        if (!part.renameTo(name)) error("gagal menyimpan $name")
        return dir.findFile(name)!!
    }

    private fun request(path: String, method: String = "GET", body: ByteArray? = null, len: Int = 0): HttpURLConnection {
        val conn = connect(path, method)
        if (body != null) {
            conn.doOutput = true
            conn.setFixedLengthStreamingMode(len)
            conn.outputStream.use { it.write(body, 0, len) }
        }
        if (conn.responseCode !in 200..299) error(if (conn.responseCode == 401) "password atau user salah (401)" else "server menolak (${conn.responseCode}) di ${path.substringBefore('?')}")
        return conn
    }

    private fun connect(path: String, method: String): HttpURLConnection {
        val conn = URL(cfg.getString("url", "") + path).openConnection() as HttpURLConnection
        val login = cfg.getString("user", "") + ":" + cfg.getString("pass", "")
        conn.setRequestProperty("Authorization", "Basic " + Base64.encodeToString(login.toByteArray(), Base64.NO_WRAP))
        conn.setRequestProperty("x-awankita", "1")
        conn.connectTimeout = 15000
        conn.readTimeout = 60000
        conn.requestMethod = method
        return conn
    }

    private fun makeDir(path: String) {
        val code = connect("/api/file$path", "POST").responseCode
        if (code != 201 && code != 409) error(if (code == 401) "password atau user salah (401)" else "buat folder ditolak ($code)")
    }
}
