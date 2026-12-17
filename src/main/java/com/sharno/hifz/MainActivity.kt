package com.sharno.hifz

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri

class MainActivity : ComponentActivity() {
    private val reader by viewModels<Reader>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MaterialTheme(
                colorScheme = lightColorScheme(primary = Pine, surface = Paper, onSurface = Ink)
            ) {
                CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
                    Home(reader)
                }
            }
        }
    }

    override fun onStop() {
        reader.stop()
        super.onStop()
    }
}

@Composable
private fun Home(reader: Reader) {
    val (page, selection) = reader.reading
    val current = reader.book.chapters[selection.passage.surah - 1]
    val context = LocalContext.current
    val view = LocalView.current
    var choosing by remember { mutableStateOf(false) }
    var denied by remember { mutableStateOf(false) }
    val permission =
        rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
            if (it) reader.start() else denied = true
        }
    val busy = reader.busy
    DisposableEffect(busy) {
        view.keepScreenOn = busy
        onDispose { view.keepScreenOn = false }
    }
    BackHandler(busy) { reader.stop() }
    Column(
        Modifier.fillMaxSize().background(Paper).safeDrawingPadding().padding(horizontal = 10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 6.dp).height(58.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "Hifz",
                Modifier.width(60.dp),
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Serif,
                color = Pine,
            )
            Row(
                Modifier.weight(1f)
                    .clip(RoundedCornerShape(16.dp))
                    .clickable(!busy) { choosing = true }
                    .height(48.dp),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    current.name,
                    color = Ink,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                Icon(Icons.Default.ArrowDropDown, "Choose surah", tint = Pine)
            }
            IconButton(reader::toggle, Modifier.width(60.dp)) {
                val read = reader.display == Display.Read
                Icon(
                    painterResource(R.drawable.eye),
                    if (read) "Hide words" else "Show words",
                    tint = Pine,
                )
                if (!read)
                    Canvas(Modifier.size(24.dp)) {
                        drawLine(
                            Pine,
                            Offset(2.dp.toPx(), 2.dp.toPx()),
                            Offset(22.dp.toPx(), 22.dp.toPx()),
                            2.dp.toPx(),
                        )
                    }
            }
        }
        Row(
            Modifier.fillMaxWidth().height(46.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton({ reader.open(page.number + 1) }, enabled = !busy && page.number < 604) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowLeft, "Next page")
            }
            val passage = selection.passage
            val range =
                if (passage.fromAyah == passage.toAyah) "Ayah ${passage.fromAyah}"
                else "Ayahs ${passage.fromAyah}–${passage.toAyah}"
            Text(
                "Page ${page.number}   ·   $range",
                Modifier.clickable(!busy) { choosing = true }.padding(8.dp),
                color = Muted,
                fontSize = 14.sp,
            )
            IconButton({ reader.open(page.number - 1) }, enabled = !busy && page.number > 1) {
                Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, "Previous page")
            }
        }
        BoxWithConstraints(Modifier.weight(1f).widthIn(max = 580.dp).fillMaxWidth()) {
            val scroll = key(page.number) { rememberScrollState() }
            // Keep the text legible in landscape and split screen.
            val height = maxOf(maxHeight, maxWidth * if (page.number <= 2) 1f else 1.32f)
            PageView(
                reader,
                Modifier.fillMaxWidth().verticalScroll(scroll).height(height).pointerInput(
                    page.number,
                    busy,
                ) {
                    if (!busy) {
                        var distance = 0f
                        detectHorizontalDragGestures(
                            onDragStart = { distance = 0f },
                            onDragEnd = {
                                if (distance > 60.dp.toPx()) reader.open(page.number + 1)
                                if (distance < -60.dp.toPx()) reader.open(page.number - 1)
                            },
                        ) { _, dx ->
                            distance += dx
                        }
                    }
                },
            )
        }
        Status(reader)
        Row(
            Modifier.fillMaxWidth().padding(bottom = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val hints = reader.progress.next(selection) < selection.words.size
            HintButton(Hint.Word, hints, reader)
            Button(
                onClick = {
                    when {
                        busy -> reader.stop()
                        context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
                            PackageManager.PERMISSION_GRANTED -> reader.start()
                        else -> permission.launch(Manifest.permission.RECORD_AUDIO)
                    }
                },
                enabled = reader.take != Take.Finishing,
                modifier = Modifier.height(56.dp).weight(1.35f),
                colors = ButtonDefaults.buttonColors(containerColor = if (busy) Rust else Pine),
                contentPadding = PaddingValues(horizontal = 6.dp),
            ) {
                if (busy)
                    Box(Modifier.size(14.dp).background(Color.White, RoundedCornerShape(3.dp)))
                else Icon(painterResource(R.drawable.mic), null)
                Spacer(Modifier.width(7.dp))
                Text(if (busy) "Stop" else "Recite", fontSize = 16.sp, color = Color.White)
            }
            HintButton(Hint.Line, hints, reader)
        }
    }
    if (choosing) Choose(reader, current) { choosing = false }
    if (denied)
        AlertDialog(
            onDismissRequest = { denied = false },
            title = { Text("Allow microphone access") },
            text = {
                Text(
                    "Hifz listens on this device while you recite. You can still use hints without the microphone."
                )
            },
            confirmButton = {
                TextButton({
                    denied = false
                    context.startActivity(
                        Intent(
                            Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                            "package:${context.packageName}".toUri(),
                        )
                    )
                }) {
                    Text("Settings")
                }
            },
            dismissButton = { TextButton({ denied = false }) { Text("Close") } },
        )
}

@Composable
private fun RowScope.HintButton(hint: Hint, enabled: Boolean, reader: Reader) {
    FilledTonalButton(
        { reader.hint(hint) },
        Modifier.weight(1f).height(52.dp),
        enabled = enabled,
        contentPadding = PaddingValues(0.dp),
        colors =
            ButtonDefaults.filledTonalButtonColors(
                containerColor = Color(0xFFE3EDE6),
                contentColor = Pine,
            ),
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            Text("Reveal", fontSize = 11.sp, lineHeight = 14.sp)
            Text(hint.name, fontSize = 15.sp, lineHeight = 18.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

@Composable
private fun Status(reader: Reader) {
    val progress = reader.progress
    val mark = progress.marks.values.lastOrNull()
    val message =
        when (val take = reader.take) {
            Take.Ready ->
                if (reader.display == Display.Read) "Tap Recite to hide the words"
                else "Recite from memory or use a hint"
            is Take.Preparing -> "Preparing on-device listener…"
            Take.Finishing -> "Checking recitation…"
            is Take.Failed -> take.message
            is Take.Listening,
            Take.Review ->
                when {
                    mark != null -> {
                        val issue =
                            mark.reason.replace('_', ' ').replaceFirstChar { it.uppercase() }
                        "$issue   ·   Ayah ${mark.word.ayah}, word ${mark.word.word}"
                    }
                    take is Take.Listening ->
                        "Listening   ·   ${progress.heard.size} of ${reader.reading.selection.words.size} words"
                    progress.heard.isEmpty() -> "No words recognized. Try again."
                    else -> "${progress.heard.size} words heard   ·   No mistakes flagged"
                }
        }
    Box(Modifier.height(54.dp), contentAlignment = Alignment.Center) {
        Text(
            message,
            color = if (mark != null || reader.take is Take.Failed) Rust else Muted,
            fontSize = 14.sp,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Choose(reader: Reader, current: Chapter, dismiss: () -> Unit) {
    var query by remember { mutableStateOf("") }
    val list = rememberLazyListState(current.number - 1)
    val term = query.filter(Char::isLetterOrDigit)
    val chapters =
        reader.book.chapters.filter {
            it.name.filter(Char::isLetterOrDigit).contains(term, ignoreCase = true) ||
                it.arabic.filter(Char::isLetter).contains(term) ||
                it.number.toString().startsWith(term)
        }
    LaunchedEffect(query) { if (query.isNotEmpty()) list.scrollToItem(0) }
    ModalBottomSheet(
        onDismissRequest = dismiss,
        containerColor = Paper,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
    ) {
        Column(Modifier.fillMaxWidth().fillMaxHeight(.9f).padding(horizontal = 20.dp)) {
            Text("Open surah", fontFamily = FontFamily.Serif, fontSize = 24.sp, color = Pine)
            OutlinedTextField(
                query,
                { query = it.trimStart() },
                Modifier.fillMaxWidth().padding(vertical = 12.dp),
                singleLine = true,
                placeholder = { Text("Surah name, number or page") },
            )
            LazyColumn(state = list) {
                query
                    .toIntOrNull()
                    ?.takeIf { it in 1..604 }
                    ?.let { page ->
                        item {
                            TextButton({
                                reader.open(page)
                                dismiss()
                            }) {
                                Text("Go to page $page")
                            }
                        }
                    }
                items(chapters, key = { it.number }) { chapter ->
                    Row(
                        Modifier.fillMaxWidth()
                            .clickable {
                                reader.open(chapter.page, chapter.number)
                                dismiss()
                            }
                            .padding(vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(chapter.number.toString(), Modifier.width(40.dp), color = Muted)
                        Column(Modifier.weight(1f)) {
                            Text(
                                chapter.name,
                                color = if (chapter == current) Pine else Ink,
                                fontSize = 17.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text("Page ${chapter.page}", color = Muted, fontSize = 12.sp)
                        }
                        Text(chapter.arabic, fontSize = 22.sp, color = Pine)
                    }
                }
                if (chapters.isEmpty() && query.toIntOrNull() !in 1..604)
                    item { Text("No matching surah or page") }
            }
        }
    }
}
