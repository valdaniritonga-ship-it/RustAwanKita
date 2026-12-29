package id.awankita.sync

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.text.InputType
import android.widget.*

class SyncActivity : Activity() {
    private val prefs by lazy { getSharedPreferences("cfg", MODE_PRIVATE) }
    private lateinit var status: TextView

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(56, 96, 56, 56)
            setBackgroundColor(0xFF121816.toInt())
            fitsSystemWindows = true
        }
        box.addView(TextView(this).apply {
            text = "☁ AwanKita"; textSize = 28f; setTextColor(0xFF2FBF8A.toInt()); setPadding(0, 0, 0, 40)
        })
        fun field(key: String, hint: String, def: String, secret: Boolean = false) = EditText(this).apply {
            this.hint = hint
            setText(prefs.getString(key, def))
            inputType = InputType.TYPE_CLASS_TEXT or
                if (secret) InputType.TYPE_TEXT_VARIATION_PASSWORD else InputType.TYPE_TEXT_VARIATION_URI
            box.addView(TextView(this@SyncActivity).apply { text = hint; setPadding(0, 24, 0, 0) })
            box.addView(this)
        }
        fun button(label: String, action: () -> Unit) =
            box.addView(Button(this).apply {
                text = label
                isAllCaps = false
                background = android.graphics.drawable.GradientDrawable().apply { setColor(0xFF0B6E4F.toInt()); cornerRadius = 60f }
                setTextColor(-1)
                setOnClickListener { action() }
            }, LinearLayout.LayoutParams(-1, -2).apply { topMargin = 24 })

        val remote = field("remote", "Folder tujuan di server", "HDD/Dani-Foto")

        fun store() = prefs.edit().putString("remote", remote.text.toString().trim().trim('/')).apply()

        button("Ganti server / akun") { startActivity(Intent(this, LoginActivity::class.java)) }
        button("1. Pilih folder di HP") {
            startActivityForResult(Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), 1)
        }
        button("2. Aktifkan sinkron (WiFi)") {
            store()
            if (!android.os.Environment.isExternalStorageManager()) {
                startActivity(Intent(android.provider.Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName")))
                status.text = "Izinkan akses semua file, lalu tekan Aktifkan lagi"
            } else if (prefs.getString("folder", null) == null) {
                status.text = "Pilih folder dulu"
            } else {
                if (android.os.Build.VERSION.SDK_INT >= 33) requestPermissions(arrayOf("android.permission.POST_NOTIFICATIONS"), 2)
                prefs.edit().putBoolean("on", true).apply()
                startForegroundService(Intent(this, SyncService::class.java))
                status.text = "Aktif. Dua arah, cek tiap 15 detik saat WiFi nyala."
            }
        }
        button("Matikan sinkron") {
            prefs.edit().putBoolean("on", false).apply()
            stopService(Intent(this, SyncService::class.java))
            status.text = "Dimatikan"
        }
        button("Lihat hasil terakhir") { status.text = prefs.getString("last", "Belum ada sinkron") }
        button("Simpan & buka file") {
            store()
            finish()
        }
        status = TextView(this).apply { text = prefs.getString("last", "") }
        box.addView(status)
        setContentView(ScrollView(this).apply { addView(box) })
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(request: Int, result: Int, data: Intent?) {
        val tree = data?.data ?: return
        if (request != 1 || result != RESULT_OK) return
        // "primary:Dani-Foto" menjadi path file biasa agar bisa dibaca Rust
        val id = android.provider.DocumentsContract.getTreeDocumentId(tree)
        val volume = id.substringBefore(':')
        val base = if (volume == "primary") "/storage/emulated/0" else "/storage/$volume"
        val sub = id.substringAfter(':', "")
        if (tree.authority != "com.android.externalstorage.documents" || sub.isEmpty()) {
            status.text = "Pilih sebuah folder di penyimpanan HP atau kartu SD"
            return
        }
        prefs.edit().putString("folder", "$base/$sub").apply()
        status.text = "Folder dipilih: $sub"
    }
}
