package cc.ultranet.ultraverse.ui.chess

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

/**
 * The twelve pieces, and the two inks they are drawn in.
 *
 * These drawables are generated from the set the website draws, and a generated file is exactly the kind of thing
 * that rots: a converter run against the wrong source, an upstream piece whose contour was dropped, a colour changed
 * in one client. None of that fails to compile, and all of it shows up as a chess board that is subtly not the same
 * as the one in the browser. So the contract is asserted here instead — every piece present, every piece filled, the
 * one contourless piece named, and the colours equal to the website's tokens.
 *
 * It parses the resource XML as data rather than inflating it: a unit test has no Android framework, and what needs
 * checking is the file's content, not the framework's rendering of it.
 */
class ChessPieceArtTest {

    private val drawableDir = File("src/main/res/drawable")

    /**
     * The website's `--color-piece-*` tokens, copied here on purpose.
     *
     * `website/src/styles/globals.css` is the source of truth for what a piece looks like, and a drawable cannot read
     * CSS — so this copy is the only thing that fails when the two clients' colours drift apart.
     */
    private val white = "#FFFDF7"
    private val whiteEdge = "#09121A"
    private val black = "#050B11"
    private val blackEdge = "#F2F3F4"

    /** Piece character to the file the converter writes, one per side and kind. */
    private val pieces = mapOf(
        'K' to "lk", 'Q' to "lq", 'R' to "lr", 'B' to "lb", 'N' to "ln", 'P' to "lp",
        'k' to "dk", 'q' to "dq", 'r' to "dr", 'b' to "db", 'n' to "dn", 'p' to "dp",
    )

    @Test
    fun every_piece_has_artwork() {
        for ((piece, file) in pieces) {
            val drawable = File(drawableDir, "chess_piece_$file.xml")
            assertTrue("missing artwork for '$piece': $drawable", drawable.exists())
            assertNotNull("artwork for '$piece' is not mapped to a drawable", pieceArt(piece))
        }
        // The board draws nothing on an empty square, and an invented fallback would put a pawn on it.
        assertNull(pieceArt(' '))
        assertNull(pieceArt('x'))
        // Twelve pieces, twelve different drawables: two pieces sharing one file would render a knight where a bishop
        // stands, and would pass any test that only counted files.
        assertEquals(12, pieces.values.toSet().size)
    }

    @Test
    fun every_drawable_is_a_45_unit_viewport() {
        for ((piece, file) in pieces) {
            val vector = parse(File(drawableDir, "chess_piece_$file.xml"))
            assertEquals("vector for '$piece'", "vector", vector.tagName)
            assertEquals("viewportWidth for '$piece'", "45", attribute(vector, "viewportWidth"))
            assertEquals("viewportHeight for '$piece'", "45", attribute(vector, "viewportHeight"))
            assertEquals("width for '$piece'", "45dp", attribute(vector, "width"))
            assertEquals("height for '$piece'", "45dp", attribute(vector, "height"))
        }
    }

    @Test
    fun every_piece_is_filled_with_its_side_and_contoured_with_the_other() {
        for ((piece, file) in pieces) {
            val colours = coloursIn(parse(File(drawableDir, "chess_piece_$file.xml")))
            val isWhite = piece.isUpperCase()
            val body = if (isWhite) white else black
            val edge = if (isWhite) whiteEdge else blackEdge

            assertTrue(
                "'$piece' has no body colour ($body) — the square would be drawn with a hole in it",
                body in colours,
            )
            // A white piece is cream on near-black; a dark piece the reverse. The two must never be swapped, which is
            // what a converter that mapped "white" to the first colour it met would produce.
            assertTrue(
                "'$piece' is drawn in the other side's colours: $colours",
                colours.all { it == body || it == edge },
            )
            if (file != "dp") {
                assertTrue("'$piece' has no contour ($edge)", edge in colours)
            }
        }
    }

    @Test
    fun the_dark_pawn_is_the_one_piece_upstream_draws_without_a_contour() {
        // Not an oversight to fix: upstream's dark pawn is a single black path whose stroke is black too, and the
        // website renders it the same way. Adding an edge here would make the phone's set differ from the browser's,
        // which is the failure this port exists to remove. If upstream ever gains an edge, this test asks for it.
        assertEquals(setOf(black), coloursIn(parse(File(drawableDir, "chess_piece_dp.xml"))))
    }

    @Test
    fun the_set_uses_the_website_colours_and_nothing_else() {
        val found = mutableSetOf<String>()
        for (file in pieces.values) {
            found.addAll(coloursIn(parse(File(drawableDir, "chess_piece_$file.xml"))))
        }
        assertEquals(
            "the twelve pieces must be drawn in the website's four tokens",
            setOf(white, whiteEdge, black, blackEdge),
            found,
        )
    }

    private fun parse(file: File): Element {
        assertTrue("missing file: $file", file.exists())
        val factory = DocumentBuilderFactory.newInstance()
        factory.isNamespaceAware = false
        return factory.newDocumentBuilder().parse(file).documentElement
    }

    /** VectorDrawable attributes are namespaced: the node name is `android:fillColor`, so the local part is what matters. */
    private fun attribute(element: Element, name: String): String? {
        val attributes = element.attributes
        for (index in 0 until attributes.length) {
            val node = attributes.item(index)
            if (node.nodeName == name || node.nodeName.endsWith(":$name")) return node.nodeValue
        }
        return null
    }

    /** Every colour a drawn element names, at any depth. */
    private fun coloursIn(element: Element): Set<String> {
        val found = mutableSetOf<String>()
        for (name in listOf("fillColor", "strokeColor")) {
            attribute(element, name)?.let { found.add(it.uppercase()) }
        }
        val children = element.childNodes
        for (index in 0 until children.length) {
            val child = children.item(index)
            if (child is Element) found.addAll(coloursIn(child))
        }
        return found
    }
}
