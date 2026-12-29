package id.awankita.sync

import android.app.Activity
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.util.Base64
import android.view.View
import android.widget.*
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/** Langkah 1: alamat server. Langkah 2: login, lalu hanya token yang disimpan. */
class LoginActivity : Activity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val prefs = getSharedPreferences("cfg", MODE_PRIVATE)
        val box = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(64, 200, 64, 64)
            setBackgroundColor(0xFF0A679E.toInt())
        }
        fun label(value: String, size: Float) = TextView(this).apply {
            text = value; textSize = size; setTextColor(-1); setPadding(0, 16, 0, 24)
            box.addView(this)
        }
        fun input(value: String, type: Int) = EditText(this).apply {
            setText(value); inputType = type; setTextColor(-1); setHintTextColor(0xAAFFFFFF.toInt())
            box.addView(this)
        }
        label("\u2601 AwanKita", 34f)
        val info = label("Masukkan alamat server", 16f)
        val url = input(prefs.getString("url", "")!!, InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI)
        url.hint = "http://192.168.1.10:10090"
        val user = input("admin", InputType.TYPE_CLASS_TEXT)
        val pass = input("", InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD)
        pass.hint = "Password"
        user.visibility = View.GONE
        pass.visibility = View.GONE
        val next = Button(this).apply { text = "Lanjut" }
        box.addView(next)
        var server = ""
        next.setOnClickListener {
            next.isEnabled = false
            val step2 = user.visibility == View.VISIBLE
            if (!step2) server = url.text.toString().trim().trimEnd('/').removeSuffix("/dav")
            if (!server.startsWith("http")) server = "http://$server"
            val name = user.text.toString().trim()
            val secret = pass.text.toString().trim()
            thread {
                try {
                    val conn = URL(server + if (step2) "/api/login" else "/").openConnection() as HttpURLConnection
                    conn.connectTimeout = 10000
                    conn.readTimeout = 10000
                    if (step2) {
                        val login = Base64.encodeToString("$name:$secret".toByteArray(), Base64.NO_WRAP)
                        conn.setRequestProperty("Authorization", "Basic $login")
                        conn.setRequestProperty("x-awankita", "1")
                        conn.setRequestProperty("Content-Type", "application/json")
                        conn.doOutput = true
                        conn.outputStream.use { it.write(JSONObject().put("device", Build.MODEL).toString().toByteArray()) }
                        val code = conn.responseCode
                        if (code != 200) error(if (code == 401) "User atau password salah" else "Login gagal ($code)")
                        val token = conn.inputStream.bufferedReader().use { it.readText() }
                        prefs.edit().putString("url", server).putString("user", name).putString("pass", token).apply()
                        runOnUiThread { finish() }
                    } else {
                        // server AwanKita selalu meminta login
                        if (conn.responseCode != 401) error("Ini bukan server AwanKita")
                        runOnUiThread {
                            url.visibility = View.GONE
                            user.visibility = View.VISIBLE
                            pass.visibility = View.VISIBLE
                            info.text = "Login ke $server"
                            next.text = "Masuk"
                            next.isEnabled = true
                        }
                    }
                } catch (e: Exception) {
                    runOnUiThread { info.text = e.message; next.isEnabled = true }
                }
            }
        }
        setContentView(ScrollView(this).apply { isFillViewport = true; setBackgroundColor(0xFF0A679E.toInt()); addView(box) })
    }
}
