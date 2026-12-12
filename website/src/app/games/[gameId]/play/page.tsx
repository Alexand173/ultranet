import type { Metadata } from "next";
import BuiltinGamePlay from "@/components/games/play/BuiltinGamePlay";

export const metadata: Metadata = {
  title: "Play | UltraNet games",
  description: "Play an UltraNet-hosted game in this browser. The board comes from the games service; the server judges every move.",
  // A session page, not an entry point: it is reachable and it is not something to index.
  robots: { index: false, follow: false },
};

interface PlayPageProps {
  params: Promise<{ gameId: string }>;
}

export default async function PlayPage({ params }: PlayPageProps) {
  const { gameId } = await params;
  return (
    <main id="main-content" tabIndex={-1}>
      <BuiltinGamePlay gameId={gameId} />
    </main>
  );
}
