"use client";

import { useState } from "react";
import { isGamesApiError } from "@/lib/games-transport";

/**
 * The three states every signed step needs, kept together so no step forgets one.
 *
 * `error` keeps the service's own `message` **and** its `code`, because a refusal shown without its code is a
 * refusal a developer cannot quote to anyone. A problem thrown before the request — a locked wallet, a clock
 * outside the five-minute window — is coded `local`, so it is never mistaken for the service speaking.
 *
 * Nothing here remembers that an action succeeded. `done` is a sentence about what the service now holds, and the
 * record it describes is re-read separately; a page that treated `done` as state would show a change the service
 * may have refused.
 */
export interface SubmitRefusal {
  message: string;
  code: string;
}

export interface SubmitControls {
  busy: boolean;
  error: SubmitRefusal | null;
  setError: (refusal: SubmitRefusal | null) => void;
  done: string | null;
  setDone: (sentence: string | null) => void;
  run: (action: () => Promise<void>) => Promise<void>;
}

export function useSubmit(): SubmitControls {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<SubmitRefusal | null>(null);
  const [done, setDone] = useState<string | null>(null);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    setDone(null);
    try {
      await action();
    } catch (problem) {
      setError(
        isGamesApiError(problem)
          ? { message: problem.message, code: problem.code }
          : { message: problem instanceof Error ? problem.message : "The change could not be made.", code: "local" },
      );
    } finally {
      setBusy(false);
    }
  };

  return { busy, error, setError, done, setDone, run };
}
