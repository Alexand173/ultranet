"use client";

import { useEffect } from "react";
import { injectGoogleTagManager } from "./analytics";
import { useConsent } from "./ConsentProvider";

/**
 * Renders nothing. It exists only to put the container in the document once the
 * visitor has granted analytics — until then there is no `gtm.js` request, no
 * `_ga` cookie and no GA4 hit, because there is no container.
 */
export default function GoogleTagManager() {
  const { choice } = useConsent();

  useEffect(() => {
    if (choice === "granted") injectGoogleTagManager();
  }, [choice]);

  return null;
}
