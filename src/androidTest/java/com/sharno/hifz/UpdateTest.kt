package com.sharno.hifz

import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateTest {
    private fun resumed(): String {
        val output = InstrumentationRegistry.getInstrumentation().uiAutomation
            .executeShellCommand("dumpsys activity activities")
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(output).bufferedReader().use { it.readText() }
            .lineSequence()
            .firstOrNull { "ResumedActivity" in it }
            .orEmpty()
    }

    @Test
    fun installHandsTheApkToTheSystemPrompt() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val dir = File(activity.updates()).apply { mkdirs() }
                // Reinstalling this same APK exercises the whole session path.
                val apk = File(activity.applicationInfo.sourceDir).copyTo(File(dir, "Hifz.apk"), overwrite = true)
                activity.install(apk.path)
            }
            // The system prompt runs in another process, so poll the resumed activity.
            val deadline = System.currentTimeMillis() + 30_000
            while ("packageinstaller" !in resumed() && System.currentTimeMillis() < deadline) {
                Thread.sleep(250)
            }
            assertTrue(resumed(), "packageinstaller" in resumed())
        }
    }
}
