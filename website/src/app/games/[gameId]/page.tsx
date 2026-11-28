import type { Metadata } from "next";
import GameDetail from "@/components/games/GameDetail";

interface GamePageProps {
  params: Promise<{ gameId: string }>;
}

export const metadata: Metadata = {
  title: "Game | UltraNet",
  description: "A published game on UltraNet: where it runs, its AppChain identity, its ULTRA usage and its verification status.",
};

export default async function GamePage({ params }: GamePageProps) {
  const { gameId } = await params;
  return (
    <main id="main-content" tabIndex={-1}>
      <GameDetail gameId={gameId} />
    </main>
  );
}
