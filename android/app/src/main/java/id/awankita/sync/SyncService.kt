package id.awankita.sync

import android.app.*
import android.content.*
import android.net.ConnectivityManager
import android.os.Environment
import android.os.IBinder
import android.os.PowerManager
import org.json.JSONObject
import java.io.File
import kotlin.concurrent.thread

/** Jembatan ke Rust */
object Core {
    init { System.loadLibrary("awankita_core") }
    external fun sync(config: String): String
    external fun stop()
}

/** Daftar pasangan: folder server -> folder HP */
object Pairs {
    fun all(c: Context) = JSONObject(c.getSharedPreferences("cfg", 0).getString("pairs", "{}")!!)

    private fun save(c: Context, pairs: JSONObject) =
        c.getSharedPreferences("cfg", 0).edit().putString("pairs", pairs.toString())
            .putBoolean("on", pairs.length() > 0).apply()

    fun add(c: Context, remote: String, local: String) {
        File(local).mkdirs()
        save(c, all(c).put(remote, local))
        c.startForegroundService(Intent(c, SyncService::class.java))
    }

    fun remove(c: Context, remote: String) {
        val pairs = all(c)
        pairs.remove(remote)
        save(c, pairs)
        if (pairs.length() == 0) c.stopService(Intent(c, SyncService::class.java)) else Core.stop()
    }
}

class Boot : BroadcastReceiver() {
    override fun onReceive(c: Context, i: Intent) {
        if (c.getSharedPreferences("cfg", 0).getBoolean("on", false)) {
            c.startForegroundService(Intent(c, SyncService::class.java))
        }
    }
}

class SyncService : Service() {
    private val cfg by lazy { getSharedPreferences("cfg", 0) }
    @Volatile private var running = false
    private var worker: Thread? = null

    override fun onBind(i: Intent?): IBinder? = null

    override fun onStartCommand(i: Intent?, flags: Int, id: Int): Int {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("sync", "Sinkron", NotificationManager.IMPORTANCE_LOW))
        startForeground(1, note("Sinkron aktif"))
        if (!running) {
            running = true
            val previous = worker
            worker = thread { previous?.join(); loop() }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        running = false
        Core.stop()
    }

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
                if (!Environment.isExternalStorageManager()) {
                    show("Izin akses file belum diberikan")
                } else {
                    val url = cfg.getString("url", "")!!
                    val pairs = Pairs.all(this)
                    lock.acquire(60 * 60 * 1000L)
                    try {
                        for (remote in pairs.keys().asSequence().toList()) {
                            // bisa saja sudah dimatikan saat putaran berjalan
                            if (!running || !Pairs.all(this).has(remote)) continue
                            val folder = pairs.getString(remote)
                            // catatan sinkron dipisah per server dan folder
                            val state = File(filesDir, "state-${"$url|$remote|$folder".hashCode()}.json")
                            val json = JSONObject()
                                .put("url", url).put("user", cfg.getString("user", ""))
                                .put("token", cfg.getString("pass", "")).put("folder", folder)
                                .put("remote", remote).put("state", state.path)
                            val result = Core.sync(json.toString())
                            if (running) show("$remote: $result")
                        }
                    } finally {
                        lock.release()
                    }
                }
            }
            Thread.sleep(15000)
        }
    }
}
