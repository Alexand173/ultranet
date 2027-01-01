package cc.ultranet.ultraverse

import cc.ultranet.ultraverse.data.GamesResult
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.ui.chess.ChessGameSnapshot
import cc.ultranet.ultraverse.ui.chess.ChessMode
import cc.ultranet.ultraverse.ui.chess.ChessPayload
import cc.ultranet.ultraverse.ui.chess.ChessResignOutcome
import cc.ultranet.ultraverse.ui.chess.ChessEndingFlow
import cc.ultranet.ultraverse.ui.chess.EventSubmission
import cc.ultranet.ultraverse.ui.chess.MatchDeclaration
import cc.ultranet.ultraverse.ui.chess.Move
import cc.ultranet.ultraverse.ui.chess.PieceType
import cc.ultranet.ultraverse.ui.chess.Side
import cc.ultranet.ultraverse.wallet.GameEventSigner
import cc.ultranet.ultraverse.wallet.SignedGameMessage
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/**
 * The bytes and the decisions of a resignation, on the JVM.
 *
 * The encoding is pinned against `docs/ULTRACHESS_REFEREE_SPEC_V1.md` — not against this app's own output, which
 * would only prove that the code agrees with itself. The flow is exercised with fakes for the network and for
 * the wallet, so what is tested is exactly the part a mistake would be silent in: what is signed, what is sent,
 * and what may be shown to the player.
 */
class ChessResignationTest {

    private val wallet = "1".repeat(64)

    private fun signer(address: String = wallet) = SignedGameMessage(
        address = address,
        publicKeyHex = "a".repeat(64),
        signatureHex = "b".repeat(128),
    )

    private fun snapshot(
        moves: List<Move> = emptyList(),
        startFen: String? = null,
        side: Side = Side.White,
        mode: ChessMode = ChessMode.Classic,
        opponent: String? = null,
        declared: Boolean = false,
    ) = ChessGameSnapshot(
        matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
        startFen = startFen,
        moves = moves,
        side = side,
        mode = mode,
        opponent = opponent,
        declared = declared,
    )

    private fun flow(
        address: String? = wallet,
        sign: suspend (ByteArray) -> SignedGameMessage? = { preimage -> signer(address ?: wallet) },
        declare: suspend (MatchDeclaration) -> GamesResult<UltraNetGamesApi.MatchReport> = { active() },
        submit: suspend (EventSubmission) -> GamesResult<UltraNetGamesApi.EventReport> = { recorded() },
        seen: MutableList<EventSubmission> = mutableListOf(),
        stateCommitment: (String, Int, String, ByteArray) -> ByteArray = { _, _, _, _ -> ByteArray(32) { 0x5a } },
    ) = ChessEndingFlow(
        address = { address },
        sign = sign,
        declare = declare,
        submit = { event -> seen += event; submit(event) },
        stateCommitment = stateCommitment,
        nowMillis = { 1_800_000_000_000L },
        newNonce = { "0123456789abcdef" },
    )

    private fun active() = GamesResult.Ok(
        UltraNetGamesApi.MatchReport(
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            state = "active",
            digest = "0".repeat(64),
            signer = wallet,
        ),
    )

    private fun recorded() = GamesResult.Ok(
        UltraNetGamesApi.EventReport(
            kind = "resign",
            outcome = "black_wins",
            digest = "c".repeat(64),
            signers = listOf(wallet),
            authenticated = true,
            board = "undecided",
            verified = false,
        ),
    )

    // --- the payload ---------------------------------------------------------------------------

    @Test
    fun the_payload_matches_the_documented_layout_byte_for_byte() {
        // e2-e4 (app squares 52->36) and g1-f3 (6->21), standard start, White's view.
        val moves = listOf(Move(from = 52, to = 36), Move(from = 6, to = 21))
        val encoded = ChessPayload.encode(
            chainId = 3,
            day = 20_000,
            side = Side.White,
            startFen = null,
            moves = moves,
        )
        val expected = "010203000000" + "204e0000" + "00" + "00" + "00" + "0200" + "0c1c00" + "3e2d00"
        assertEquals(expected, GameEventSigner.toHex(encoded))
    }

    @Test
    fun a_castle_is_the_king_two_square_move_and_a_promotion_names_its_piece() {
        val moves = listOf(
            Move(from = 60, to = 62, castle = true), // e1-g1
            Move(from = 48, to = 56, promotion = PieceType.Queen), // a7-a8=Q
            Move(from = 49, to = 57, promotion = PieceType.Knight), // b7-b8=N
        )
        val encoded = ChessPayload.encode(3, 20_000, Side.Black, null, moves)
        assertEquals(
            "010203000000" + "204e0000" + "01" + "00" + "00" + "0300" + "040600" + "080001" + "090104",
            GameEventSigner.toHex(encoded),
        )
    }

    @Test
    fun a_game_that_did_not_start_standard_carries_its_starting_position() {
        val fen = "4k3/8/8/8/8/8/8/4K3 w - - 0 1"
        val encoded = ChessPayload.encode(3, 20_000, Side.White, fen, emptyList())
        val header = "010203000000" + "204e0000" + "00" + "01" + "00" + "0000"
        assertEquals(header + "1d" + GameEventSigner.toHex(fen.toByteArray()), GameEventSigner.toHex(encoded))
        // The standard start is the absence of a FEN, not a FEN that happens to describe it.
        val standard = ChessPayload.encode(3, 20_000, Side.White, null, emptyList())
        assertEquals("010203000000" + "204e0000" + "00" + "00" + "00" + "0000", GameEventSigner.toHex(standard))
    }

    @Test
    fun a_game_longer_than_the_referee_reads_is_refused_rather_than_truncated() {
        val tooMany = List(ChessPayload.MAX_MOVES + 1) { Move(from = 52, to = 36) }
        try {
            ChessPayload.encode(3, 20_000, Side.White, null, tooMany)
            fail("a payload the referee will not read must not be built")
        } catch (expected: IllegalArgumentException) {
            assertTrue(expected.message!!.contains("longer"))
        }
    }

    @Test
    fun the_app_board_and_the_payload_count_squares_differently() {
        // The screen draws rank 0 at the top; `result/v1` counts from a1. a8 is app square 0 and payload 56.
        assertEquals(56, ChessPayload.square(0))
        assertEquals(0, ChessPayload.square(56))
        assertEquals(12, ChessPayload.square(52)) // e2
    }

    @Test
    fun a_reported_win_carries_the_game_the_services_referee_replays() {
        // Scholar's mate as White: 1.e4 e5 2.Qh5 Nc6 3.Bc4 Nf6 4.Qxf7#. These expected bytes were written out
        // from the spec's layout by a separate implementation, and `src/games/adapters.rs` replays the same
        // literal on the referee — so a change to either encoder fails on one side of that pair.
        val moves = listOf(
            Move(from = 52, to = 36), // e2-e4
            Move(from = 12, to = 28), // e7-e5
            Move(from = 59, to = 31), // d1-h5
            Move(from = 1, to = 18), // b8-c6
            Move(from = 61, to = 34), // f1-c4
            Move(from = 6, to = 21), // g8-f6
            Move(from = 31, to = 13), // h5xf7
        )
        val encoded = ChessPayload.forWin(ChessMode.Classic, 3, 20_700, null, moves)
        assertEquals(
            "010203000000" + "dc500000" + "00" + "00" + "01" + "0700" + "0c1c00" + "342400" +
                "032700" + "392a00" + "051a00" + "3e2d00" + "273500",
            GameEventSigner.toHex(encoded),
        )
    }

    @Test
    fun a_win_is_described_by_the_version_that_knows_its_ruleset() {
        // Anti-Chess is `result/v2` with variant 2: the referee now knows which rules judged the game, so the win is
        // proved rather than merely reported. The variant sits where v1 keeps its flags, which is the whole reason
        // the two offsets cannot be confused.
        val anti = ChessPayload.forWin(ChessMode.AntiChess, 3, 20_700, null, listOf(Move(from = 52, to = 36)))
        val antiHex = GameEventSigner.toHex(anti)
        assertEquals(16 + 3, anti.size)
        assertEquals("02", antiHex.substring(0, 2)) // version
        assertEquals("02", antiHex.substring(22, 24)) // variant, at offset 11
        assertEquals("01", antiHex.substring(26, 28)) // claimed: a win, at offset 13

        // Random is ordinary chess from a shuffled start, and names variant 1 with the FEN flag set.
        val random = ChessPayload.forWin(
            ChessMode.Random,
            3,
            20_700,
            "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
            emptyList(),
        )
        val randomHex = GameEventSigner.toHex(random)
        assertEquals("01", randomHex.substring(22, 24)) // variant 1
        assertEquals("01", randomHex.substring(24, 26)) // FEN_START, at offset 12

        // Classic stays on v1: it is the ruleset that version was written for.
        val classic = ChessPayload.forWin(ChessMode.Classic, 3, 20_700, null, emptyList())
        assertEquals("01", GameEventSigner.toHex(classic).substring(0, 2))
    }

    @Test
    fun an_anti_promotion_names_a_king_and_only_there() {
        // a7-a8, promoted. Anti-Chess has the fifth code; the other two rulesets have no such promotion to name.
        val moves = listOf(Move(from = 48, to = 56, promotion = PieceType.King))
        val anti = ChessPayload.encode(3, 20_000, Side.White, null, moves, variant = ChessPayload.VARIANT_ANTI)
        assertEquals("05", GameEventSigner.toHex(anti).takeLast(2))
        val classic = ChessPayload.encode(3, 20_000, Side.White, null, moves)
        assertEquals("00", GameEventSigner.toHex(classic).takeLast(2))
    }

    @Test
    fun v2_refuses_what_it_has_no_way_to_say() {
        try {
            // The referee refuses a start in an anti payload, so one is never built.
            ChessPayload.encode(
                3,
                20_000,
                Side.White,
                "4k3/8/8/8/8/8/8/4K3 w - - 0 1",
                emptyList(),
                variant = ChessPayload.VARIANT_ANTI,
            )
            fail("an anti payload may not carry a starting position")
        } catch (expected: IllegalArgumentException) {
            assertTrue(expected.message!!.contains("starting position"))
        }
        try {
            // v2 removed the agreement flag; there is no bit to set.
            ChessPayload.encode(
                3,
                20_000,
                Side.White,
                null,
                emptyList(),
                flags = ChessPayload.FLAG_DRAW_AGREED,
                variant = ChessPayload.VARIANT_RANDOM,
            )
            fail("result/v2 has no draw-agreement flag")
        } catch (expected: IllegalArgumentException) {
            assertTrue(expected.message!!.contains("draw-agreement"))
        }
    }

    @Test
    fun the_same_anti_game_is_the_same_bytes_on_both_clients() {
        // 1. e4 d5 2. exd5, chain 3, day 20000, White, a claimed win, Anti-Chess. Written out from the v2 layout
        // rather than from this encoder; the web suite pins the same 50 characters (`chess-result.test.ts`), so the
        // two clients agree against a third source instead of against each other.
        val moves = listOf(
            Move(from = 52, to = 36), // e2-e4
            Move(from = 11, to = 27), // d7-d5
            Move(from = 36, to = 27), // e4xd5
        )
        val payload = ChessPayload.encode(
            3,
            20_000,
            Side.White,
            null,
            moves,
            claimed = ChessPayload.CLAIM_WIN,
            variant = ChessPayload.VARIANT_ANTI,
        )
        assertEquals("020203000000204e00000002000103000c1c003323001c2300", GameEventSigner.toHex(payload))
    }

    @Test
    fun the_classic_game_is_the_bytes_the_web_suite_and_the_referee_pin() {
        // 1. f3 e5 2. g4 Qh4# — chain 3, day 20000, White, unclaimed, Classic.
        //
        // This literal is the payload inside the pinned `fools-mate/white-is-mated` vector, which is the frame the
        // shipped referee was fed when its verdict was recorded. Three things assert the same 30 bytes:
        // `chess-result.test.ts` from the web encoder, this test from the phone's, and
        // `games::tests::chess_verified::the_classic_payload_both_clients_write_is_replayed_by_the_service`, which
        // posts exactly this hex and gets the board read back as a loss for White. Two clients agreeing with each
        // other would prove nothing; both agreeing with the referee is the claim worth pinning.
        // Board coordinates, which is what the screen hands over: rank 0 is drawn at the top, so f2 is 53 and e7 is
        // 12. The encoder converts to the payload's a1 = 0 before writing, which is why the literal below carries
        // 0d15 for f2-f3 rather than 352d.
        val moves = listOf(
            Move(from = 53, to = 45), // f2-f3
            Move(from = 12, to = 28), // e7-e5
            Move(from = 54, to = 38), // g2-g4
            Move(from = 3, to = 39), // d8-h4#
        )
        val payload = ChessPayload.encode(
            3,
            20_000,
            Side.White,
            null,
            moves,
            claimed = ChessPayload.CLAIM_NONE,
        )
        assertEquals("010203000000204e000000000004000d15003424000e1e003b1f00", GameEventSigner.toHex(payload))
    }

    @Test
    fun every_mode_names_its_ruleset_where_its_version_puts_it() {
        // The mapping the board reports with, asserted as bytes instead of as a comment: Classic stays on result/v1,
        // and the two rulesets v1 cannot describe name themselves at the offset v2 gives them. The web's play screen
        // reads the same decision out of `MODE_RULES`, so a mode added on one client cannot quietly pick a version on
        // its own.
        val quiet = listOf(Move(from = 13, to = 21))
        val randomFen = "1nbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1"

        val classic = ChessPayload.forWin(ChessMode.Classic, 3, 20_000, null, quiet)
        assertEquals(ChessPayload.VERSION_V1.toByte(), classic[0])

        val random = ChessPayload.forWin(ChessMode.Random, 3, 20_000, randomFen, quiet)
        assertEquals(ChessPayload.VERSION_V2.toByte(), random[0])
        assertEquals(ChessPayload.VARIANT_RANDOM.toByte(), random[11])

        val anti = ChessPayload.forWin(ChessMode.AntiChess, 3, 20_000, null, quiet)
        assertEquals(ChessPayload.VERSION_V2.toByte(), anti[0])
        assertEquals(ChessPayload.VARIANT_ANTI.toByte(), anti[11])
    }

    @Test
    fun an_anti_resignation_cannot_travel_as_result_v1() {
        // The flow is where the quiet bug was: the snapshot had no ruleset, so an anti resignation was written as v1
        // and would have been judged by standard rules. It now carries the mode, and the payload says so.
        val seen = mutableListOf<EventSubmission>()
        val answer = kotlinx.coroutines.runBlocking {
            flow(seen = seen).resign(
                snapshot(
                    moves = listOf(Move(from = 52, to = 36), Move(from = 11, to = 27), Move(from = 36, to = 27)),
                    mode = ChessMode.AntiChess,
                ),
            )
        }
        assertTrue("the resignation is recorded", answer is ChessResignOutcome.Recorded)
        val payload = seen.single().payloadHex
        assertEquals("a v2 payload", "02", payload.substring(0, 2))
        assertEquals("variant 2, where v1 keeps its flags", "02", payload.substring(22, 24))
    }

    @Test
    fun the_match_declaration_matches_the_nodes_pinned_bytes() {
        // The same vector `src/games/matches.rs` pins. The digest over these bytes is pinned there
        // (2d27831c…), computed by an independent implementation; this side pins the bytes themselves, which is
        // the part a second implementation can get wrong. Hashing needs the native library, so the digest is
        // the node's test's job and the bytes are this one's.
        val preimage = GameEventSigner.matchPreimage(
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "abcdef0123456789",
            white = "1".repeat(64),
            black = "2".repeat(64),
            nonce = "abcdef0123456789",
            timestamp = 1_800_000_000L,
        )
        assertEquals(246, preimage.size)
        assertEquals(
            "556c7472614e65742f67616d652d6d617463682f76312000000035333062633934643036343533646537643635396366306335636135333438" +
                "3703000000100000006162636465663031323334353637383940000000" + "31".repeat(64) +
                "40000000" + "32".repeat(64) +
                "100000006162636465663031323334353637383900d2496b00000000",
            GameEventSigner.toHex(preimage),
        )
    }

    @Test
    fun the_ruleset_a_declaration_names_is_its_own_domain() {
        // The same vector `src/games/matches.rs` pins, and the same one `website/src/lib/match-signing.test.ts` pins:
        // a second domain, and the ruleset written between the players and the nonce. A client that hashed the shorter
        // message here would produce a digest the service answers "the event proof did not verify" to, which names no
        // byte — so this test names every byte.
        val preimage = GameEventSigner.matchPreimage(
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "abcdef0123456789",
            white = "1".repeat(64),
            black = "2".repeat(64),
            nonce = "abcdef0123456789",
            timestamp = 1_800_000_000L,
            mode = "anti",
        )
        assertEquals(254, preimage.size)
        assertEquals(
            "556c7472614e65742f67616d652d6d617463682f7632" +
                "200000003533306263393464303634353364653764363539636630633563613533343837" +
                "03000000" +
                "1000000061626364656630313233343536373839" +
                "40000000" + "31".repeat(64) +
                "40000000" + "32".repeat(64) +
                "04000000616e7469" +
                "1000000061626364656630313233343536373839" +
                "00d2496b00000000",
            GameEventSigner.toHex(preimage),
        )
        // A Classic declaration names nothing, so it stays the `v1` message every client already knows.
        val classic = GameEventSigner.matchPreimage(
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "abcdef0123456789",
            white = "1".repeat(64),
            black = "2".repeat(64),
            nonce = "abcdef0123456789",
            timestamp = 1_800_000_000L,
            mode = cc.ultranet.ultraverse.ui.chess.ChessMode.Classic.declared,
        )
        assertEquals(246, classic.size)
        assertEquals("v1 domain", "556c7472614e65742f67616d652d6d617463682f7631", GameEventSigner.toHex(classic).substring(0, 44))
    }

    // --- the flow ------------------------------------------------------------------------------

    @Test
    fun a_verified_answer_is_the_only_thing_reported_as_a_result() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        val outcome = flow(seen = sent).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertTrue(outcome is ChessResignOutcome.Recorded)
        assertTrue((outcome as ChessResignOutcome.Recorded).outcome == "black_wins")
        assertEquals("one event, not a retry loop", 1, sent.size)
        val event = sent.single()
        assertEquals("resign", event.kind)
        assertEquals("the human plays White and resigns as White", 0, event.side)
        assertEquals("the signer is named, derived from the key", wallet, event.white)
        assertEquals("the computer has no wallet, and none is invented", GameEventSigner.NO_WALLET, event.black)
        assertEquals(1, event.proofs.size)
        // The payload is the one the app built for this board, and the commitment is the one the flow was given
        // — computed in production over exactly this payload.
        val day = ChessPayload.dayOf(1_800_000_000_000L)
        val payload = ChessPayload.encode(3, day, Side.White, null, listOf(Move(from = 52, to = 36)))
        assertEquals(GameEventSigner.toHex(payload), event.payloadHex)
        assertEquals("5a".repeat(32), event.stateCommitmentHex)
    }

    @Test
    fun an_answer_that_does_not_claim_verification_is_not_shown_as_a_result() = runBlocking {
        val outcome = flow(
            submit = {
                GamesResult.Ok(
                    UltraNetGamesApi.EventReport(
                        kind = "resign",
                        outcome = "black_wins",
                        digest = "c".repeat(64),
                        signers = listOf(wallet),
                        authenticated = false,
                        board = "",
                        verified = false,
                    ),
                )
            },
        ).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertTrue(outcome is ChessResignOutcome.Unavailable)
    }

    @Test
    fun an_existing_match_is_a_retry_and_a_real_refusal_is_reported() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        val outcome = flow(
            declare = { GamesResult.Refused("match_exists", "that match is already registered") },
            seen = sent,
        ).resign(snapshot(listOf(Move(from = 52, to = 36))))
        // `match_exists` is the retry case: the declaration happened with these players, so the event still
        // goes — refusing the retry would make a dropped request unrecoverable.
        assertTrue(outcome is ChessResignOutcome.Recorded)
        assertEquals(1, sent.size)

        // A declaration that is refused for a real reason stops the resignation: nothing is submitted, because
        // an event for a match the service does not recognise would be refused anyway.
        sent.clear()

        val refused = flow(
            declare = { GamesResult.Refused("match_mismatch", "the players are not the registered ones") },
            seen = sent,
        ).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertTrue(refused is ChessResignOutcome.Refused)
        assertEquals("match_mismatch", (refused as ChessResignOutcome.Refused).code)
    }

    @Test
    fun a_locked_wallet_sends_nothing() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        val outcome = flow(address = null, seen = sent).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertEquals(ChessResignOutcome.WalletLocked, outcome)
        assertTrue(sent.isEmpty())
    }

    @Test
    fun a_replayed_resignation_is_refused_by_the_service_and_reported_as_such() = runBlocking {
        val outcome = flow(
            submit = { GamesResult.Refused("event_already_recorded", "this match already has that event recorded") },
        ).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertTrue(outcome is ChessResignOutcome.Refused)
        assertEquals("event_already_recorded", (outcome as ChessResignOutcome.Refused).code)
    }

    @Test
    fun a_match_that_is_only_declared_is_not_a_match_this_app_can_play() = runBlocking {
        val outcome = flow(
            declare = {
                GamesResult.Ok(
                    UltraNetGamesApi.MatchReport(
                        matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
                        state = "pending",
                        digest = "0".repeat(64),
                        signer = wallet,
                    ),
                )
            },
        ).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertTrue(outcome is ChessResignOutcome.Refused)
        assertEquals("match_not_active", (outcome as ChessResignOutcome.Refused).code)
    }

    @Test
    fun the_board_is_described_from_the_side_that_is_resigning() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        // White always moves first in this app, so a snapshot written from Black's view is a contradiction the
        // flow still describes honestly: Black is the signer and White has no wallet.
        flow(seen = sent).resign(snapshot(listOf(Move(from = 52, to = 36)), side = Side.Black))
        val event = sent.single()
        assertEquals(1, event.side)
        assertEquals(wallet, event.black)
        assertEquals(GameEventSigner.NO_WALLET, event.white)
    }

    // --- the claim a finished game is reported with --------------------------------------------

    @Test
    fun a_report_says_what_this_side_believes_and_differs_only_in_that_byte() {
        val moves = listOf(Move(from = 52, to = 36))
        fun report(claim: Int) =
            GameEventSigner.toHex(
                ChessPayload.forReport(ChessMode.Classic, Side.White, claim, 3, 20_700, null, moves),
            )

        // result/v1: version, game, chain, day, side, flags, claim, count — so the claim is the 25th byte.
        val win = report(ChessPayload.CLAIM_WIN)
        val loss = report(ChessPayload.CLAIM_LOSS)
        val draw = report(ChessPayload.CLAIM_DRAW)
        assertEquals("01", win.substring(24, 26))
        assertEquals("02", loss.substring(24, 26))
        assertEquals("03", draw.substring(24, 26))
        assertEquals("the claim is the only byte that changes", win.replaceRange(24, 26, "02"), loss)
        assertEquals("the claim is the only byte that changes", win.replaceRange(24, 26, "03"), draw)
    }

    @Test
    fun a_report_names_the_side_that_signed_it() {
        val moves = listOf(Move(from = 52, to = 36))
        fun report(side: Side) =
            GameEventSigner.toHex(
                ChessPayload.forReport(ChessMode.Classic, side, ChessPayload.CLAIM_WIN, 3, 20_700, null, moves),
            )
        // The payload's side byte is the service's own check (`player_bytes(&row.white)`): White is 0, Black is 1.
        assertEquals("00", report(Side.White).substring(20, 22))
        assertEquals("01", report(Side.Black).substring(20, 22))
    }

    @Test
    fun a_reported_win_is_the_same_bytes_as_a_report_of_a_win() {
        val moves = listOf(Move(from = 52, to = 36), Move(from = 11, to = 27))
        assertEquals(
            "one encoder, so a single-player win and a PvP report cannot drift apart",
            GameEventSigner.toHex(ChessPayload.forWin(ChessMode.Classic, 3, 20_700, null, moves)),
            GameEventSigner.toHex(
                ChessPayload.forReport(ChessMode.Classic, Side.White, ChessPayload.CLAIM_WIN, 3, 20_700, null, moves),
            ),
        )
    }

    @Test
    fun a_claim_the_spec_does_not_define_cannot_be_written() {
        try {
            ChessPayload.forReport(ChessMode.Classic, Side.White, 4, 3, 20_700, null, emptyList())
            fail("4 is not a claim")
        } catch (expected: IllegalArgumentException) {
            assertTrue(expected.message!!.contains("claim"))
        }
    }

    @Test
    fun a_result_event_signs_the_kind_the_service_parses() {
        // The service's `EventKind::parse` reads exactly three kinds; a client that spelled one differently would
        // sign bytes nobody accepts, and the signature would look perfectly valid.
        val preimage = GameEventSigner.preimage(
            kind = GameEventSigner.RESULT,
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "abcdef0123456789",
            stateCommitment = ByteArray(32) { 7 },
            white = "1".repeat(64),
            black = "2".repeat(64),
            side = 0,
            nonce = "abcdef0123456789",
            timestamp = 1_800_000_000L,
        )
        val hex = GameEventSigner.toHex(preimage)
        assertEquals("result", GameEventSigner.RESULT)
        assertTrue("the kind is in the signed bytes", hex.contains(GameEventSigner.toHex("result".toByteArray())))
        // A different kind is a different message, or one signature would end a game two ways.
        val resign = GameEventSigner.preimage(
            kind = GameEventSigner.RESIGN,
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "abcdef0123456789",
            stateCommitment = ByteArray(32) { 7 },
            white = "1".repeat(64),
            black = "2".repeat(64),
            side = 0,
            nonce = "abcdef0123456789",
            timestamp = 1_800_000_000L,
        )
        assertNotEquals(hex, GameEventSigner.toHex(resign))
    }

    // --- reporting a finished game ---------------------------------------------------------------

    /** The opponent of a PvP match: a wallet, so the two players are named rather than invented. */
    private val opponent = "2".repeat(64)

    @Test
    fun a_finished_game_is_reported_with_the_transcript_and_this_sides_claim() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        var declarations = 0
        val outcome = flow(
            declare = { declarations += 1; active() },
            seen = sent,
            stateCommitment = { game, chain, match, payload ->
                sha3(GameEventSigner.stateCommitmentPreimage(game, chain, match, payload))
            },
        ).report(
            snapshot(moves = listOf(Move(from = 52, to = 36)), opponent = opponent, declared = true),
            ChessPayload.claimFor(winner = "white", myColour = "white"),
        )
        assertTrue(outcome is ChessResignOutcome.Recorded)
        assertEquals("the lobby declared this match; there is nothing left to declare", 0, declarations)
        val event = sent.single()
        assertEquals("result", event.kind)
        assertEquals("the human plays White and reports as White", 0, event.side)
        assertEquals(wallet, event.white)
        assertEquals(opponent, event.black)
        // result/v1: side at byte 10 (hex 20..22), claim at byte 12 (hex 24..26).
        assertEquals("00", event.payloadHex.substring(20, 22))
        assertEquals("01", event.payloadHex.substring(24, 26))
        assertEquals(
            "the moves are the transcript's own, which is what the service checks the result against",
            GameEventSigner.toHex(
                ChessPayload.encode(
                    chainId = 3,
                    day = ChessPayload.dayOf(1_800_000_000_000L),
                    side = Side.White,
                    startFen = null,
                    moves = listOf(Move(from = 52, to = 36)),
                    claimed = 1,
                ),
            ),
            event.payloadHex,
        )
    }

    @Test
    fun a_loser_reports_a_loss_and_the_players_swap_sides() = runBlocking {
        val sent = mutableListOf<EventSubmission>()
        flow(seen = sent).report(
            snapshot(side = Side.Black, opponent = opponent, declared = true),
            ChessPayload.claimFor(winner = "white", myColour = "black"),
        )
        val event = sent.single()
        assertEquals("Black reports, so the event says 1", 1, event.side)
        assertEquals("white won, and this side says so", "02", event.payloadHex.substring(24, 26))
        assertEquals(opponent, event.white)
        assertEquals(wallet, event.black)
    }

    @Test
    fun the_claim_follows_the_verdict_rather_than_this_sides_hope() {
        assertEquals(ChessPayload.CLAIM_WIN, ChessPayload.claimFor("white", "white"))
        assertEquals(ChessPayload.CLAIM_LOSS, ChessPayload.claimFor("white", "black"))
        assertEquals(ChessPayload.CLAIM_DRAW, ChessPayload.claimFor("draw", "white"))
        assertEquals(ChessPayload.CLAIM_NONE, ChessPayload.claimFor(null, "white"))
    }

    @Test
    fun a_machine_game_still_declares_itself_before_ending() = runBlocking {
        var declarations = 0
        flow(declare = { declarations += 1; active() }).resign(snapshot(listOf(Move(from = 52, to = 36))))
        assertEquals("a game against the computer has no earlier declaration", 1, declarations)
    }

    @Test
    fun the_event_message_is_the_bytes_the_service_pins() {
        // Copied from `src/games/event.rs`'s canonical vector, which is the service's own contract with every
        // client. This is the check that the two encodings are the same message rather than merely similar: the
        // service refused a signed result with `BadProof` while moves sailed through, and moves are a different
        // message — this is the untested half.
        val preimage = GameEventSigner.preimage(
            kind = GameEventSigner.RESIGN,
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            stateCommitment = ByteArray(32) { 0x11 },
            white = "aa".repeat(32),
            black = "bb".repeat(32),
            side = 1,
            nonce = "0123456789abcdef",
            timestamp = 1_800_000_000L,
        )
        val expected =
            "556c7472614e65742f67616d652d6576656e742f76310600000072657369676e200000003533306263393464303634353364653764363539636630633563613533343837030000002400000033663262366331652d386134642d346331652d396637612d30643565326236633161343411111111111111111111111111111111111111111111111111111111111111114000000061616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161616161400000006262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626262626201100000003031323334353637383961626364656600d2496b00000000"
        assertEquals(expected.replace("\n", ""), GameEventSigner.toHex(preimage))
    }

    // --- the bytes a finished game is reported with ---------------------------------------------

    /** Hex as bytes, for rebuilding what was sent. The signer writes hex; only a test reads it back. */
    private fun unhex(text: String): ByteArray =
        ByteArray(text.length / 2) { index -> text.substring(index * 2, index * 2 + 2).toInt(16).toByte() }

    /**
     * SHA3-256 from the JDK, standing in for `NativeDilithium.sha3_256`.
     *
     * The unit tests have no native library, so the one step that needs it is done here — the same arrangement the
     * rest of this file uses: the flow is exercised with the commitment injected, and what is pinned is the bytes.
     */
    private fun sha3(bytes: ByteArray): ByteArray =
        java.security.MessageDigest.getInstance("SHA3-256").digest(bytes)

    @Test
    fun the_state_commitment_is_the_bytes_the_service_publishes() {
        // `result/v1`: chain 3, day 20700, White, no flags, a claimed win, one ply e2e4. The expected value was
        // computed by a separate implementation (Python's hashlib.sha3_256 over the documented layout), because a
        // value this code produced could only prove that the code agrees with itself.
        val payload = unhex("010203000000dc50000000000101000c1c00")
        val commitment = sha3(
            GameEventSigner.stateCommitmentPreimage(
                gameId = "530bc94d06453de7d659cf0c5ca53487",
                chainId = 3,
                matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
                payload = payload,
            ),
        )
        assertEquals(
            "the state commitment is not the one the service computes over the same payload",
            "074f6c4a224efe08e4c3f360fbfb526369651cea314f191c806070be54812b69",
            GameEventSigner.toHex(commitment),
        )
    }

    @Test
    fun the_flow_signs_exactly_the_bytes_it_sends() = runBlocking {
        // The service rebuilds the message from the request and verifies the signature over that. So the flow has to
        // hand the signer the same bytes it then puts in the request — and this is where a `BadProof` comes from
        // when it does not: the signature is valid, over something else.
        val signed = mutableListOf<ByteArray>()
        val sent = mutableListOf<EventSubmission>()
        flow(
            // Copied **before** the wallet sees it: `signGameMessage` zeroes the caller's array, and a test that
            // compared afterwards would be comparing zeros with zeros and passing.
            sign = { preimage ->
                signed += preimage.copyOf()
                signer(wallet)
            },
            seen = sent,
            stateCommitment = { game, chain, match, payload ->
                sha3(GameEventSigner.stateCommitmentPreimage(game, chain, match, payload))
            },
        ).report(
            snapshot(moves = listOf(Move(from = 52, to = 36)), opponent = "2".repeat(64), declared = true),
            ChessPayload.claimFor(winner = "white", myColour = "white"),
        )

        val event = sent.single()
        // The commitment covers the payload that was sent, not one this test rebuilt from a different day.
        val commitment = sha3(
            GameEventSigner.stateCommitmentPreimage(
                event.gameId,
                event.chainId,
                event.matchId,
                unhex(event.payloadHex),
            ),
        )
        assertEquals(
            "the commitment sent is not over the payload sent",
            GameEventSigner.toHex(commitment),
            event.stateCommitmentHex,
        )
        val rebuilt = GameEventSigner.preimage(
            kind = event.kind,
            gameId = event.gameId,
            chainId = event.chainId,
            matchId = event.matchId,
            stateCommitment = unhex(event.stateCommitmentHex),
            white = event.white,
            black = event.black,
            side = event.side,
            nonce = event.nonce,
            timestamp = event.timestamp,
        )
        assertEquals(
            "the bytes handed to the signer are not the bytes the service will rebuild",
            GameEventSigner.toHex(signed.single()),
            GameEventSigner.toHex(rebuilt),
        )
    }

    @Test
    fun a_result_message_carries_its_side_exactly_like_a_resignation() {
        // The bug this pins: the side byte was written for `resign` only, so a `result` preimage was one byte short
        // and the service refused every report with `BadProof` while moves — a different message — sailed through.
        // The two kinds are both six characters, so everything except the kind itself must be identical.
        fun message(kind: String) = GameEventSigner.preimage(
            kind = kind,
            gameId = "530bc94d06453de7d659cf0c5ca53487",
            chainId = 3,
            matchId = "3f2b6c1e-8a4d-4c1e-9f7a-0d5e2b6c1a44",
            stateCommitment = ByteArray(32) { 0x11 },
            white = "aa".repeat(32),
            black = "bb".repeat(32),
            side = 1,
            nonce = "0123456789abcdef",
            timestamp = 1_800_000_000L,
        )
        val resign = message(GameEventSigner.RESIGN)
        val result = message(GameEventSigner.RESULT)
        assertEquals(
            "a result message is a different length from a resignation, so a field is missing",
            resign.size,
            result.size,
        )
        assertEquals(
            "a result and a resignation differ in something other than the kind",
            GameEventSigner.toHex(resign),
            GameEventSigner.toHex(result).replaceFirst("726573756c74", "72657369676e"),
        )
    }
}
