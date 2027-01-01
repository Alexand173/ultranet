package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.ui.games.RefereePackage
import cc.ultranet.ultraverse.ui.games.RefereeSubmission
import cc.ultranet.ultraverse.ui.games.parseRefereePackage
import org.json.JSONObject
import java.io.File

/**
 * The referee package the app ships, read from disk.
 *
 * Deliberately the file in `src/main/assets`, not a copy: the point of these tests is that what a phone would sign is
 * what the repository committed, so a fixture that drifted from the asset would defeat them. The two candidate paths
 * are the module directory (where Gradle runs unit tests) and the repository root, so the suite works from either.
 */
internal object ChessRefereeFixture {

    private val candidates = listOf(
        "src/main/assets/games/chess-referee-v2.json",
        "app/src/main/assets/games/chess-referee-v2.json",
        "android-app/app/src/main/assets/games/chess-referee-v2.json",
    )

    /** The file's text, found once. */
    val text: String by lazy {
        val file = candidates.map(::File).firstOrNull { it.isFile }
            ?: error("the shipped referee package is not at any of $candidates")
        file.readText()
    }

    fun json(): JSONObject = JSONObject(text)

    /** The package as the screen reads it, or a failure naming the rule it broke. */
    fun loaded(): RefereeSubmission =
        when (val parsed = parseRefereePackage(json(), Sha3Reference::sha3_256)) {
            is RefereePackage.Loaded -> parsed.submission
            is RefereePackage.Broken -> error("the shipped package does not hold together: ${parsed.reason}")
        }
}
