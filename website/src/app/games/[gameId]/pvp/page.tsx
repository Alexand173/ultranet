import type { Metadata } from "next";
import ChessPvpPage from "@/components/games/play/ChessPvpPage";

/**
 * `/games/<listing>/pvp` — the version of Ultra Chess with two wallets on it.
 *
 * Same game, different surface: a match has a code, a stake each and a signed ply per move, which is a page of its
 * own rather than a mode of the solo board. The listing id in the address is what the catalogue knows the game by;
 * a match is filed under the runtime's registry identity, which the page supplies.
 */
export const metadata: Metadata = {
  title: "Ultra Chess — two players",
  description:
    "Play Ultra Chess against another wallet: create a match, share the code, stake 100 base units each, and every move is signed.",
};

export default async function PvpPage({ params }: { params: Promise<{ gameId: string }> }) {
  const { gameId } = await params;
  return <ChessPvpPage gameId={gameId} />;
}
