"use client";

/**
 * The browser half of consent: putting the container in the document, and
 * taking it back out.
 *
 * Everything here is a side effect on `window` or `document`, which is why the
 * decisions themselves live in `@/lib/consent` where a node-environment test
 * can reach them.
 */

import {
  GA_MEASUREMENT_ID,
  GTM_SCRIPT_ID,
  analyticsCookiePurgeCommands,
  consentUpdateCommand,
  gtmBootstrapScript,
} from "@/lib/consent";

/**
 * `window` as the consent code needs it: `dataLayer` plus the `ga-disable-…`
 * flag, which no DOM lib declares.
 */
interface AnalyticsWindow {
  dataLayer?: unknown[];
  [key: string]: unknown;
}

/**
 * Appends the container, with its consent default already pushed.
 *
 * Idempotent: the script carries `GTM_SCRIPT_ID`, so a second render of the
 * provider — a remount, a route transition, a React strict-mode double effect —
 * cannot load the container twice and double every hit.
 */
export function injectGoogleTagManager(): boolean {
  if (typeof document === "undefined" || typeof window === "undefined") return false;
  if (document.getElementById(GTM_SCRIPT_ID)) return false;

  const w = window as unknown as AnalyticsWindow;
  w.dataLayer = w.dataLayer ?? [];

  const script = document.createElement("script");
  script.id = GTM_SCRIPT_ID;
  script.textContent = gtmBootstrapScript();
  document.head.appendChild(script);

  return true;
}

/**
 * Stops future analytics and removes what the previous choice wrote.
 *
 * Three separate things, because each covers a case the others do not:
 *   - `consent update` moves the container's own state to denied, which is
 *     what consent-aware tags check;
 *   - `ga-disable-G-…` is Google's client-side kill switch, and it stops hits
 *     even from a tag that ignores consent — `consent update` alone would not;
 *   - expiring the cookies removes the identifiers already handed out.
 *
 * The caller reloads afterwards: a container that is already running cannot be
 * unloaded from the same document, so the reload is what actually drops it.
 */
export function stopAnalyticsAndPurgeCookies(): void {
  if (typeof window === "undefined" || typeof document === "undefined") return;

  const w = window as unknown as AnalyticsWindow;
  w.dataLayer = w.dataLayer ?? [];
  w.dataLayer.push(consentUpdateCommand("denied"));

  const killSwitch = `ga-disable-${GA_MEASUREMENT_ID}`;
  w[killSwitch] = true;

  for (const command of analyticsCookiePurgeCommands(window.location.hostname)) {
    document.cookie = command;
  }
}

/** Cookies this page can see, for the repeatable check and for diagnostics. */
export function analyticsCookiesPresent(): string[] {
  if (typeof document === "undefined") return [];
  return document.cookie
    .split(";")
    .map((entry) => entry.trim().split("=")[0])
    .filter((name) => name === "_ga" || name.startsWith("_ga_") || name === "_gid" || name === "_gat");
}
