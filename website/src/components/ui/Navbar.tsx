"use client";

import Link from "next/link";
import { motion } from "framer-motion";
import { Menu, X } from "lucide-react";
import { usePathname } from "next/navigation";
import { useState } from "react";
import { EXPLORER_URL, SEND_ULTRA_PATH } from "@/lib/links";

const NAV_LINKS = [
  { name: "LEARN", href: "/learn" },
  { name: "GAMES", href: "/games" },
  { name: "DOCS", href: "/docs" },
  { name: "EXPLORER", href: EXPLORER_URL },
  { name: "WHITEPAPER", href: "/docs/whitepaper" },
  { name: "DOWNLOAD_NODE", href: "/download" },
  { name: "VALIDATOR", href: "/validator" },
  { name: "ULTRAVERSE", href: "/ultraverse" },
  { name: "SEND ULTRA", href: SEND_ULTRA_PATH },
  { name: "JOIN_SWARM", href: "/#swarm" },
];

export default function Navbar() {
  const pathname = usePathname();
  const [isOpen, setIsOpen] = useState(false);

  if (pathname === "/login" || pathname === "/ultraverse" || pathname.startsWith("/operator") || pathname.startsWith("/appchains")) return null;

  return (
    <nav className="fixed top-0 left-0 right-0 z-50 bg-ink-black/80 backdrop-blur-md border-b border-platinum/10">
      <div className="max-w-7xl mx-auto px-6 h-20 flex items-center justify-between">
        <Link href="/" className="flex items-center gap-3 group">
          <div className="w-10 h-10 bg-cyan-glow flex items-center justify-center font-black text-ink-black rounded-sm shadow-[0_0_15px_rgba(15,255,255,0.4)] group-hover:scale-110 transition-transform">
            UN
          </div>
          <div className="flex flex-col">
            <span className="font-bold text-lg tracking-tighter leading-none">ULTRANET</span>
            <span className="text-[10px] text-platinum-muted font-mono tracking-widest leading-none mt-1 uppercase">Sovereign_OS</span>
          </div>
        </Link>

        {/* Desktop Nav.
            The nine labels plus the vault button needed 1331px at the original
            spacing, but the row only offers 1232px inside max-w-7xl, so from
            1024px the cluster was clipped by body overflow-x:hidden — the CTA
            was unreachable at 100% zoom and only appeared when zooming out.
            Narrower tracking and gaps keep it inside the row from xl, and the
            full spacing returns at 2xl.

            Measured after GAMES made it ten labels: at gap-6 the row measured
            1285px inside a 1280px viewport, so VAULT_LOGIN was clipped by 5px
            again. gap-5 holds 1245px, and the original 24px gap no longer fits
            even in the widest container (1285px into 1280px), so the narrower
            gap is now the only one — not a 2xl override that re-breaks it. */}
        <div className="hidden xl:flex min-w-0 items-center gap-5">
          {NAV_LINKS.map((link) => (
            <Link 
              key={link.name} 
              href={link.href}
              className="whitespace-nowrap text-xs font-bold tracking-[0.1em] text-platinum/60 hover:text-cyan-glow transition-colors"
            >
              {link.name}
            </Link>
          ))}
          <Link href="/login" className="whitespace-nowrap px-5 py-2 border border-cyan-glow text-cyan-glow text-xs font-black uppercase tracking-[0.1em] hover:bg-cyan-glow hover:text-ink-black transition-all shadow-[inset_0_0_10px_rgba(15,255,255,0)] hover:shadow-[inset_0_0_20px_rgba(15,255,255,0.5)]">
            VAULT_LOGIN
          </Link>
        </div>

        {/* Mobile Toggle */}
        <button
          type="button"
          className="xl:hidden text-platinum"
          onClick={() => setIsOpen(!isOpen)}
          aria-label={isOpen ? "Close navigation menu" : "Open navigation menu"}
          aria-expanded={isOpen}
          aria-controls="mobile-navigation"
        >
          {isOpen ? <X aria-hidden="true" /> : <Menu aria-hidden="true" />}
        </button>
      </div>

      {/* Mobile Menu */}
      {isOpen && (
        <motion.div
          id="mobile-navigation"
          role="region"
          aria-label="Mobile navigation"
          initial={{ opacity: 0, y: -20 }}
          animate={{ opacity: 1, y: 0 }}
          className="xl:hidden absolute top-20 left-0 right-0 bg-ink-black border-b border-platinum/10 p-8 flex flex-col gap-6"
        >
          {NAV_LINKS.map((link) => (
            <Link 
              key={link.name} 
              href={link.href}
              onClick={() => setIsOpen(false)}
              className="text-sm font-bold tracking-widest text-platinum/60"
            >
              {link.name}
            </Link>
          ))}
          <Link href="/login" onClick={() => setIsOpen(false)} className="block w-full py-4 bg-cyan-glow text-center text-ink-black font-black uppercase tracking-widest">
            VAULT_LOGIN
          </Link>
        </motion.div>
      )}
    </nav>
  );
}
