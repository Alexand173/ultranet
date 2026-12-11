import type { Metadata } from "next";
import MoveWallet from "@/components/wallet/MoveWallet";

export const metadata: Metadata = {
  title: "Move a wallet | UltraNet",
  description:
    "Move an encrypted UltraNet wallet record between www.ultranetwork.cc and ultranetwork.cc. The file is handled in the browser; no recovery phrase is involved.",
  // A utility page for one host migration. It is reachable, and it is not something to index.
  robots: { index: false, follow: false },
};

export default function MoveWalletPage() {
  return (
    <main id="main-content" tabIndex={-1}>
      <MoveWallet />
    </main>
  );
}
