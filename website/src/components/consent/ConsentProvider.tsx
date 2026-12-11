"use client";

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  CONSENT_EVENT,
  readConsent,
  writeConsent,
  type ConsentChoice,
} from "@/lib/consent";
import { stopAnalyticsAndPurgeCookies } from "./analytics";

interface ConsentContextValue {
  /** `null` until the visitor chooses, and until the stored value has been read. */
  choice: ConsentChoice | null;
  /** False during hydration, so the banner never flashes for a visitor who already decided. */
  ready: boolean;
  bannerOpen: boolean;
  decide: (next: ConsentChoice) => void;
  openSettings: () => void;
  dismissBanner: () => void;
}

const ConsentContext = createContext<ConsentContextValue | null>(null);

export default function ConsentProvider({ children }: { children: ReactNode }) {
  const [choice, setChoice] = useState<ConsentChoice | null>(null);
  const [ready, setReady] = useState(false);
  const [bannerOpen, setBannerOpen] = useState(false);

  useEffect(() => {
    const stored = readConsent(window.localStorage);
    setChoice(stored);
    setReady(true);

    // A second tab changing the choice must not leave this one guessing.
    const onConsent = (event: Event) => {
      const detail = (event as CustomEvent<ConsentChoice>).detail;
      if (detail === "granted" || detail === "denied") setChoice(detail);
    };
    window.addEventListener(CONSENT_EVENT, onConsent);
    return () => window.removeEventListener(CONSENT_EVENT, onConsent);
  }, []);

  const decide = useCallback(
    (next: ConsentChoice) => {
      const previous = choice;
      writeConsent(window.localStorage, next);
      setChoice(next);
      setBannerOpen(false);
      window.dispatchEvent(new CustomEvent<ConsentChoice>(CONSENT_EVENT, { detail: next }));

      // Withdrawal is the only direction that has to dismantle something. A
      // first "reject" has nothing to stop: the container was never injected.
      if (previous === "granted" && next === "denied") {
        stopAnalyticsAndPurgeCookies();
        window.location.reload();
      }
    },
    [choice],
  );

  const openSettings = useCallback(() => setBannerOpen(true), []);
  const dismissBanner = useCallback(() => setBannerOpen(false), []);

  const value = useMemo(
    () => ({ choice, ready, bannerOpen, decide, openSettings, dismissBanner }),
    [choice, ready, bannerOpen, decide, openSettings, dismissBanner],
  );

  return <ConsentContext.Provider value={value}>{children}</ConsentContext.Provider>;
}

export function useConsent(): ConsentContextValue {
  const context = useContext(ConsentContext);
  if (!context) {
    throw new Error("useConsent must be used inside ConsentProvider");
  }
  return context;
}
