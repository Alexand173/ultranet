import { describe, expect, it } from "vitest";
import {
  CONSENT_STORAGE_KEY,
  GA_COOKIE_NAMES,
  GA_MEASUREMENT_ID,
  GTM_CONTAINER_ID,
  analyticsCookiePurgeCommands,
  apexHostname,
  consentDefaultCommand,
  consentLabel,
  consentSignals,
  consentUpdateCommand,
  gtmBootstrapScript,
  parseConsent,
  readConsent,
  writeConsent,
} from "@/lib/consent";

function memoryStorage(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
    snapshot: () => Object.fromEntries(data),
  };
}

describe("parseConsent", () => {
  it("accepts only the two decisions", () => {
    expect(parseConsent("granted")).toBe("granted");
    expect(parseConsent("denied")).toBe("denied");
  });

  it("reads anything else as no decision, never as consent", () => {
    for (const raw of [null, undefined, "", "true", "GRANTED", "granted ", "0", "{}"]) {
      expect(parseConsent(raw)).toBeNull();
    }
  });
});

describe("readConsent / writeConsent", () => {
  it("round trips a choice under the versioned key", () => {
    const storage = memoryStorage();
    expect(writeConsent(storage, "granted")).toBe(true);
    expect(storage.snapshot()).toEqual({ [CONSENT_STORAGE_KEY]: "granted" });
    expect(readConsent(storage)).toBe("granted");
  });

  it("treats unavailable or throwing storage as no decision", () => {
    expect(readConsent(null)).toBeNull();
    expect(readConsent({ getItem: () => { throw new Error("blocked"); } })).toBeNull();
    expect(writeConsent({ setItem: () => { throw new Error("blocked"); } }, "denied")).toBe(false);
  });
});

describe("apexHostname", () => {
  it("collapses subdomains to the registrable pair", () => {
    expect(apexHostname("www.ultranetwork.cc")).toBe("ultranetwork.cc");
    expect(apexHostname("a.b.ultranetwork.cc")).toBe("ultranetwork.cc");
  });

  it("leaves a two-label host alone", () => {
    expect(apexHostname("ultranetwork.cc")).toBe("ultranetwork.cc");
    expect(apexHostname("localhost")).toBe("localhost");
  });
});

describe("analyticsCookiePurgeCommands", () => {
  it("expires every GA cookie host-only and on the apex", () => {
    const commands = analyticsCookiePurgeCommands("www.ultranetwork.cc");
    for (const name of GA_COOKIE_NAMES) {
      expect(commands).toContain(`${name}=; Max-Age=0; Path=/`);
      expect(commands).toContain(`${name}=; Max-Age=0; Path=/; Domain=ultranetwork.cc`);
      expect(commands).toContain(`${name}=; Max-Age=0; Path=/; Domain=www.ultranetwork.cc`);
    }
    expect(commands).toContain(`${GA_COOKIE_NAMES[0]}=; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/`);
  });

  it("names the metrics id suffix the property actually writes", () => {
    const commands = analyticsCookiePurgeCommands("ultranetwork.cc");
    expect(GA_COOKIE_NAMES).toContain(`_ga_${GA_MEASUREMENT_ID.replace(/^G-/, "")}`);
    expect(commands.some((c) => c.startsWith(`_ga_${GA_MEASUREMENT_ID.replace(/^G-/, "")}=`))).toBe(true);
  });

  it("still removes identifiers the pre-gate build handed out", () => {
    // A visitor who loaded the site before the consent gate exists has these on
    // their device for two years; withdrawal must not leave them behind.
    const commands = analyticsCookiePurgeCommands("ultranetwork.cc");
    expect(GA_COOKIE_NAMES).toContain("_ga_273SCHNZY2");
    expect(GA_COOKIE_NAMES).toContain("_dc_gtm_GTM-TVFS4JHT");
    expect(commands).toContain("_ga_273SCHNZY2=; Max-Age=0; Path=/");
  });

  it("does not repeat a domain when the host is already the apex", () => {
    const commands = analyticsCookiePurgeCommands("ultranetwork.cc");
    const domainCommands = commands.filter((c) => c.includes("Domain="));
    expect(domainCommands).toHaveLength(GA_COOKIE_NAMES.length * 2);
  });
});

describe("consent signals", () => {
  it("keeps advertising denied in both directions", () => {
    for (const choice of ["granted", "denied"] as const) {
      const signals = consentSignals(choice);
      expect(signals.ad_storage).toBe("denied");
      expect(signals.ad_user_data).toBe("denied");
      expect(signals.ad_personalization).toBe("denied");
      expect(signals.functionality_storage).toBe("granted");
      expect(signals.security_storage).toBe("granted");
    }
  });

  it("mirrors the analytics choice", () => {
    expect(consentSignals("granted").analytics_storage).toBe("granted");
    expect(consentSignals("denied").analytics_storage).toBe("denied");
  });

  it("shapes the commands GTM reads from dataLayer", () => {
    const [command, action] = consentDefaultCommand("granted");
    expect(command).toBe("consent");
    expect(action).toBe("default");
    expect(consentUpdateCommand("denied")[1]).toBe("update");
  });
});

describe("gtmBootstrapScript", () => {
  const script = gtmBootstrapScript();

  it("pushes the consent default before the container is requested", () => {
    const consentAt = script.indexOf("'consent', 'default'");
    const loaderAt = script.indexOf("gtm.js?id=");
    expect(consentAt).toBeGreaterThan(-1);
    expect(loaderAt).toBeGreaterThan(-1);
    expect(consentAt).toBeLessThan(loaderAt);
  });

  it("initialises dataLayer before it pushes anything into it", () => {
    expect(script.indexOf("window.dataLayer = window.dataLayer || [];")).toBeLessThan(
      script.indexOf("'consent', 'default'"),
    );
  });

  it("loads the container this repository documents", () => {
    expect(script).toContain(GTM_CONTAINER_ID);
    expect(script).not.toContain("GTM-XXXXXXX");
  });

  it("grants analytics only because it is only ever injected after a grant", () => {
    expect(script).toContain('"analytics_storage":"granted"');
    expect(script).toContain('"ad_storage":"denied"');
  });
});

describe("consentLabel", () => {
  it("states the three possible states plainly", () => {
    expect(consentLabel("granted")).toBe("On (Google Analytics 4)");
    expect(consentLabel("denied")).toBe("Off");
    expect(consentLabel(null)).toBe("Not chosen — off");
  });
});
