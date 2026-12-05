import type { Metadata } from "next";
import GamesCatalog from "@/components/games/GamesCatalog";

export const metadata: Metadata = {
  title: "Games | UltraNet",
  description:
    "The UltraNet games catalog: games published by their own owners on their own infrastructure or on UltraNet, with their AppChain and ULTRA usage stated on every listing.",
};

export default function GamesPage() {
  return (
    <main id="main-content" tabIndex={-1}>
      <GamesCatalog />
    </main>
  );
}
