import type { Metadata } from "next";
import Link from "next/link";
import { ArrowLeft, Cpu, Server } from "lucide-react";

export const metadata: Metadata = {
  title: "Publish a game | UltraNet",
  description:
    "The UltraNet game publishing contract: register a game on your AppChain, choose UltraNet or owner hosting, declare ULTRA usage and publish. Every change is signed by the chain owner.",
};

const OPERATIONS = [
  {
    step: "01",
    title: "Register the game",
    body: "Signed by the current owner of the AppChain it belongs to. The platform generates the game id; it never changes, and a name is only a label.",
    call: "POST /api/games/catalog",
  },
  {
    step: "02",
    title: "Declare where it runs",
    body: "UltraNet-hosted, or owner-hosted with an https endpoint on a public domain. This is also where the genre and the intended ULTRA usage are declared.",
    call: "POST /api/games/catalog/{game_id}/deployment",
  },
  {
    step: "03",
    title: "Publish it",
    body: "Publication is what puts a game in the catalog. It is refused with the reason when the game could not honestly be offered as playable.",
    call: "POST /api/games/catalog/{game_id}/publish",
  },
];

const REFUSALS = [
  ["A game that declares any ULTRA usage", "Cannot be published until a deterministic verifier is approved for it. Its own server's word is never enough."],
  ["An owner-hosted game without an endpoint", "Cannot be published, and cannot be configured while published."],
  ["A loopback, private or IP-literal endpoint", "Refused: the endpoint is where players are sent, and where the platform may check availability."],
  ["A request signed by anyone else", "Refused with 403. Authority is the current owner of the chain, read from the ledger on every action."],
  ["A replayed signed request", "Refused. Every accepted action is recorded by digest, unique, in the same transaction as the change."],
];

export default function GamesDevelopersPage() {
  return (
    <main id="main-content" tabIndex={-1} className="mx-auto w-full max-w-5xl px-6 pb-24 pt-28">
      <Link href="/games" className="inline-flex items-center gap-2 font-mono text-[11px] uppercase tracking-[0.16em] text-platinum-muted hover:text-cyan-glow">
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden="true" /> All games
      </Link>

      <header className="mt-6 border-b border-platinum/10 pb-8">
        <p className="font-mono text-[11px] uppercase tracking-[0.28em] text-cyan-glow">APPS_// PUBLISHING</p>
        <h1 className="mt-3 font-space-grotesk text-4xl font-bold uppercase tracking-tight text-platinum sm:text-5xl">
          Publish a game on UltraNet
        </h1>
        <p className="mt-4 max-w-3xl text-base leading-7 text-platinum/70">
          You keep your game and your infrastructure. UltraNet supplies the catalog, the wallet identity, the
          AppChain your game is registered on, and the verification and reward machinery. Both hosting models
          are first class, and both are administered by you — the chain owner — not by us.
        </p>
      </header>

      <section aria-labelledby="hosting-models" className="mt-10">
        <h2 id="hosting-models" className="font-space-grotesk text-lg font-bold uppercase tracking-[0.16em] text-platinum">
          Two hosting models
        </h2>
        <div className="mt-5 grid gap-4 md:grid-cols-2">
          <article className="border border-platinum/10 bg-ink-black/70 p-5">
            <h3 className="flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.18em] text-cyan-glow">
              <Cpu className="h-3.5 w-3.5" aria-hidden="true" /> UltraNet-hosted
            </h3>
            <p className="mt-3 text-sm leading-6 text-platinum/75">
              The game runs on infrastructure UltraNet operates, against your AppChain. You still own the
              registration, you still sign every change, and you can withdraw it at any time.
            </p>
            <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
              hosting_model = &quot;ultranet_hosted&quot; · takes no endpoint
            </p>
          </article>
          <article className="border border-platinum/10 bg-ink-black/70 p-5">
            <h3 className="flex items-center gap-2 font-mono text-[10px] uppercase tracking-[0.18em] text-cyan-glow">
              <Server className="h-3.5 w-3.5" aria-hidden="true" /> Owner-hosted
            </h3>
            <p className="mt-3 text-sm leading-6 text-platinum/75">
              Your server, your cloud or your provider. You register one https endpoint on a public domain;
              players are sent there, and UltraNet never holds your credentials.
            </p>
            <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
              hosting_model = &quot;owner_hosted&quot; · endpoint required
            </p>
          </article>
        </div>
      </section>

      <section aria-labelledby="steps" className="mt-12">
        <h2 id="steps" className="font-space-grotesk text-lg font-bold uppercase tracking-[0.16em] text-platinum">
          Three signed operations
        </h2>
        <ol className="mt-5 space-y-3">
          {OPERATIONS.map((operation) => (
            <li key={operation.step} className="flex flex-col gap-3 border border-platinum/10 bg-ink-black/70 p-5 sm:flex-row sm:gap-6">
              <span className="font-space-grotesk text-2xl font-bold text-cyan-glow/40">{operation.step}</span>
              <div className="min-w-0 flex-1">
                <h3 className="font-space-grotesk text-base font-bold uppercase tracking-[0.08em] text-platinum">{operation.title}</h3>
                <p className="mt-2 text-sm leading-6 text-platinum/70">{operation.body}</p>
                <p className="mt-3 break-all font-mono text-[10px] text-cyan-glow/70">{operation.call}</p>
              </div>
            </li>
          ))}
        </ol>
        <p className="mt-4 text-sm leading-6 text-platinum/60">
          There is deliberately no signing form on this site. A key that can administer a game is the same key
          that owns the chain, and it belongs in your wallet, not in a web page. Sign with the UltraNet wallet
          and submit the signed request; the service verifies it against the ledger before anything changes.
        </p>
      </section>

      <section aria-labelledby="digest" className="mt-12">
        <h2 id="digest" className="font-space-grotesk text-lg font-bold uppercase tracking-[0.16em] text-platinum">
          What you sign
        </h2>
        <p className="mt-3 max-w-3xl text-sm leading-6 text-platinum/70">
          A digest over the exact final values, plus a fresh nonce and the current timestamp. The service
          recomputes it from the request body, so a change to any covered field invalidates the signature.
        </p>
        <pre className="mt-4 overflow-x-auto border border-platinum/10 bg-ink-black/80 p-4 font-mono text-[10px] leading-5 text-platinum/70">
{`configure:
SHA3-256("UltraNet/game-admin/v2"
         || lp("configure") || u32le(chain_id) || lp(game_id)
         || lp(hosting_model) || lp(endpoint) || lp(category) || lp(token_model)
         || lp("") || lp(nonce) || u64le(timestamp))

publish:
SHA3-256("UltraNet/game-admin/v2"
         || lp("publish") || u32le(chain_id) || lp(game_id)
         || lp("") || lp("") || lp("") || lp("")
         || lp("true" | "false") || lp(nonce) || u64le(timestamp))

lp(x) = u32le(len) || bytes      nonce = 16-64 lowercase hex      timestamp = within 300 s`}
        </pre>
        <p className="mt-3 font-mono text-[10px] leading-5 text-platinum-muted">
          category ∈ action · puzzle · board · strategy · sports · racing · card · casual · other
          <br />
          token_model ∈ none · entry · reward · entry_and_reward
        </p>
      </section>

      <section aria-labelledby="refusals" className="mt-12">
        <h2 id="refusals" className="font-space-grotesk text-lg font-bold uppercase tracking-[0.16em] text-platinum">
          What the platform refuses
        </h2>
        <div className="mt-5 overflow-x-auto border border-platinum/10">
          <table className="w-full min-w-[36rem] border-collapse text-left">
            <thead>
              <tr className="border-b border-platinum/10 bg-platinum/[0.02]">
                <th scope="col" className="px-4 py-3 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">Case</th>
                <th scope="col" className="px-4 py-3 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted">Rule</th>
              </tr>
            </thead>
            <tbody>
              {REFUSALS.map(([rule, reason]) => (
                <tr key={rule} className="border-b border-platinum/10 last:border-0">
                  <th scope="row" className="px-4 py-3 align-top text-sm font-normal text-platinum/85">{rule}</th>
                  <td className="px-4 py-3 align-top text-sm leading-6 text-platinum/65">{reason}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      <section aria-labelledby="not-yet" className="mt-12 border border-amber-400/25 bg-amber-400/[0.05] p-5">
        <h2 id="not-yet" className="font-mono text-[10px] uppercase tracking-[0.18em] text-amber-300">
          Not open yet
        </h2>
        <ul className="mt-3 space-y-2 text-sm leading-6 text-platinum/75">
          <li>Entry payments and catalog rewards are configured by model but not enabled on this deployment.</li>
          <li>A verifier must be approved for a game before it can declare — or earn — any ULTRA.</li>
          <li>The UltraNet-hosted runtime is not open: the catalog lists hosted games without launching them.</li>
        </ul>
      </section>
    </main>
  );
}
