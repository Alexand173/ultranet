package cc.ultranet.ultraverse

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import cc.ultranet.ultraverse.ui.grid.GridEngine
import cc.ultranet.ultraverse.ui.grid.loadGridDay
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.AssumptionViolatedException
import org.junit.Test
import org.junit.runner.RunWith
import java.net.HttpURLConnection
import java.net.URL

/**
 * The board this phone derives and the board the service serves are the same bytes.
 *
 * That is the whole premise of a submitted answer: the phone builds ten puzzles from the seed it derives out
 * of the ledger's last anchor before midnight, and `POST /grid/answers` replays the answer against the board
 * the service derives for *this wallet*. Two independent implementations — Kotlin on the phone, Rust in
 * `src/ultragrid` — must agree on the seed, on the ten boards, and on the aggregate they commit to, or a
 * correct solve is refused and the player is told they lost.
 *
 * This test asks the deployed service for the same day and compares four things: the anchor both sides picked,
 * the seed, the commitment over the whole set, and every cell of every level. A mismatch names the first level
 * that differs, so a drift reports where it happened instead of "boards differ".
 *
 * It is opt-in (`-e gridParityLive 1`) because it reads a deployment and, where the day route allows it, freezes
 * a board row for the address it asks about — serving a day is what persists it. The deployed service gates the
 * day route on a session (`auth_required`), so a run against it needs a token from a wallet that is signed in;
 * the same test runs unsigned against a deployment whose `require_player_auth` is off. It has **no default
 * target**: `-e gridParityBase` names the deployment, so a run cannot write to the public one by saying nothing.
 * Run it deliberately:
 *
 * ```bash
 * am instrument -w -e gridParityLive 1 \
 *   -e gridParityBase https://host/api/games \
 *   [-e gridParityAddress <64 hex>] [-e gridParitySession <token>] \
 *   -e class cc.ultranet.ultraverse.GridDayParityTest \
 *   cc.ultranet.ultraverse.test/androidx.test.runner.AndroidJUnitRunner
 * ```
 */
@RunWith(AndroidJUnit4::class)
class GridDayParityTest {

    /** A wallet nobody owns: it holds no funds, signs nothing, and only names the board being compared. */
    private val probeAddress = "7d2cd1cc30c1088e0382b040c8b3832acf9e45feae88624d06c42cd3f9d9388e"

    @Test
    fun thePhoneDerivesTheBoardTheServiceServes() {
        val arguments = InstrumentationRegistry.getArguments()
        assumeTrue(
            "live parity is opt-in: pass -e gridParityLive 1",
            arguments.getString("gridParityLive") == "1",
        )
        // The target is named, never defaulted. Serving a day is what persists that day's board row for the
        // address asked about, so a run writes to whatever deployment it names — and a run that names none must
        // not fall through to the public one because nobody said otherwise.
        val base = arguments.getString("gridParityBase")?.takeIf { it.isNotBlank() }
            ?: throw AssumptionViolatedException(
                "live parity names its target: pass -e gridParityBase https://host/api/games",
            )
        val address = arguments.getString("gridParityAddress") ?: probeAddress
        // A wallet that is signed in may read its own day; the token is the same one every other call carries.
        val session = arguments.getString("gridParitySession")

        // The phone's own path: read the chain, pick the last anchor before 00:00 UTC, derive the seed.
        val day = runBlocking { loadGridDay(address = address, salt = ByteArray(32)) }
        assertTrue(
            "the ledger gave a practice day instead of an official one, so there is nothing to compare: ${day.note}",
            day.official,
        )

        val served = fetchDay(base, address, day.date, session)
        assumeTrue(
            "the day route refused the read (${served.optString("code")}), so parity was not exercised: " +
                served.optString("message"),
            served.optBoolean("success", false),
        )

        // 1. One anchor. Neither side may pick a different "last root before midnight".
        val servedRoot = served.optJSONObject("previous_anchor")?.getString("root") ?: ZERO_ROOT_HEX
        assertEquals("both sides read the same previous anchor", day.rootHex, servedRoot)
        served.optJSONObject("previous_anchor")?.let { anchor ->
            assertEquals("and name it by the same sequence", day.anchorSequence, anchor.getLong("sequence"))
        }
        assertEquals("the service answered for the day the phone is playing", day.date, served.getString("date"))

        // 2. One seed: the service's own answer against this wallet, recomputed here.
        val seed = day.seed()
        assertEquals("the seed is the same 32 bytes", hex(seed), served.getString("seed"))

        // 3. Ten boards: every level, every tile, every quarter turn.
        val puzzles = GridEngine.dailySet(seed)
        val boards = served.getJSONArray("puzzles")
        assertEquals("the day has the same number of boards", puzzles.size, boards.length())
        puzzles.forEachIndexed { index, puzzle ->
            val board = boards.getJSONObject(index)
            assertEquals("level $index", puzzle.level, board.getInt("level"))
            assertEquals("level $index width", puzzle.width, board.getInt("width"))
            assertEquals("level $index height", puzzle.height, board.getInt("height"))
            assertEquals("level $index source", puzzle.source, board.getInt("source"))
            assertEquals("level $index target", puzzle.target, board.getInt("target"))
            assertEquals("level $index par", puzzle.par, board.getInt("par"))

            val cells = board.getJSONArray("cells")
            assertEquals("level $index cells", puzzle.cells.size, cells.length())
            puzzle.cells.forEachIndexed { cell, tile ->
                val servedCell = cells.getJSONObject(cell)
                assertEquals("level $index cell $cell kind", tile.kind.code, servedCell.getInt("k"))
                assertEquals("level $index cell $cell orientation", tile.orientation, servedCell.getInt("o"))
                val arms = servedCell.getJSONArray("a")
                for (turn in 0 until 4) {
                    // The service sends the open sides for each quarter turn, so a client draws a board by
                    // indexing instead of re-implementing the tile rules. The phone re-implements them here,
                    // and the two must agree or the two players see different pictures of one board.
                    val expected = GridEngine.armsOf(
                        tile.kind,
                        (tile.orientation + turn) % tile.kind.period,
                    )
                    assertEquals("level $index cell $cell arms after $turn turns", expected, arms.getInt(turn))
                }
            }
        }

        // 4. The aggregate an anchor commits to, over the whole set: the same ten boards, byte for byte.
        assertEquals(
            "the day commits to the same set",
            hex(GridEngine.setCommitment(puzzles)),
            served.getString("commitment"),
        )
    }

    private fun fetchDay(base: String, address: String, date: String, session: String?): JSONObject {
        val url = "$base/grid/day?address=$address&date=$date"
        val connection = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = 15_000
            readTimeout = 20_000
            setRequestProperty("Accept", "application/json")
            session?.let { setRequestProperty("X-Wallet-Session", it) }
            instanceFollowRedirects = false
        }
        return try {
            val status = connection.responseCode
            val stream = if (status in 200..299) connection.inputStream else connection.errorStream
            val text = stream?.bufferedReader(Charsets.UTF_8)?.use { it.readText() }.orEmpty()
            JSONObject(text)
        } finally {
            connection.disconnect()
        }
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    private companion object {
        const val ZERO_ROOT_HEX = "0000000000000000000000000000000000000000000000000000000000000000"
    }
}
