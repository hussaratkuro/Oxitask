// What the screens show and do: the PC's boards, log and notes as last
// received, with what was done here laid over them (core/Doc.kt).
package io.oxitask

import android.content.Context
import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.edit
import io.oxitask.core.Doc
import io.oxitask.core.Pairing
import io.oxitask.core.Steps
import org.json.JSONObject
import kotlin.concurrent.thread

object Hub {
    var view by mutableStateOf<JSONObject?>(null)
        private set
    var paired by mutableStateOf(false)
        private set
    var syncing by mutableStateOf(false)
        private set
    /** Why the last round with the relay failed; how many steps the PC hasn't taken in. */
    var trouble by mutableStateOf("")
        private set
    var waiting by mutableIntStateOf(0)
        private set

    private var prefs: android.content.SharedPreferences? = null
    private lateinit var doc: Doc
    private var pairing: Pairing? = null
    private val main = Handler(Looper.getMainLooper())

    fun init(c: Context) {
        if (prefs != null) return
        prefs = c.applicationContext.getSharedPreferences("sync", Context.MODE_PRIVATE)
        doc = Doc(c.applicationContext.filesDir)
        pairing = prefs!!.getString("pairing", null)?.let { Pairing.parse(it, "oxitask") }
        refresh()
    }

    private fun refresh() {
        paired = pairing != null
        view = doc.view()
        waiting = doc.waiting
    }

    /** The code scanned from Oxitask on the PC; false if it isn't one. */
    fun pair(code: String): Boolean {
        val p = Pairing.parse(code.trim(), "oxitask") ?: return false
        forget()
        prefs!!.edit { putString("pairing", p.uri()) }
        pairing = p
        refresh()
        sync()
        return true
    }

    fun forget() {
        doc.wipe()
        prefs!!.edit { clear() }
        pairing = null
        trouble = ""
        refresh()
    }

    /** One round with the relay, in the background. */
    fun sync() {
        val p = pairing ?: return
        if (syncing) return
        syncing = true
        thread {
            val r = runCatching { doc.sync(p) }
            main.post {
                syncing = false
                trouble = r.exceptionOrNull()?.let { it.message ?: it.toString() }.orEmpty()
                refresh()
            }
        }
    }

    /** Something done here: shown at once, sent when the relay can be reached. */
    fun did(op: String, vararg with: Pair<String, Any?>): Long {
        val o = JSONObject().put("op", op)
        for ((k, v) in with) o.put(k, v ?: JSONObject.NULL)
        val n = doc.did(o)
        refresh()
        sync()
        return n
    }

    /** A card or note made here is known by the PC's id once it has one. */
    private fun real(id: Long): Long = if (id < 0) view?.optJSONObject("ids")?.optLong(id.toString(), id) ?: id else id

    fun card(id: Long): JSONObject? = view?.let { Steps.card(it, real(id)) }
    fun note(id: Long): JSONObject? = view?.let { Steps.note(it, real(id)) }
}
