package com.sharno.hifz

import android.content.Context
import dev.tilawa.SessionPolicy
import dev.tilawa.Tilawa
import dev.tilawa.TilawaOptions
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What a take marks besides wrong, missing and added words. The names match Rust's `Checks`. */
enum class Checks(val pronunciation: SessionPolicy.Pronunciation?) {
    Words(null),
    Letters(
        SessionPolicy.Pronunciation.Only(
            listOf(
                "short_vowel", "long_vowel", "vowel_length", "missing_shadda",
                "consonant_h_ha", "consonant_ain_hamza", "consonant_sad_sin", "consonant_dad_dal",
                "consonant_ta_ta", "consonant_qaf_kaf", "consonant_dhal_zay", "consonant_tha_sin",
                "consonant_zha_dhal", "consonant_kha_ha", "consonant_shin_sin",
            ),
        ),
    ),
    Tajweed(SessionPolicy.Pronunciation.All),
}

fun practicePolicy(checks: Checks) =
    SessionPolicy(pronunciation = checks.pronunciation, confirm = SessionPolicy.Confirm.AfterNextWord)

suspend fun loadEngine(context: Context): Tilawa {
    // Seed the SDK's versioned cache from the checksum-pinned APK. Use a sibling
    // temporary file so killing the app during the first launch is safe.
    withContext(Dispatchers.IO) {
        val cache = File(context.noBackupFilesDir, "tilawa")
        for (group in context.assets.list("offline").orEmpty()) {
            val directory = File(cache, group)
            directory.mkdirs()
            for (name in context.assets.list("offline/$group").orEmpty()) {
                val target = File(directory, name)
                if (!target.exists()) {
                    val part = File(directory, "$name.part")
                    context.assets.open("offline/$group/$name").use { input ->
                        part.outputStream().use { input.copyTo(it) }
                    }
                    check(part.renameTo(target))
                }
            }
        }
    }
    // Leaving wordVerifier unset loads v5 alongside the v3 listener.
    return Tilawa.create(context, TilawaOptions(tier = "full", models = "v3", telemetry = false))
}
