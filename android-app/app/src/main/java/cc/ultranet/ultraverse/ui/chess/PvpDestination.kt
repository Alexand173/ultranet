package cc.ultranet.ultraverse.ui.chess

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import cc.ultranet.ultraverse.data.UltraNetGamesApi
import cc.ultranet.ultraverse.wallet.WalletController

/**
 * The PvP destination: the lobby, and the board once a match has one.
 *
 * This is the whole of the navigation between the two, and it lives here rather than inside the app shell so the
 * transition can be tested as it is used. The rule it holds is the one the lobby and the service already agree on:
 * the board opens when a match is `playing` — either because `Start the game` was just accepted, or because the match
 * already was and this phone is reconnecting.
 *
 * [onLeave] is the games list; [PvpBoardScreen.onBack] returns to the lobby, which is where a board was entered from.
 */
@Composable
internal fun PvpDestination(
    controller: WalletController,
    gamesApi: UltraNetGamesApi,
    onLeave: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var board by remember { mutableStateOf<PvpBoardTarget?>(null) }
    // The match this destination is about, kept across the lobby/board switch: a player who steps back to the lobby
    // has not left the match.
    var resumed by remember { mutableStateOf<String?>(null) }
    val open = board
    if (open == null) {
        PvpLobbyScreen(
            controller = controller,
            gamesApi = gamesApi,
            onBack = onLeave,
            onOpenBoard = { target ->
                resumed = target.matchId
                board = target
            },
            resuming = resumed,
            modifier = modifier,
        )
    } else {
        PvpBoardScreen(
            controller = controller,
            gamesApi = gamesApi,
            target = open,
            onBack = { board = null },
            modifier = modifier,
        )
    }
}
