package cc.ultranet.ultraverse.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb

/**
 * Every colour the app draws with. The dark and light instances keep the same roles so screens can be
 * written once; only the values swap. `cyan` keeps its name for compatibility but resolves to the
 * accessible teal in light mode, because #52E9EC fails contrast on a white surface.
 */
internal data class UltraVersePalette(
    val isDark: Boolean,
    val background: Color,
    val backgroundDeep: Color,
    val backgroundEnd: Color,
    val surface: Color,
    val surfaceRaised: Color,
    val outline: Color,
    val ink: Color,
    val muted: Color,
    val dim: Color,
    val cyan: Color,
    val violet: Color,
    val gold: Color,
    val supported: Color,
    val unavailable: Color,
    /** Glyph drawn on an `unavailable` tint, where the plain role drops below AA. */
    val unavailableStrong: Color,
    /** The chess plate: two tones that keep contrast in both appearances. */
    val boardLight: Color,
    val boardDark: Color,
    /**
     * The pieces. A piece's colour is the side that owns it and nothing else: white stays bone and black stays ink
     * on either square, so the same glyph never means two different things depending on where it stands. The edge
     * is the opposite tone, because a bone glyph on a light square would otherwise dissolve into it.
     */
    val boardPieceWhite: Color,
    val boardPieceBlack: Color,
    val boardPieceWhiteEdge: Color,
    val boardPieceBlackEdge: Color,
    val heroGradient: List<Color>,
    val cardShadowAlpha: Float,
    val navDividerAlpha: Float,
)

private val DarkPalette = UltraVersePalette(
    isDark = true,
    background = Color(0xFF07131F),
    backgroundDeep = Color(0xFF0A1E31),
    backgroundEnd = Color(0xFF10132B),
    surface = Color(0xFF102A3C),
    surfaceRaised = Color(0xFF14354A),
    outline = Color(0xFF2A5363),
    ink = Color(0xFFEFFAFF),
    muted = Color(0xFFB4D0DD),
    dim = Color(0xFF7F9EAF),
    cyan = Color(0xFF52E9EC),
    violet = Color(0xFF9E80FF),
    gold = Color(0xFFD9BD77),
    supported = Color(0xFF51E08A),
    unavailable = Color(0xFFFF5869),
    unavailableStrong = Color(0xFFFF8894),
    boardLight = Color(0xFF1B4257),
    boardDark = Color(0xFF0B2334),
    boardPieceWhite = Color(0xFFFBF9F4),
    boardPieceBlack = Color(0xFF0A1219),
    boardPieceWhiteEdge = Color(0xFF0A1219),
    boardPieceBlackEdge = Color(0xFFF2F3F4),
    heroGradient = listOf(
        Color(0xFF103948).copy(alpha = 0.72f),
        Color(0xFF10172E).copy(alpha = 0.62f),
        Color(0xFF2A1D4A).copy(alpha = 0.34f),
    ),
    cardShadowAlpha = 0f,
    navDividerAlpha = 0.2f,
)

private val LightPalette = UltraVersePalette(
    isDark = false,
    background = Color(0xFFF6FAFC),
    backgroundDeep = Color(0xFFFFFFFF),
    backgroundEnd = Color(0xFFE9F0F7),
    surface = Color(0xFFFFFFFF),
    surfaceRaised = Color(0xFFF1F7FA),
    outline = Color(0xFFD7E5EC),
    ink = Color(0xFF0B2233),
    // muted/dim/cyan/gold/supported are tuned so every one of them clears WCAG AA (4.5:1) as
    // text on the light backgrounds, including the tinted cards and the hero gradient stops.
    muted = Color(0xFF3F5C6C),
    dim = Color(0xFF557180),
    cyan = Color(0xFF0B6F79),
    violet = Color(0xFF5B44C7),
    gold = Color(0xFF8A6516),
    supported = Color(0xFF0E7047),
    unavailable = Color(0xFFC13342),
    unavailableStrong = Color(0xFFA32A36),
    boardLight = Color(0xFFF4FAFD),
    boardDark = Color(0xFFC7DCE6),
    // The same two pieces in both appearances: the plate is light here, so a black piece needs no lightening to
    // stay visible, and a white piece keeps its dark edge.
    boardPieceWhite = Color(0xFFFBF9F4),
    boardPieceBlack = Color(0xFF0A1219),
    boardPieceWhiteEdge = Color(0xFF0A1219),
    boardPieceBlackEdge = Color(0xFFF2F3F4),
    heroGradient = listOf(
        Color(0xFFE7F6F8),
        Color(0xFFF7FBFC),
        Color(0xFFEEF0FB),
    ),
    cardShadowAlpha = 0.08f,
    navDividerAlpha = 1f,
)

private val LocalUltraVersePalette = staticCompositionLocalOf { DarkPalette }

internal object UltraVerseColors {
    val isDark: Boolean @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.isDark
    val background: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.background
    val backgroundDeep: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.backgroundDeep
    val backgroundEnd: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.backgroundEnd
    val surface: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.surface
    val surfaceRaised: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.surfaceRaised
    val outline: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.outline
    val ink: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.ink
    val muted: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.muted
    val dim: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.dim
    val cyan: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.cyan
    val violet: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.violet
    val gold: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.gold
    val supported: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.supported
    val unavailable: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.unavailable
    val unavailableStrong: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.unavailableStrong
    val boardLight: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.boardLight
    val boardDark: Color @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.boardDark
    val boardPieceWhite: Color @Composable @ReadOnlyComposable
        get() = LocalUltraVersePalette.current.boardPieceWhite
    val boardPieceBlack: Color @Composable @ReadOnlyComposable
        get() = LocalUltraVersePalette.current.boardPieceBlack
    val boardPieceWhiteEdge: Color @Composable @ReadOnlyComposable
        get() = LocalUltraVersePalette.current.boardPieceWhiteEdge
    val boardPieceBlackEdge: Color @Composable @ReadOnlyComposable
        get() = LocalUltraVersePalette.current.boardPieceBlackEdge
    val heroGradient: List<Color> @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.heroGradient
    val cardShadowAlpha: Float @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.cardShadowAlpha
    val navDividerAlpha: Float @Composable @ReadOnlyComposable get() = LocalUltraVersePalette.current.navDividerAlpha
}

private val UltraVerseDarkScheme = darkColorScheme(
    primary = DarkPalette.cyan,
    onPrimary = DarkPalette.background,
    secondary = DarkPalette.violet,
    onSecondary = DarkPalette.ink,
    background = DarkPalette.background,
    onBackground = DarkPalette.ink,
    surface = DarkPalette.surface,
    onSurface = DarkPalette.ink,
    surfaceVariant = DarkPalette.surfaceRaised,
    onSurfaceVariant = DarkPalette.muted,
    outline = DarkPalette.outline,
    error = DarkPalette.unavailable,
    onError = DarkPalette.background,
)

private val UltraVerseLightScheme = lightColorScheme(
    primary = LightPalette.cyan,
    onPrimary = Color(0xFFF7FFFF),
    secondary = LightPalette.violet,
    onSecondary = Color(0xFFFFFFFF),
    background = LightPalette.background,
    onBackground = LightPalette.ink,
    surface = LightPalette.surface,
    onSurface = LightPalette.ink,
    surfaceVariant = LightPalette.surfaceRaised,
    onSurfaceVariant = LightPalette.muted,
    outline = LightPalette.outline,
    error = LightPalette.unavailable,
    onError = Color(0xFFFFFFFF),
)

@Composable
internal fun UltraVerseTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    CompositionLocalProvider(LocalUltraVersePalette provides if (darkTheme) DarkPalette else LightPalette) {
        MaterialTheme(
            colorScheme = if (darkTheme) UltraVerseDarkScheme else UltraVerseLightScheme,
            content = content,
        )
    }
}

/**
 * The palette expressed as raw ARGB for the platform window, which is painted before Compose exists.
 * `res/values/colors.xml` mirrors these values for the launch theme; [cc.ultranet.ultraverse.WindowPaletteConsistencyTest]
 * fails if the two drift apart.
 */
internal object UltraVerseResourceColors {
    fun windowBackground(darkTheme: Boolean): Int =
        (if (darkTheme) DarkPalette else LightPalette).background.toArgb()

    fun accent(darkTheme: Boolean): Int =
        (if (darkTheme) DarkPalette else LightPalette).cyan.toArgb()
}
