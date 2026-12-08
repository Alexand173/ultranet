import type { Metadata } from "next";
import { notFound } from "next/navigation";
import GameDetail from "@/components/games/GameDetail";

interface GamePageProps {
  params: Promise<{ gameId: string }>;
}

export const metadata: Metadata = {
  title: "Game | UltraNet",
  description: "A published game on UltraNet: where it runs, its AppChain identity, its ULTRA usage and its verification status.",
};

const GAME_ID_PATTERN = /^[0-9a-f]{32}$/;
const DEFAULT_GAMES_API_ORIGIN = "https://api.ultranetwork.cc";

/**
 * Whether the public catalog actually holds this game.
 *
 * The detail component reads the game in the browser, so without an answer here the route replied `200`
 * to every id — including ids the service reports as `{"code":"not_found"}` — and the missing-game state
 * was a soft 404 that search engines and link checkers read as a working page.
 *
 * Only the service saying so turns the page into a 404. An id that cannot be well formed is one, and so
 * is an explicit 404; every other outcome, including a service that cannot be reached at all, keeps the
 * page: an outage must not turn every published game into a 404.
 */
async function gameExists(gameId: string): Promise<boolean> {
  if (!GAME_ID_PATTERN.test(gameId)) return false;
  const origin = (process.env.GAMES_API_ORIGIN ?? DEFAULT_GAMES_API_ORIGIN).replace(/\/$/, "");
  try {
    const response = await fetch(`${origin}/api/games/explore/${gameId}`, {
      headers: { Accept: "application/json" },
      cache: "no-store",
      signal: AbortSignal.timeout(5000),
    });
    return response.status !== 404;
  } catch {
    return true;
  }
}

export default async function GamePage({ params }: GamePageProps) {
  const { gameId } = await params;
  if (!(await gameExists(gameId))) notFound();
  return (
    <main id="main-content" tabIndex={-1}>
      <GameDetail gameId={gameId} />
    </main>
  );
}
