// What the phone shows and what was done here. The PC is the one place where
// boards, the day log and notes are written; it sends them as `state`. What's
// done on the phone is kept as a numbered list of small steps ("add this
// card", "tick that item"), shown at once by laying them over the state, and
// sent to the PC as `edit` until a state says they were taken in.
//
// Cards and notes made here have ids below zero until the PC gives them
// theirs; the state's `ids` says which became which.
package io.oxitask.core

import org.json.JSONArray
import org.json.JSONObject
import java.io.File

fun JSONArray.objects(): List<JSONObject> = (0 until length()).map { getJSONObject(it) }

class Doc(private val dir: File) {
    private val stateFile = File(dir, "state.json")
    private val metaFile = File(dir, "pending.json")
    private var state: JSONObject? = null
    private val ops = ArrayList<JSONObject>()
    private var stateRev = 0L
    private var seq = 0L
    /** The number of the newest step the relay has. */
    private var sent = 0L

    init {
        state = runCatching { JSONObject(stateFile.readText()) }.getOrNull()
        runCatching { JSONObject(metaFile.readText()) }.getOrNull()?.let { m ->
            stateRev = m.optLong("rev")
            seq = m.optLong("seq")
            sent = m.optLong("sent")
            m.optJSONArray("ops")?.objects()?.let(ops::addAll)
        }
    }

    val has: Boolean get() = synchronized(this) { state != null }
    val waiting: Int get() = synchronized(this) { ops.size }

    private fun write(f: File, text: String) {
        val tmp = File(dir, f.name + ".new")
        tmp.writeText(text)
        if (!tmp.renameTo(f)) throw SyncError("This phone's storage refused the file")
    }

    private fun saveMeta() = write(metaFile, JSONObject().put("rev", stateRev).put("seq", seq).put("sent", sent).put("ops", JSONArray(ops)).toString())

    /** The PC's boards, log and notes with what was done here since laid over them. */
    fun view(): JSONObject? = synchronized(this) {
        val v = JSONObject((state ?: return null).toString())
        ops.forEach { Steps.apply(v, it) }
        v
    }

    /** Something done here. Its number; a card or note made by it has minus that as its id for now. */
    fun did(op: JSONObject): Long = synchronized(this) {
        op.put("n", ++seq)
        if (op.has("tmp")) op.put("tmp", -seq)
        ops.add(op)
        saveMeta()
        seq
    }

    fun wipe() = synchronized(this) {
        stateFile.delete(); metaFile.delete()
        state = null; ops.clear(); stateRev = 0; seq = 0; sent = 0
    }

    /** One round with the relay; true when what's shown changed. */
    fun sync(p: Pairing): Boolean {
        var changed = false
        val got = p.get("state", synchronized(this) { stateRev })
        if (got != null) synchronized(this) {
            val s = runCatching { JSONObject(String(got.second)) }.getOrNull()?.takeIf { it.optJSONObject("boards") != null } ?: throw SyncError("The PC's copy isn't as expected")
            val applied = s.optLong("applied")
            ops.removeAll { it.optLong("n") <= applied }
            // What the PC gave an id to is called that from now on.
            val ids = s.optJSONObject("ids") ?: JSONObject()
            for (op in ops) for (k in listOf("card", "list", "note")) {
                val v = op.optLong(k)
                if (v < 0 && ids.has(v.toString())) op.put(k, ids.getLong(v.toString()))
            }
            // A phone paired again starts above what the PC has already taken.
            seq = maxOf(seq, applied)
            write(stateFile, s.toString())
            state = s
            stateRev = got.first
            saveMeta()
            changed = true
        }
        val (list, last) = synchronized(this) { if (ops.isNotEmpty() && ops.last().optLong("n") > sent) JSONArray(ops.map { JSONObject(it.toString()) }) to ops.last().optLong("n") else null to 0L }
        if (list != null) {
            p.put("edit", JSONObject().put("ops", list).toString().toByteArray())
            synchronized(this) {
                sent = last
                saveMeta()
            }
        }
        return changed
    }
}

/** The same steps the PC takes in (its phone.rs), on the phone's own picture of things. */
object Steps {
    fun lists(v: JSONObject): List<JSONObject> = v.getJSONObject("boards").getJSONArray("boards").objects().flatMap { it.optJSONArray("lists")?.objects().orEmpty() }

    fun card(v: JSONObject, id: Long): JSONObject? = lists(v).firstNotNullOfOrNull { l -> l.optJSONArray("cards")?.objects()?.firstOrNull { it.optLong("id") == id } }

    fun note(v: JSONObject, id: Long): JSONObject? = v.optJSONObject("notes")?.optJSONArray("notes")?.objects()?.firstOrNull { it.optLong("id") == id }

    private fun checks(c: JSONObject) = c.optJSONArray("checklist") ?: JSONArray().also { c.put("checklist", it) }

    private fun checkAt(c: JSONObject, op: JSONObject): Int? {
        val all = checks(c).objects()
        val at = op.optInt("at", -1)
        return if (all.getOrNull(at)?.optString("text") == op.optString("text")) at else all.indexOfFirst { it.optString("text") == op.optString("text") }.takeIf { it >= 0 }
    }

    fun apply(v: JSONObject, op: JSONObject) {
        val text = { k: String -> op.optString(k).trim().takeIf { it.isNotEmpty() } }
        when (op.optString("op")) {
            "card.add" -> {
                val l = lists(v).firstOrNull { it.optLong("id") == op.optLong("list") } ?: return
                val cards = l.optJSONArray("cards") ?: JSONArray().also { l.put("cards", it) }
                cards.put(JSONObject().put("id", op.optLong("tmp")).put("title", text("title") ?: return).put("desc", "").put("labels", JSONArray()).put("checklist", JSONArray()).put("archived", false))
            }
            "card.set" -> {
                val c = card(v, op.optLong("card")) ?: return
                text("title")?.let { c.put("title", it) }
                op.optJSONObject("desc")?.let { c.put("desc", it.optString("now")) }
                if (op.has("due")) c.put("due", op.get("due"))
            }
            "card.move" -> {
                val id = op.optLong("card")
                val to = lists(v).firstOrNull { it.optLong("id") == op.optLong("list") } ?: return
                for (l in lists(v)) {
                    val cards = l.optJSONArray("cards") ?: continue
                    val at = cards.objects().indexOfFirst { it.optLong("id") == id }
                    if (at < 0) continue
                    val c = cards.getJSONObject(at)
                    cards.remove(at)
                    (to.optJSONArray("cards") ?: JSONArray().also { to.put("cards", it) }).put(c)
                    return
                }
            }
            "card.archive" -> card(v, op.optLong("card"))?.put("archived", op.optBoolean("on", true))
            "check.add" -> checks(card(v, op.optLong("card")) ?: return).put(JSONObject().put("text", text("text") ?: return).put("done", false))
            "check.set" -> {
                val c = card(v, op.optLong("card")) ?: return
                checks(c).getJSONObject(checkAt(c, op) ?: return).put("done", op.optBoolean("done"))
            }
            "check.del" -> {
                val c = card(v, op.optLong("card")) ?: return
                checks(c).remove(checkAt(c, op) ?: return)
            }
            "log.add" -> {
                val log = v.optJSONObject("log") ?: JSONObject().also { v.put("log", it) }
                val days = log.optJSONObject("days") ?: JSONObject().also { log.put("days", it) }
                val blocks = days.optJSONArray(op.optString("day")) ?: JSONArray().also { days.put(op.optString("day"), it) }
                val card = op.optLong("card").takeIf { op.has("card") && card(v, it) != null }
                val all = blocks.objects()
                // A card's lines join its block of the day; loose ones the last block if it's loose.
                val block = (if (card != null) all.firstOrNull { !it.isNull("card") && it.optLong("card") == card } else all.lastOrNull()?.takeIf { it.isNull("card") })
                    ?: JSONObject().put("card", card ?: JSONObject.NULL).put("title", "").put("lines", JSONArray()).also { blocks.put(it) }
                block.getJSONArray("lines").put(JSONObject().put("id", -op.optLong("n")).put("depth", 0).put("text", text("text") ?: return))
            }
            "note.add" -> {
                val notes = v.optJSONObject("notes") ?: JSONObject().also { v.put("notes", it) }
                val all = notes.optJSONArray("notes")?.objects().orEmpty()
                val n = JSONObject().put("id", op.optLong("tmp")).put("title", text("title") ?: "Note").put("text", op.optString("text")).put("created", op.optString("at"))
                // Newest first.
                notes.put("notes", JSONArray(listOf(n) + all))
            }
            "note.set" -> {
                val n = note(v, op.optLong("note")) ?: return
                text("title")?.let { n.put("title", it) }
                op.optJSONObject("text")?.let { n.put("text", it.optString("now")) }
            }
        }
    }
}
