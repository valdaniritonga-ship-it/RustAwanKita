package id.awankita.sync

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.InputType
import android.widget.*
import androidx.work.*
import java.util.concurrent.TimeUnit

class MainActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("cfg", MODE_PRIVATE) }
    private lateinit var status: TextView

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(40, 80, 40, 40)
            fitsSystemWindows = true
        }
        fun field(key: String, hint: String, def: String, secret: Boolean = false) = EditText(this).apply {
            this.hint = hint
            setText(prefs.getString(key, def))
            inputType = InputType.TYPE_CLASS_TEXT or
                if (secret) InputType.TYPE_TEXT_VARIATION_PASSWORD else InputType.TYPE_TEXT_VARIATION_URI
            box.addView(this)
        }
        fun button(label: String, action: () -> Unit) =
            box.addView(Button(this).apply { text = label; setOnClickListener { action() } })

        val url = field("url", "Alamat server", "http://172.16.144.60:10090")
        val user = field("user", "User", "admin")
        val pass = field("pass", "Password", "", true)
        val remote = field("remote", "Folder tujuan di server", "HDD/Dani-Foto")

        fun store() = prefs.edit()
            .putString("url", url.text.toString().trim().trimEnd('/'))
            .putString("user", user.text.toString().trim())
            .putString("pass", pass.text.toString())
            .putString("remote", remote.text.toString().trim().trim('/'))
            .apply()

        button("1. Pilih folder di HP") {
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 1)
        }
        button("2. Aktifkan sinkron (WiFi)") {
            store()
            if (prefs.getString("tree", null) == null) {
                status.text = "Pilih folder dulu"
            } else {
                schedule()
                status.text = "Aktif. Berjalan sekitar tiap 15 menit saat WiFi nyala."
            }
        }
        button("Lihat hasil terakhir") { status.text = prefs.getString("last", "Belum ada sinkron") }
        button("Buka AwanKita") {
            store()
            startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(prefs.getString("url", ""))))
        }
        status = TextView(this).apply { text = prefs.getString("last", "") }
        box.addView(status)
        setContentView(ScrollView(this).apply { addView(box) })
    }

    private fun schedule() {
        val wifi = Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build()
        val work = WorkManager.getInstance(this)
        work.enqueueUniquePeriodicWork(
            "berkala", ExistingPeriodicWorkPolicy.UPDATE,
            PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES).setConstraints(wifi).build()
        )
        work.enqueueUniqueWork(
            "sekarang", ExistingWorkPolicy.KEEP,
            OneTimeWorkRequestBuilder<SyncWorker>().setConstraints(wifi).build()
        )
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        val tree = data?.data ?: return
        if (request != 1 || result != RESULT_OK) return
        contentResolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        prefs.edit().putString("tree", tree.toString()).apply()
        status.text = "Folder dipilih"
    }
}
