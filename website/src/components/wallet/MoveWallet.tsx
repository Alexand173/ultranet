"use client";

import { AlertTriangle, Check, Download, Loader2, Upload } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { StoredWallet } from "@/lib/wallet-crypto";
import { importStoredWallet, loadStoredWallet } from "@/lib/wallet-storage";
import {
  exportWalletTransfer,
  importDecision,
  parseWalletTransfer,
  walletTransferFileName,
  type ImportRefusal,
} from "@/lib/wallet-transfer";

/**
 * The one page that has to exist on both origins during the move from www to the apex.
 *
 * `https://www.ultranetwork.cc` and `https://ultranetwork.cc` are separate origins, and a browser shares no
 * storage between them. That is why this page does not "migrate" anything by itself: it exports the record held
 * where it is running, and imports a file the visitor carries. Nothing here talks to the network, and nothing
 * here asks for a recovery phrase — the file holds the record that is already encrypted, and the password is
 * only asked for where that record is unlocked.
 */

const CANONICAL_ORIGIN = "https://ultranetwork.cc";
const CANONICAL_HOST = "ultranetwork.cc";

type Reading =
  | { kind: "reading" }
  | { kind: "empty" }
  | { kind: "found"; wallet: StoredWallet }
  | { kind: "error"; message: string };

const REFUSAL_TEXT: Record<ImportRefusal, string> = {
  "not-json": "That file is not readable JSON, so it is not an UltraNet wallet transfer.",
  "not-a-transfer": "That file is not an UltraNet wallet transfer file.",
  "unsupported-version": "That file was written by a newer version of this site, which this build cannot read.",
  "malformed-wallet": "The wallet record inside that file is damaged: its address, public key or encryption metadata does not have the shape this build accepts.",
  "address-mismatch": "The address in that file does not match the public key beside it, so the file has been edited or corrupted. Nothing was imported.",
};

function shorten(address: string): string {
  return `${address.slice(0, 14)}…${address.slice(-8)}`;
}

export default function MoveWallet() {
  const [origin, setOrigin] = useState<string>("");
  const [reading, setReading] = useState<Reading>({ kind: "reading" });
  const [result, setResult] = useState<{ tone: "ok" | "error"; message: string } | null>(null);
  const [busy, setBusy] = useState<"export" | "import" | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const resultRef = useRef<HTMLParagraphElement>(null);

  const reread = useCallback(async () => {
    try {
      const wallet = await loadStoredWallet();
      setReading(wallet ? { kind: "found", wallet } : { kind: "empty" });
    } catch (error) {
      setReading({
        kind: "error",
        message: error instanceof Error ? error.message : "This browser's wallet storage could not be read.",
      });
    }
  }, []);

  useEffect(() => {
    setOrigin(window.location.origin);
    void reread();
  }, [reread]);

  const onApex = origin === CANONICAL_ORIGIN;

  const download = () => {
    if (reading.kind !== "found") return;
    setBusy("export");
    setResult(null);
    try {
      const exportedAt = Date.now();
      const text = exportWalletTransfer(reading.wallet, origin, exportedAt);
      const blob = new Blob([text], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = walletTransferFileName(reading.wallet.address, exportedAt);
      link.rel = "noopener";
      document.body.appendChild(link);
      link.click();
      link.remove();
      // Safari reads the blob after the click returns, so the URL is released on the next task rather than now.
      window.setTimeout(() => URL.revokeObjectURL(url), 0);
      setResult({
        tone: "ok",
        message: `Downloaded the encrypted record for ${shorten(reading.wallet.address)}. Open ${CANONICAL_HOST} on the same device and import that file there.`,
      });
    } catch (error) {
      setResult({
        tone: "error",
        message: error instanceof Error ? error.message : "The file could not be prepared.",
      });
    } finally {
      setBusy(null);
    }
  };

  const importFile = async (file: File) => {
    setBusy("import");
    setResult(null);
    try {
      const parsed = parseWalletTransfer(await file.text());
      if (!parsed.ok) {
        setResult({ tone: "error", message: REFUSAL_TEXT[parsed.reason] });
        return;
      }
      const existing = await loadStoredWallet();
      const decision = importDecision(existing, parsed.transfer.wallet);
      if (decision.kind === "refuse-different") {
        setResult({
          tone: "error",
          message:
            `This browser already holds ${shorten(decision.existing)}, and the file holds ${shorten(decision.incoming)}. ` +
            "A wallet is never replaced by an import — that one can only come back from its own recovery phrase — so nothing was changed.",
        });
        return;
      }
      const outcome = await importStoredWallet(parsed.transfer.wallet);
      await reread();
      setResult({
        tone: "ok",
        message:
          outcome === "already-present"
            ? `${shorten(parsed.transfer.wallet.address)} is already stored in this browser. Nothing was overwritten.`
            : `Imported ${shorten(parsed.transfer.wallet.address)}. Unlock it with its own password on Send Ultra to prove the key, then delete the file.`,
      });
    } catch (error) {
      setResult({
        tone: "error",
        message: error instanceof Error ? error.message : "That file could not be imported.",
      });
    } finally {
      setBusy(null);
      if (fileInput.current) fileInput.current.value = "";
    }
  };

  useEffect(() => {
    if (result) resultRef.current?.focus();
  }, [result]);

  const primaryButton =
    "inline-flex min-h-11 items-center justify-center gap-2 bg-cyan-glow px-6 py-4 font-mono text-xs font-black uppercase tracking-[0.16em] text-ink-black transition-colors hover:bg-platinum focus:outline-none focus:ring-2 focus:ring-cyan-glow focus:ring-offset-2 focus:ring-offset-ink-black disabled:cursor-wait disabled:opacity-50";

  return (
    <section className="relative z-10 mx-auto max-w-5xl px-6 py-12 md:px-10 lg:px-12 lg:py-20" aria-labelledby="move-wallet-title">
      <div className="mb-8 border-b border-platinum/15 pb-8">
        <p className="font-mono text-xs uppercase tracking-[0.24em] text-cyan-glow">
          WALLET // {onApex ? "IMPORT_FROM_WWW" : "MOVE_TO_APEX"}
        </p>
        <h1 id="move-wallet-title" className="mt-4 font-space-grotesk text-3xl font-bold uppercase tracking-tight text-platinum sm:text-5xl">
          {onApex ? "Import a wallet held on www" : "Move this wallet to ultranetwork.cc"}
        </h1>
        <p className="mt-4 max-w-2xl text-sm leading-7 text-platinum/60">
          A browser keeps <code className="font-mono text-[12px] text-platinum">www.ultranetwork.cc</code> and{" "}
          <code className="font-mono text-[12px] text-platinum">ultranetwork.cc</code> apart: separate storage, separate
          wallet. The file below carries the encrypted record between them. Your recovery phrase is never needed, sent
          or stored in it.
        </p>
      </div>

      <div className="grid gap-6 lg:grid-cols-2">
        <div className="border border-platinum/15 bg-platinum/[0.02] p-6">
          <p className="font-mono text-[10px] uppercase tracking-[0.18em] text-cyan-glow">On this address</p>
          <p className="mt-3 font-mono text-xs break-all text-platinum/70">{origin || "reading the address…"}</p>

          {reading.kind === "reading" && (
            <p className="mt-5 flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">
              <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden="true" /> Reading the local wallet
            </p>
          )}

          {reading.kind === "empty" && (
            <p className="mt-5 text-sm leading-7 text-platinum/60">
              No wallet is stored on this address. Nothing to export here.
              {!onApex && " If you kept a wallet on www, open this page on www to download it."}
            </p>
          )}

          {reading.kind === "error" && (
            <p role="alert" className="mt-5 border border-red-300/40 bg-red-300/10 px-4 py-3 font-mono text-xs leading-6 text-red-200">
              {reading.message}
            </p>
          )}

          {reading.kind === "found" && (
            <>
              <dl className="mt-5 space-y-2 font-mono text-xs text-platinum/70">
                <div className="flex justify-between gap-4">
                  <dt className="text-platinum-muted">Address</dt>
                  <dd className="text-right break-all text-platinum">{shorten(reading.wallet.address)}</dd>
                </div>
                <div className="flex justify-between gap-4">
                  <dt className="text-platinum-muted">Recorded</dt>
                  <dd>{new Date(reading.wallet.createdAt).toLocaleDateString("en-GB")}</dd>
                </div>
              </dl>
              <button type="button" onClick={download} disabled={busy !== null} className={`${primaryButton} mt-6 w-full`}>
                {busy === "export" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden="true" /> : <Download className="h-4 w-4" aria-hidden="true" />}
                Download encrypted record
              </button>
              <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
                The file holds the key encrypted under your wallet password. It cannot be opened without that password,
                and it should be deleted once the wallet is imported on the other address.
              </p>
            </>
          )}
        </div>

        <div className="border border-platinum/15 bg-platinum/[0.02] p-6">
          <p className="font-mono text-[10px] uppercase tracking-[0.18em] text-cyan-glow">Import a transfer file</p>
          <p className="mt-3 text-sm leading-7 text-platinum/60">
            Choose the <code className="font-mono text-[12px] text-platinum">ultranet-wallet-….json</code> file exported
            on the other address.
          </p>

          <label htmlFor="wallet-transfer-file" className="mt-5 block font-mono text-[10px] uppercase tracking-[0.16em] text-platinum/60">
            Wallet transfer file
          </label>
          <input
            ref={fileInput}
            id="wallet-transfer-file"
            type="file"
            accept="application/json,.json"
            disabled={busy !== null}
            onChange={(event) => {
              const file = event.target.files?.[0];
              if (file) void importFile(file);
            }}
            className="mt-2 block w-full cursor-pointer border border-platinum/15 bg-platinum/[0.03] p-3 font-mono text-xs text-platinum file:mr-3 file:border-0 file:bg-cyan-glow file:px-3 file:py-2 file:font-mono file:text-[10px] file:font-bold file:uppercase file:tracking-[0.14em] file:text-ink-black focus:outline-none focus:ring-2 focus:ring-cyan-glow"
          />
          <p className="mt-3 flex items-start gap-2 font-mono text-[10px] leading-5 text-platinum-muted">
            <Upload className="mt-0.5 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
            An existing wallet in this browser is never replaced. Import is refused when the address in the file is not
            the one already stored here.
          </p>
        </div>
      </div>

      {result && (
        <p
          ref={resultRef}
          tabIndex={-1}
          role={result.tone === "error" ? "alert" : "status"}
          aria-live={result.tone === "error" ? "assertive" : "polite"}
          className={`mt-6 flex items-start gap-3 border px-4 py-3 font-mono text-xs leading-6 focus:outline-none ${
            result.tone === "error"
              ? "border-red-300/40 bg-red-300/10 text-red-200"
              : "border-emerald-300/30 bg-emerald-300/[0.06] text-emerald-200"
          }`}
        >
          {result.tone === "error" ? (
            <AlertTriangle className="mt-1 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          ) : (
            <Check className="mt-1 h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          )}
          <span>{result.message}</span>
        </p>
      )}

      <p className="mt-8 flex max-w-3xl items-start gap-3 font-mono text-[10px] leading-6 text-platinum-muted">
        <AlertTriangle className="mt-1 h-3.5 w-3.5 shrink-0 text-amber-200" aria-hidden="true" />
        UltraNet never receives your recovery phrase, your password or the file. The import is checked locally: the
        address must be the hash of the public key in the file, and the key itself is proved again when you unlock the
        wallet with its password.
      </p>
    </section>
  );
}
