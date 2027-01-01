# Chess piece artwork — attribution (Android)

The twelve VectorDrawables in `app/src/main/res/drawable/chess_piece_*.xml` are Colin M.L. Burnett's chess set (2008),
the standard Staunton set used by Wikipedia, Lichess and most printed chess literature.

- Source: <https://commons.wikimedia.org/wiki/Category:SVG_chess_pieces> — the files `Chess_{k,q,r,b,n,p}{l,d}t45.svg`
  (`l` for the light pieces, `d` for the dark ones).
- Copyright 2008 Colin M.L. Burnett.
- The set is triple-licensed **GPLv2+ / BSD / CC-BY-SA 3.0**. It is used here under the **BSD** option, which is
  compatible with this repository's license and requires only that this notice travels with the artwork.
- The same artwork is drawn on the website; its copy of this notice is
  `website/src/components/games/play/CHESS-PIECES-NOTICE.md`.

## What was changed

Nothing about the geometry. `scripts/chess-pieces-to-vectordrawable.py` converts each upstream SVG into a
VectorDrawable — inheriting `fill`/`stroke` down the tree, reading `style` as well as attributes, and expressing each
transform as group attributes — and writes the two source tints as the website's four tokens (`#FFFDF7` and
`#09121A` for a white piece, `#050B11` and `#F2F3F4` for a black one). The `45×45` viewport is preserved, so a piece
covers the same fraction of a square as it does in a browser.

Colours are inlined rather than referenced as `@color/…`: this module's `minSdk` is 23 and Gradle rasterises any
vector that uses a feature newer than that (`fillType="evenOdd"` is API 24), and rasterisation cannot resolve a
resource reference. `ChessPieceArtTest` pins the four values to the website's tokens.

If these pieces are ever replaced with artwork of our own, delete this notice with them.
