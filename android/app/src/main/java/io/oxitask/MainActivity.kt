package io.oxitask

import android.Manifest
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import io.oxitask.core.objects
import kotlinx.coroutines.delay
import org.json.JSONObject
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneOffset

class MainActivity : ComponentActivity() {
    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        enableEdgeToEdge()
        Hub.init(this)
        setContent {
            OxiTheme {
                Surface(Modifier.fillMaxSize(), color = MaterialTheme.colorScheme.background) {
                    Box(Modifier.fillMaxSize().safeDrawingPadding()) { App() }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        Hub.sync()
    }
}

/** The Oxi apps' dark colours (Catppuccin Mocha) as Material roles. */
@Composable
fun OxiTheme(content: @Composable () -> Unit) {
    val base = Color(0xff1e1e2e)
    val text = Color(0xffcdd6f4)
    val accent = Color(0xffcba6f7)
    val mantle = Color(0xff181825)
    val s0 = Color(0xff313244)
    val scheme = darkColorScheme().copy(
        primary = accent, onPrimary = base, primaryContainer = s0, onPrimaryContainer = text,
        secondary = accent, onSecondary = base, secondaryContainer = s0, onSecondaryContainer = text,
        tertiary = Color(0xffa6e3a1), onTertiary = base,
        background = base, onBackground = text,
        surface = base, onSurface = text, surfaceVariant = s0, onSurfaceVariant = Color(0xffa6adc8),
        surfaceContainerLowest = base, surfaceContainerLow = mantle, surfaceContainer = Color(0xff11111b), surfaceContainerHigh = mantle, surfaceContainerHighest = mantle,
        outline = Color(0xff7f849c), outlineVariant = Color(0xff45475a),
        error = Color(0xfff38ba8), onError = base,
    )
    MaterialTheme(colorScheme = scheme, content = content)
}

/** Label colours in the PC's order: green, yellow, orange, red, purple, blue, teal, pink. */
private val LABELS = listOf(0xffa6e3a1, 0xfff9e2af, 0xfffab387, 0xfff38ba8, 0xffcba6f7, 0xff89b4fa, 0xff94e2d5, 0xfff5c2e7).map { Color(it) }
/** Pen colours in the PC's order: text, red, blue, green, yellow, mauve. */
private val INK = listOf(0xffcdd6f4, 0xfff38ba8, 0xff89b4fa, 0xffa6e3a1, 0xfff9e2af, 0xffcba6f7).map { Color(it) }

@Composable
private fun Small(t: String, error: Boolean = false) = Text(t, style = MaterialTheme.typography.bodySmall, color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)

@Composable
private fun Page(content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).imePadding().padding(horizontal = 20.dp, vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp), content = content)
}

@Composable
private fun Tile(onClick: (() -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    Card((if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier).fillMaxWidth(), shape = RoundedCornerShape(16.dp), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp), content = content)
    }
}

/** A line to type and a button that takes it. */
@Composable
private fun AddLine(hint: String, button: String = "Add", add: (String) -> Unit) {
    var text by rememberSaveable { mutableStateOf("") }
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        OutlinedTextField(text, { text = it }, Modifier.weight(1f), singleLine = true, placeholder = { Text(hint) })
        FilledTonalButton(onClick = { add(text.trim()); text = "" }, enabled = text.isNotBlank()) { Text(button) }
    }
}

@Composable
fun App() {
    // While it's on screen, the PC's changes arrive without asking.
    LaunchedEffect(Unit) {
        while (true) {
            delay(15_000)
            Hub.sync()
        }
    }
    val v = Hub.view
    when {
        !Hub.paired -> Pairing()
        v == null -> Page {
            Text("Waiting for your boards", style = MaterialTheme.typography.headlineSmall)
            Text("Open Oxitask on the PC; the boards arrive here a few seconds later.")
            if (Hub.trouble.isNotEmpty()) Small(Hub.trouble, error = true)
            Button(onClick = { Hub.sync() }, enabled = !Hub.syncing) { Text(if (Hub.syncing) "Looking…" else "Look again") }
            TextButton(onClick = { Hub.forget() }) { Text("Pair again") }
        }
        else -> Tabs(v)
    }
}

@Composable
private fun Pairing() {
    var scanning by remember { mutableStateOf(false) }
    var note by remember { mutableStateOf("") }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok -> if (ok) scanning = true else note = "Without the camera the code can't be read. Allow it in Android's settings for Oxitask" }
    Page {
        Text("Oxitask", style = MaterialTheme.typography.headlineMedium, fontWeight = FontWeight.SemiBold)
        Text("Your boards, day log and notes from the PC. In Oxitask on the PC, open Settings, find Phone, and show the pairing code.")
        Button(onClick = { ask.launch(Manifest.permission.CAMERA) }, Modifier.fillMaxWidth()) { Text("Scan the code") }
        if (note.isNotEmpty()) Small(note, error = true)
    }
    if (scanning) Scanner(found = { scanning = false; note = if (Hub.pair(it)) "" else "That isn't Oxitask's pairing code" }, close = { scanning = false })
}

@Composable
private fun Tabs(v: JSONObject) {
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var card by rememberSaveable { mutableStateOf<Long?>(null) }
    var note by rememberSaveable { mutableStateOf<Long?>(null) }
    var menu by remember { mutableStateOf(false) }
    var unpair by remember { mutableStateOf(false) }
    card?.let { id ->
        BackHandler { card = null }
        val c = Hub.card(id)
        if (c == null) card = null else return CardPage(v, c, today(v)) { card = null }
    }
    note?.let { id ->
        BackHandler { note = null }
        val n = Hub.note(id)
        if (n == null) note = null else return NotePage(n) { note = null }
    }
    Column(Modifier.fillMaxSize().imePadding()) {
        Row(Modifier.padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            for ((i, name) in listOf("Board", "Day log", "Notes").withIndex()) {
                TextButton(onClick = { tab = i }) { Text(name, fontWeight = if (tab == i) FontWeight.Bold else FontWeight.Normal, color = if (tab == i) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            Spacer(Modifier.weight(1f))
            Box {
                TextButton(onClick = { menu = true }) { Text("More") }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem({ Text("Sync now") }, { menu = false; Hub.sync() })
                    DropdownMenuItem({ Text("Unpair this phone") }, { menu = false; unpair = true })
                }
            }
        }
        Box(Modifier.padding(horizontal = 12.dp)) {
            when {
                Hub.trouble.isNotEmpty() -> Small(Hub.trouble, error = true)
                Hub.waiting > 0 -> Small("${Hub.waiting} change${if (Hub.waiting == 1) "" else "s"} made here wait for Oxitask on the PC to be open")
            }
        }
        Box(Modifier.weight(1f).padding(12.dp)) {
            when (tab) {
                0 -> BoardTab(v) { card = it }
                1 -> LogTab(v)
                else -> NotesTab(v) { note = it }
            }
        }
    }
    if (unpair) AlertDialog(
        onDismissRequest = { unpair = false },
        title = { Text("Unpair this phone?") },
        text = { Text("The boards' copy here is removed. Changes the PC hasn't taken in yet are lost; everything on the PC stays as it is.") },
        confirmButton = { Button(onClick = { unpair = false; Hub.forget() }) { Text("Unpair") } },
        dismissButton = { TextButton(onClick = { unpair = false }) { Text("Cancel") } },
    )
}

/** The day work counts for: before the hour set on the PC it's still yesterday. */
private fun today(v: JSONObject): LocalDate = LocalDateTime.now().minusHours(v.optJSONObject("settings")?.optLong("day_start_hour", 4) ?: 4).toLocalDate()

// ---------------------------------------------------------------- board

@Composable
private fun Chips(names: List<String>, at: Int, pick: (Int) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for ((i, n) in names.withIndex()) FilterChip(at == i, { pick(i) }, { Text(n) })
    }
}

@Composable
private fun BoardTab(v: JSONObject, open: (Long) -> Unit) {
    val boards = v.getJSONObject("boards").getJSONArray("boards").objects()
    if (boards.isEmpty()) return Small("No boards yet")
    var b by rememberSaveable { mutableIntStateOf(boards.indexOfFirst { it.optLong("id") == v.optJSONObject("settings")?.optLong("board") }.coerceAtLeast(0)) }
    var l by rememberSaveable { mutableIntStateOf(0) }
    val board = boards[b.coerceIn(boards.indices)]
    val lists = board.optJSONArray("lists")?.objects().orEmpty()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (boards.size > 1) Chips(boards.map { it.optString("name") }, b) { b = it; l = 0 }
        if (lists.isEmpty()) return@Column Small("This board has no lists yet; add them on the PC")
        val list = lists[l.coerceIn(lists.indices)]
        val cards = list.optJSONArray("cards")?.objects().orEmpty().filter { !it.optBoolean("archived") }
        Chips(lists.map { x -> "${x.optString("name")} ${x.optJSONArray("cards")?.objects().orEmpty().count { !it.optBoolean("archived") }}" }, l) { l = it }
        LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(cards, key = { it.optLong("id") }) { c -> CardRow(board, c) { open(c.optLong("id")) } }
            if (cards.isEmpty()) item { Small("Nothing in ${list.optString("name")}") }
        }
        AddLine("A new card in ${list.optString("name")}") { Hub.did("card.add", "tmp" to 0, "list" to list.optLong("id"), "title" to it) }
    }
}

@Composable
private fun CardRow(board: JSONObject, c: JSONObject, open: () -> Unit) {
    Tile(open) {
        val mine = c.optJSONArray("labels")?.let { a -> (0 until a.length()).map { a.optLong(it) } }.orEmpty()
        val labels = board.optJSONArray("labels")?.objects().orEmpty().filter { it.optLong("id") in mine }
        if (labels.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            for (x in labels) Box(Modifier.size(28.dp, 6.dp).background(LABELS[x.optInt("color") % LABELS.size], CircleShape))
        }
        Text(c.optString("title"), fontWeight = FontWeight.Medium)
        val checks = c.optJSONArray("checklist")?.objects().orEmpty()
        val bits = listOfNotNull(c.optString("due").takeIf { !c.isNull("due") && it.isNotEmpty() }?.let { "Due $it" }, checks.takeIf { it.isNotEmpty() }?.let { k -> "${k.count { it.optBoolean("done") }}/${k.size} done" })
        if (bits.isNotEmpty()) Small(bits.joinToString("  ·  "))
    }
}

/** A text that's saved with a button once it differs from what's stored. */
@Composable
private fun Editable(label: String, stored: String, lines: Int = 1, save: (String) -> Unit) {
    var text by remember(stored) { mutableStateOf(stored) }
    OutlinedTextField(text, { text = it }, Modifier.fillMaxWidth(), label = { Text(label) }, singleLine = lines == 1, minLines = lines)
    if (text != stored) Row {
        Button(onClick = { save(text) }, enabled = lines > 1 || text.isNotBlank()) { Text("Save") }
        TextButton(onClick = { text = stored }) { Text("Undo") }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CardPage(v: JSONObject, c: JSONObject, day: LocalDate, close: () -> Unit) {
    val id = c.optLong("id")
    var picking by remember { mutableStateOf(false) }
    Page {
        TextButton(onClick = close) { Text("‹ Back") }
        Editable("Title", c.optString("title")) { Hub.did("card.set", "card" to id, "title" to it) }
        Editable("Description", c.optString("desc"), lines = 3) { Hub.did("card.set", "card" to id, "desc" to JSONObject().put("was", c.optString("desc")).put("now", it)) }

        val due = c.optString("due").takeIf { !c.isNull("due") && it.isNotEmpty() }
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(if (due != null) "Due $due" else "No due date", Modifier.weight(1f))
            TextButton(onClick = { picking = true }) { Text(if (due != null) "Change" else "Set") }
            if (due != null) TextButton(onClick = { Hub.did("card.set", "card" to id, "due" to null) }) { Text("Clear") }
        }

        Text("Checklist", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        for ((i, k) in c.optJSONArray("checklist")?.objects().orEmpty().withIndex()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Checkbox(k.optBoolean("done"), { Hub.did("check.set", "card" to id, "at" to i, "text" to k.optString("text"), "done" to it) })
                Text(k.optString("text"), Modifier.weight(1f), textDecoration = if (k.optBoolean("done")) TextDecoration.LineThrough else null)
                TextButton(onClick = { Hub.did("check.del", "card" to id, "at" to i, "text" to k.optString("text")) }) { Text("✕") }
            }
        }
        AddLine("Something to tick off") { Hub.did("check.add", "card" to id, "text" to it) }

        Text("Day log", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        AddLine("What was done on it today", "Log") { Hub.did("log.add", "day" to day.toString(), "card" to id, "text" to it) }

        Text("Move to", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        val board = v.getJSONObject("boards").getJSONArray("boards").objects().firstOrNull { b -> b.optJSONArray("lists")?.objects().orEmpty().any { l -> l.optJSONArray("cards")?.objects().orEmpty().any { it.optLong("id") == id } } }
        val lists = board?.optJSONArray("lists")?.objects().orEmpty()
        Chips(lists.map { it.optString("name") }, lists.indexOfFirst { l -> l.optJSONArray("cards")?.objects().orEmpty().any { it.optLong("id") == id } }) { Hub.did("card.move", "card" to id, "list" to lists[it].optLong("id")) }

        OutlinedButton(onClick = { Hub.did("card.archive", "card" to id, "on" to true); close() }) { Text("Archive this card") }
    }
    if (picking) {
        val state = rememberDatePickerState(initialSelectedDateMillis = runCatching { LocalDate.parse(c.optString("due")) }.getOrDefault(LocalDate.now()).atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli())
        DatePickerDialog(
            onDismissRequest = { picking = false },
            confirmButton = { TextButton(onClick = { picking = false; state.selectedDateMillis?.let { Hub.did("card.set", "card" to id, "due" to Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate().toString()) } }) { Text("Set") } },
            dismissButton = { TextButton(onClick = { picking = false }) { Text("Cancel") } },
        ) { DatePicker(state) }
    }
}

// ---------------------------------------------------------------- day log

@Composable
private fun LogTab(v: JSONObject) {
    val now = today(v)
    var back by rememberSaveable { mutableLongStateOf(0) }
    val day = now.minusDays(back)
    val blocks = v.optJSONObject("log")?.optJSONObject("days")?.optJSONArray(day.toString())?.objects().orEmpty()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = { back++ }) { Text("‹") }
            Text(if (back == 0L) "Today, $day" else day.toString(), Modifier.weight(1f), fontWeight = FontWeight.Medium)
            TextButton(onClick = { back-- }, enabled = back > 0) { Text("›") }
        }
        LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(blocks) { b ->
                Tile {
                    // The card's name as it is now, or as it was when logged.
                    val title = (if (b.isNull("card")) null else Hub.card(b.optLong("card"))?.optString("title")) ?: b.optString("title")
                    if (title.isNotEmpty()) Text(title, fontWeight = FontWeight.Medium, color = MaterialTheme.colorScheme.primary)
                    for (line in b.optJSONArray("lines")?.objects().orEmpty()) Text("•  " + line.optString("text"), Modifier.padding(start = (16 * line.optInt("depth")).dp))
                }
            }
            if (blocks.isEmpty()) item { Small("Nothing logged on this day") }
        }
        val snippets = v.optJSONObject("settings")?.optJSONArray("snippets")?.let { a -> (0 until a.length()).map { a.optString(it) } }.orEmpty().filter { it.isNotBlank() }
        if (snippets.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (s in snippets) AssistChip({ Hub.did("log.add", "day" to day.toString(), "text" to s) }, { Text(s) })
        }
        AddLine("A line for ${if (back == 0L) "today" else day.toString()}", "Log") { Hub.did("log.add", "day" to day.toString(), "text" to it) }
    }
}

// ---------------------------------------------------------------- notes

@Composable
private fun NotesTab(v: JSONObject, open: (Long) -> Unit) {
    val notes = v.optJSONObject("notes")?.optJSONArray("notes")?.objects().orEmpty()
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        LazyColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(notes, key = { it.optLong("id") }) { n ->
                Tile({ open(n.optLong("id")) }) {
                    Text(n.optString("title").ifEmpty { "(no title)" }, fontWeight = FontWeight.Medium)
                    val first = n.optString("text").lineSequence().firstOrNull { it.isNotBlank() }.orEmpty().take(80)
                    Small(listOf(n.optString("created").take(10), first).filter { it.isNotEmpty() }.joinToString("  ·  "))
                }
            }
            if (notes.isEmpty()) item { Small("No notes yet") }
        }
        AddLine("A new note's title", "New") { open(-Hub.did("note.add", "tmp" to 0, "title" to it, "text" to "", "at" to LocalDateTime.now().withNano(0).toString())) }
    }
}

@Composable
private fun NotePage(n: JSONObject, close: () -> Unit) {
    val id = n.optLong("id")
    Page {
        TextButton(onClick = close) { Text("‹ Back") }
        Editable("Title", n.optString("title")) { Hub.did("note.set", "note" to id, "title" to it) }
        Editable("Text", n.optString("text"), lines = 8) { Hub.did("note.set", "note" to id, "text" to JSONObject().put("was", n.optString("text")).put("now", it)) }
        // What was drawn on the PC, to look at.
        val ink = n.optJSONArray("ink")?.objects().orEmpty().map { s -> Triple(s.optInt("color"), s.optDouble("width", 2.0).toFloat(), s.optJSONArray("points")?.let { p -> (0 until p.length()).map { p.getJSONArray(it) }.map { Offset(it.optDouble(0).toFloat(), it.optDouble(1).toFloat()) } }.orEmpty()) }
        if (ink.any { it.third.isNotEmpty() }) {
            val wide = maxOf(600f, ink.maxOf { s -> s.third.maxOfOrNull { it.x } ?: 0f } + 20f)
            val high = n.optDouble("height", 360.0).toFloat()
            Canvas(Modifier.fillMaxWidth().aspectRatio(wide / high).background(MaterialTheme.colorScheme.surfaceContainerLow, RoundedCornerShape(12.dp))) {
                val k = size.width / wide
                for ((color, width, points) in ink) {
                    if (points.size == 1) drawCircle(INK[color % INK.size], width * k / 2, points[0] * k)
                    for (i in 1 until points.size) drawLine(INK[color % INK.size], points[i - 1] * k, points[i] * k, width * k, StrokeCap.Round)
                }
            }
        }
    }
}
