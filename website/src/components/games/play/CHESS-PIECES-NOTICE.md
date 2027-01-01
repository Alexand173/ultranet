# Chess piece artwork — attribution

The six piece silhouettes in `ChessPieces.tsx` are Colin M.L. Burnett's chess set (2008), the standard Staunton
set used by Wikipedia, Lichess and most printed chess literature.

- Source: <https://commons.wikimedia.org/wiki/Category:SVG_chess_pieces> — the files `Chess_{k,q,r,b,n,p}{l,d}t45.svg`
  (`l` for the light pieces, `d` for the dark ones).
- Copyright 2008 Colin M.L. Burnett.
- The set is triple-licensed **GPLv2+ / BSD / CC-BY-SA 3.0**. It is used here under the **BSD** option, which is
  compatible with this repository's license and requires only that this notice travels with the artwork.

## What was changed

Nothing about the geometry. The files are inlined as markup and their two colours are substituted at render time for
the board's tokens — `--color-piece-white`/`--color-piece-black` as the body and their `…-edge` counterparts as the
contour — so a piece reads as its side on either square tone. The `45×45` viewBox is preserved.

If these pieces are ever replaced with artwork of our own, delete this notice with them.
