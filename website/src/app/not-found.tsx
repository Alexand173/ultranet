import Link from "next/link";

/**
 * The page every broken link and mistyped address lands on.
 *
 * Next's default 404 renders no `<main>`, so the accessibility scan reports `landmark-one-main`, three
 * `region` failures and a broken `skip-link` on it — the layout's skip link points at `#main-content`,
 * which the default page never renders, and its copy sits outside any landmark. This page renders the
 * same landmark and id every other page does, so the skip link resolves and the copy is inside a
 * landmark.
 */
export default function NotFound() {
  return (
    <main id="main-content" tabIndex={-1} className="mx-auto w-full max-w-3xl px-4 pb-24 pt-24 sm:px-6 sm:pt-28">
      <p className="font-mono text-[11px] uppercase tracking-[0.28em] text-cyan-glow">404_// NOT FOUND</p>
      <h1 className="mt-3 font-space-grotesk text-4xl font-bold uppercase tracking-tight text-platinum sm:text-5xl">
        This page does not exist
      </h1>
      <p className="mt-4 max-w-2xl text-base leading-7 text-platinum/70">
        The address may be mistyped, or the page may have been removed. Nothing on the network changed, and no
        transaction was sent.
      </p>
      <div className="mt-8 flex flex-wrap gap-3">
        <Link
          href="/"
          className="inline-flex min-h-11 items-center justify-center border border-cyan-glow bg-cyan-glow/10 px-5 font-mono text-[10px] font-bold uppercase tracking-[0.14em] text-cyan-glow transition-colors hover:bg-cyan-glow/20 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-glow"
        >
          Back to the dashboard
        </Link>
        <Link
          href="/games"
          className="inline-flex min-h-11 items-center justify-center border border-platinum/15 px-5 font-mono text-[10px] font-bold uppercase tracking-[0.14em] text-platinum/70 transition-colors hover:border-platinum/40 hover:text-platinum focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-cyan-glow"
        >
          Browse the Games store
        </Link>
      </div>
    </main>
  );
}
