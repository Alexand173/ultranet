import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

/**
 * The owner-signed script and the portal must build the same bytes.
 *
 * `scripts/pool-admin-sign.py` prints a body and never posts, and the developer portal signs the same request in
 * the browser (`buildPoolPolicyBody`). Two implementations of one digest is exactly where a drift hides: the script
 * would produce a proof the service rejects as `proof_invalid`, which it answers identically for a wrong key — so
 * the operator would go looking for a key problem that does not exist.
 *
 * This runs the script's own `admin_digest`/`summary_of` rather than a copy of them. The Dilithium binding is
 * stubbed at import time because the digest helpers never touch it, which keeps the test free of the vendored
 * PQClean build.
 */

const SCRIPT = fileURLToPath(new URL("../../scripts/pool-admin-sign.py", import.meta.url));

/** The values `games-admin-signing.test.ts` pins for the same inputs. */
const CHAIN_7_DIGEST = "2038c3679c36c403aaf9d985d0501d957b5b6ddb5a4ccf10658a8464f233bbb3";
const CHAIN_1_DIGEST = "c28e33a818d84a734ae1a489908d79f570fc368288fbe084f1804f0bc03988ef";
const GAME = "0123456789abcdef0123456789abcdef";
const RUNTIME = "7a358592d71c98b2d4682f4fda79ebbe";
const NONCE = "0123456789abcdef0123456789abcdef";
const WHEN = 1_764_000_000;

const PROBE = `
import importlib.util, json, sys, types
for name in ("pqc", "pqc.sign", "pqc.sign.dilithium5"):
    sys.modules[name] = types.ModuleType(name)
sys.modules["pqc.sign.dilithium5"].dilithium5 = object()
spec = importlib.util.spec_from_file_location("pool_admin_sign", ${JSON.stringify(SCRIPT)})
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
terms = dict(module.GAMES["grid"])
summary = module.summary_of(terms)
print(json.dumps({
    "terms": terms,
    "summary": summary,
    "chain7": module.admin_digest("policy-propose", 7, ${JSON.stringify(GAME)}, summary, ${JSON.stringify(NONCE)}, ${WHEN}).hex(),
    "chain1": module.admin_digest("policy-propose", 1, ${JSON.stringify(RUNTIME)}, summary, ${JSON.stringify(NONCE)}, ${WHEN}).hex(),
}))
`;

const python = spawnSync("python3", ["-c", PROBE], { encoding: "utf8" });
const probed = python.status === 0 ? JSON.parse(python.stdout) : null;
const missing = probed === null ? `python3 could not run the script: ${python.stderr || python.error}` : "";

describe.skipIf(probed === null)("the signer script proposes what the portal proposes", () => {
  it("defaults the Grid policy to the terms the portal prefills", () => {
    expect(probed.terms.reward_units).toBe(30);
    expect(probed.terms.eligible_outcomes).toBe("win");
    expect(probed.terms.per_player_per_day).toBe(1);
    expect(probed.terms.per_game_per_day).toBe(500);
    expect(probed.terms.effective_from).toBe(0);
    expect(probed.terms.game_id).toBe(RUNTIME);
    expect(probed.terms.chain_id).toBe(1);
  });

  it("formats the summary exactly as the portal does", () => {
    expect(probed.summary).toBe("30|win|1|500|0");
  });

  it("signs the same digest the portal's builder pins", () => {
    expect(probed.chain7).toBe(CHAIN_7_DIGEST);
    expect(probed.chain1).toBe(CHAIN_1_DIGEST);
  });
});

describe.skipIf(probed !== null)("the signer script", () => {
  it("was not checked", () => {
    throw new Error(missing);
  });
});
