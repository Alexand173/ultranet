/**
 * Analytics consent, as data rather than as components.
 *
 * Everything here is pure so it can be judged in Vitest's node environment:
 * the storage round trip, the command shapes GTM reads from `dataLayer`, and
 * the cookie purge list. The browser side effects live in
 * `@/components/consent/analytics`, which cannot be tested without a DOM.
 *
 * The model is "basic": the container is not in the document at all until
 * analytics is granted, so nothing has to be retro-actively denied. Consent
 * Mode is still declared, because a container that is later allowed to load
 * must not guess the state for the tags inside it.
 */

export const CONSENT_STORAGE_KEY = "ultranet.consent.v1";

/** Fired on window with the new choice as `detail`, so every consumer agrees. */
export const CONSENT_EVENT = "ultranet:consent";

export const GTM_CONTAINER_ID = "GTM-PWLB4BJW";
export const GA_MEASUREMENT_ID = "G-Z9NSM3G0W4";

/**
 * The container id is the script's DOM id, so a second injection is detectable.
 */
export const GTM_SCRIPT_ID = "gtm-consent-gate";

/**
 * Cookies GA4 and the GTM container itself can write. `_ga_<suffix>` and
 * `_dc_gtm_<container>` are named literally because they cannot be enumerated
 * reliably: a name written by a pointer suffix on one build must stay removable
 * by a later one.
 *
 * The two `LEGACY` names are here on purpose. The build before the consent gate
 * shipped container `GTM-TVFS4JHT` with property `G-273SCHNZY2`, and those
 * cookies are already on visitors' devices for two years. A withdrawal has to be
 * able to remove them even though this build never writes them — otherwise
 * "withdraw your consent" would quietly leave the older identifiers behind.
 */
export const GA_COOKIE_NAMES: readonly string[] = [
  "_ga",
  `_ga_${GA_MEASUREMENT_ID.replace(/^G-/, "")}`,
  "_gid",
  "_gat",
  `_dc_gtm_${GTM_CONTAINER_ID}`,
  // LEGACY: pre-consent-gate container and property.
  "_ga_273SCHNZY2",
  "_dc_gtm_GTM-TVFS4JHT",
];

export type ConsentChoice = "granted" | "denied";

/** The command array shape GTM reads from `dataLayer`. */
export type DataLayerCommand = readonly unknown[];

/**
 * Consent Mode state, as Google's interface expects it.
 *
 * Ads signals stay denied in both directions: this site runs no advertising,
 * so granting them would be a claim the container cannot back.
 */
export interface ConsentSignals {
  readonly ad_storage: "granted" | "denied";
  readonly ad_user_data: "granted" | "denied";
  readonly ad_personalization: "granted" | "denied";
  readonly analytics_storage: "granted" | "denied";
  readonly functionality_storage: "granted" | "denied";
  readonly security_storage: "granted" | "denied";
}

/**
 * Reads a stored choice, treating anything unrecognised as "no decision".
 * A corrupt or hand-edited value must never read as consent.
 */
export function parseConsent(raw: string | null | undefined): ConsentChoice | null {
  return raw === "granted" || raw === "denied" ? raw : null;
}

export interface ConsentReader {
  getItem(key: string): string | null;
}

export interface ConsentWriter {
  setItem(key: string, value: string): void;
}

/** `null` when storage is unavailable or throws, which means "no decision". */
export function readConsent(storage: ConsentReader | null | undefined): ConsentChoice | null {
  if (!storage) return null;
  try {
    return parseConsent(storage.getItem(CONSENT_STORAGE_KEY));
  } catch {
    return null;
  }
}

/** Returns whether the choice could be persisted; a blocked store is not fatal. */
export function writeConsent(
  storage: ConsentWriter | null | undefined,
  choice: ConsentChoice,
): boolean {
  if (!storage) return false;
  try {
    storage.setItem(CONSENT_STORAGE_KEY, choice);
    return true;
  } catch {
    return false;
  }
}

/**
 * The apex of a host name, for the domain-scoped half of a cookie purge.
 * `www.ultranetwork.cc` and `ultranetwork.cc` share `.ultranetwork.cc`.
 */
export function apexHostname(hostname: string): string {
  const labels = hostname.toLowerCase().split(".").filter(Boolean);
  if (labels.length <= 2) return labels.join(".");
  return labels.slice(-2).join(".");
}

/**
 * `document.cookie` assignments that expire GA's cookies in every place they
 * can have been written: host-only, the exact host, and the apex domain.
 *
 * Host-only expires first, because a `domain=` attribute cannot address a
 * cookie that was written without one.
 */
export function analyticsCookiePurgeCommands(hostname: string): string[] {
  const apex = apexHostname(hostname);
  const domains = hostname === apex ? [hostname] : [hostname, apex];
  const commands: string[] = [];

  for (const name of GA_COOKIE_NAMES) {
    commands.push(`${name}=; Max-Age=0; Path=/`);
    commands.push(`${name}=; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/`);
    for (const domain of domains) {
      commands.push(`${name}=; Max-Age=0; Path=/; Domain=${domain}`);
      commands.push(
        `${name}=; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/; Domain=${domain}`,
      );
    }
  }

  return commands;
}

export function consentSignals(analytics: ConsentChoice): ConsentSignals {
  return {
    ad_storage: "denied",
    ad_user_data: "denied",
    ad_personalization: "denied",
    analytics_storage: analytics,
    functionality_storage: "granted",
    security_storage: "granted",
  };
}

/** `gtag('consent', 'default', …)` as a `dataLayer` entry. */
export function consentDefaultCommand(analytics: ConsentChoice): DataLayerCommand {
  return ["consent", "default", consentSignals(analytics)];
}

/** `gtag('consent', 'update', …)` as a `dataLayer` entry. */
export function consentUpdateCommand(analytics: ConsentChoice): DataLayerCommand {
  return ["consent", "update", consentSignals(analytics)];
}

/**
 * The whole load, as one script body: the consent default is pushed and only
 * then is the container appended. Keeping it in a single string is what makes
 * the order a property of execution instead of a property of `next/script`
 * scheduling, which does not promise an order between two injected scripts.
 *
 * Exported so a test can assert the ordering against the string itself.
 */
export function gtmBootstrapScript(): string {
  const signals = JSON.stringify(consentSignals("granted"));
  return [
    "window.dataLayer = window.dataLayer || [];",
    "function gtag(){ window.dataLayer.push(arguments); }",
    `gtag('consent', 'default', ${signals});`,
    "(function(w,d,s,l,i){w[l]=w[l]||[];w[l].push({'gtm.start':new Date().getTime(),event:'gtm.js'});",
    "var f=d.getElementsByTagName(s)[0],j=d.createElement(s),dl=l!='dataLayer'?'&l='+l:'';",
    "j.async=true;j.src='https://www.googletagmanager.com/gtm.js?id='+i+dl;f.parentNode.insertBefore(j,f);",
    `})(window,document,'script','dataLayer','${GTM_CONTAINER_ID}');`,
  ].join("\n");
}

/** The label the persistent strip shows for a given state. */
export function consentLabel(choice: ConsentChoice | null): string {
  if (choice === "granted") return "On (Google Analytics 4)";
  if (choice === "denied") return "Off";
  return "Not chosen — off";
}
