"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { usePortal } from "@/components/games/portal/portal-context";
import {
  Button,
  Callout,
  CodeBlock,
  EmptyState,
  Field,
  KeyValue,
  Panel,
  RefusalNotice,
  Select,
  TextArea,
  TextInput,
} from "@/components/games/portal/PortalUi";
import { builtinGameForRegistryId, verifierTargetGameId } from "@/lib/builtin-games";
import {
  MAX_VERIFIER_SUBMIT_BODY_BYTES,
  VECTOR_TEMPLATE,
  parseVectorDrafts,
  VERIFIER_CLASSES,
  firstProblem,
  hashesForVector,
  hashProblem,
  schemaProblem,
  verifierBodyBytes,
  vectorSetProblems,
  type VerifierClass,
} from "@/lib/games-admin";
import {
  buildVerifierSubmitBody,
  verifierCommitmentHex,
  type VerifierVectorBody,
} from "@/lib/games-admin-signing";
import { fetchVerifierVectors, submitVerifier } from "@/lib/games-portal";
import {
  approvalIsNotVectorSuccess,
  verifierStatusLabel,
  type PortalStepId,
  type TestVectorRecord,
} from "@/lib/games-portal.types";
import { isGamesApiError } from "@/lib/games-transport";

/**
 * Steps 8 and 9: submitting a verifier, and reading back what was published.
 *
 * The one distinction this file refuses to blur: a vector is an expectation, an approval is an operator's
 * execution of every published vector against the module. A page that showed a green tick because a hash matched
 * would be claiming an approval it cannot grant.
 */

export default function VerifierSteps({ step }: { step: Extract<PortalStepId, "verifier" | "tests"> }) {
  return step === "verifier" ? <VerifierSubmitStep /> : <VerifierTestsStep />;
}

const DEFAULT_LIMITS = {
  fuel: 10_000_000,
  memoryPages: 16,
  maxInputBytes: 4096,
  maxRunMs: 2000,
} as const;

function VerifierSubmitStep() {
  const portal = usePortal();
  const game = portal.game;

  // A built-in game is filed under its derived registry identity, so an approval lands where the checkpoint
  // code and the runtime look for it. A catalog game keeps its own id. Computed before the guard below so
  // the form's defaults can follow the same answer.
  const verifierTarget = game ? verifierTargetGameId(game) ?? game.gameId : null;
  const shipped = verifierTarget ? builtinGameForRegistryId(verifierTarget)?.verifierDefaults ?? null : null;

  const [version, setVersion] = useState(() => String((portal.verifier?.version ?? 0) + 1));
  const [moduleHash, setModuleHash] = useState("");
  const [abiVersion, setAbiVersion] = useState("1");
  const [verifierClass, setVerifierClass] = useState<VerifierClass>("replay");
  const [inputSchema, setInputSchema] = useState("result/v1");
  const [outputSchema, setOutputSchema] = useState("outcome/v1");
  const [fuel, setFuel] = useState(String(DEFAULT_LIMITS.fuel));
  const [memoryPages, setMemoryPages] = useState(String(DEFAULT_LIMITS.memoryPages));
  const [maxInputBytes, setMaxInputBytes] = useState(String(DEFAULT_LIMITS.maxInputBytes));
  const [maxRunMs, setMaxRunMs] = useState(String(DEFAULT_LIMITS.maxRunMs));
  const [vectorsText, setVectorsText] = useState(VECTOR_TEMPLATE);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<{ message: string; code: string } | null>(null);
  const [done, setDone] = useState<string | null>(null);

  // Start on the declaration the package was proved against. Seeded once, and only into fields the
  // operator has not typed in yet: an effect that re-ran would overwrite a correction.
  const seeded = useRef(false);
  useEffect(() => {
    if (seeded.current || !shipped) return;
    seeded.current = true;
    setAbiVersion(String(shipped.abiVersion));
    setInputSchema(shipped.inputSchema);
    setOutputSchema(shipped.outputSchema);
    setFuel(String(shipped.fuel));
    setMemoryPages(String(shipped.memoryPages));
    setMaxInputBytes(String(shipped.maxInputBytes));
    setMaxRunMs(String(shipped.maxRunMs));
    // The built-in packages are the ones this build ships, so their module hash is known here. A field left empty
    // would be filled from whichever build the operator happened to read it off.
    if (shipped.moduleHash) setModuleHash(shipped.moduleHash);
  }, [shipped]);

  const limits = useMemo(
    () => ({
      fuel: Number(fuel),
      memoryPages: Number(memoryPages),
      maxInputBytes: Number(maxInputBytes),
      maxRunMs: Number(maxRunMs),
    }),
    [fuel, maxInputBytes, maxRunMs, memoryPages],
  );

  const parsed = useMemo(() => parseVectorDrafts(vectorsText), [vectorsText]);

  const drafts = parsed.ok ? parsed.drafts : [];
  const vectorProblems = useMemo(
    () => (parsed.ok ? vectorSetProblems(parsed.drafts, { maxInputBytes: limits.maxInputBytes }) : []),
    [limits.maxInputBytes, parsed],
  );

  const versionIssue = !/^[1-9][0-9]*$/.test(version.trim()) ? "A verifier version starts at 1." : null;
  const moduleIssue = moduleHash.trim() ? hashProblem(moduleHash, "The module hash") : "The module's SHA3-256 is required.";
  const schemaIssue = firstProblem(schemaProblem(inputSchema, "The input schema"), schemaProblem(outputSchema, "The output schema"));
  const abiIssue = !/^[1-9][0-9]*$/.test(abiVersion.trim()) ? "The ABI version starts at 1." : null;
  const limitsIssue =
    limits.fuel < 1 || limits.fuel > 100_000_000
      ? "Fuel must be between 1 and 100,000,000."
      : limits.memoryPages < 1 || limits.memoryPages > 1024
        ? "Memory pages must be between 1 and 1024 (64 MiB)."
        : limits.maxInputBytes < 1 || limits.maxInputBytes > 1_048_576
          ? "Maximum input bytes must be between 1 and 1,048,576."
          : limits.maxRunMs < 1 || limits.maxRunMs > 10_000
            ? "Maximum run time must be between 1 and 10,000 ms."
            : null;

  if (!game) {
    return (
      <EmptyState title="Register the game first">
        A verifier belongs to a game and a chain. Register the listing in step 3, then come back.
      </EmptyState>
    );
  }

  // Narrowed for the rest of the step: the guard above proves the game exists, so the target is a string.
  const targetId = verifierTarget ?? game.gameId;

  const commit = () => {
    setBusy(true);
    setError(null);
    setDone(null);
    void (async () => {
      try {
        if (!portal.signer) throw new Error("Unlock the browser wallet to sign the submission.");
        if (!parsed.ok) throw new Error(parsed.problem);
        const blocking = firstProblem(versionIssue, moduleIssue, abiIssue, schemaIssue, limitsIssue);
        if (blocking) throw new Error(blocking);
        if (vectorProblems.length > 0) throw new Error(vectorProblems[0]);

        const vectors: VerifierVectorBody[] = parsed.drafts.map((draft) => {
          const hashes = hashesForVector(draft);
          if (!hashes) throw new Error(`Vector "${draft.name}" could not be hashed.`);
          return {
            name: draft.name.trim(),
            input_hash: hashes.inputHash,
            expected_output_hash: hashes.expectedOutputHash,
            input: draft.input.trim().toLowerCase(),
            expected_output: draft.expectedOutput.trim().toLowerCase(),
          };
        });

        const body = await buildVerifierSubmitBody(portal.signer, {
          gameId: targetId,
          chainId: game.chainId ?? portal.chain!.id,
          version: Number(version),
          moduleHash: moduleHash.trim().toLowerCase(),
          abiVersion: Number(abiVersion),
          verifierClass,
          inputSchema: inputSchema.trim(),
          outputSchema: outputSchema.trim(),
          limits,
          vectors,
        });

        // Measured on the body that would actually be sent, before it is sent. The service's own limit, so a
        // 413 is not how a developer learns the number.
        const size = verifierBodyBytes(body);
        if (size > MAX_VERIFIER_SUBMIT_BODY_BYTES) {
          throw new Error(
            `This submission is ${size} bytes; the service accepts at most ${MAX_VERIFIER_SUBMIT_BODY_BYTES}. Remove or shrink vectors and sign again.`,
          );
        }

        const record = await submitVerifier(body);
        portal.adoptVerifier(record);
        setDone(
          `Submitted as ${record.verifierId}. Status: ${record.status}. An operator approves or revokes it; nothing here can.`,
        );
      } catch (problem) {
        setError(
          isGamesApiError(problem)
            ? { message: problem.message, code: problem.code }
            : { message: problem instanceof Error ? problem.message : "The submission could not be made.", code: "local" },
        );
      } finally {
        setBusy(false);
      }
    })();
  };

  return (
    <div className="space-y-6">
      {!portal.signer && (
        <Callout tone="warning" title="The wallet is not ready to sign">
          Unlock the browser wallet in step 1. The submission is signed by the chain owner, and the service checks
          that against the ledger.
        </Callout>
      )}

      <Callout tone="info" title="The module bytes are not sent here">
        A submission carries the module&apos;s SHA3-256, its limits and its published vectors. The module itself goes
        to the operator at approval time, which is why submitting cannot approve: the same key cannot do both.
      </Callout>

      <Panel
        title="Verifier submission"
        eyebrow="Step 8"
        actions={
          <Button variant="primary" busy={busy} onClick={commit}>
            Sign and submit
          </Button>
        }
      >
        <p className="mb-5 font-mono text-[11px] leading-6 text-platinum-muted">
          Filed under <span className="break-all text-platinum">{targetId}</span>
          {targetId !== game.gameId && (
            <>
              {" "}
              — the engine identity of {game.name}, because a built-in game is named by its engine rather than by
              its catalog listing. The catalog game stays{" "}
              <span className="break-all text-platinum">{game.gameId}</span>.
            </>
          )}
        </p>

        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Version" htmlFor="verifier-version" hint="Increments per game." error={versionIssue}>
            <TextInput id="verifier-version" value={version} onChange={(event) => setVersion(event.target.value)} inputMode="numeric" />
          </Field>
          <Field label="ABI version" htmlFor="verifier-abi" hint="The adapter ABI the module targets." error={abiIssue}>
            <TextInput id="verifier-abi" value={abiVersion} onChange={(event) => setAbiVersion(event.target.value)} inputMode="numeric" />
          </Field>
          <div className="sm:col-span-2">
            <Field
              label="Module SHA3-256"
              htmlFor="verifier-module"
              hint="32 bytes of lowercase hex. The operator supplies the bytes at approval and the service recomputes this."
              error={moduleIssue}
            >
              <TextInput
                id="verifier-module"
                value={moduleHash}
                onChange={(event) => setModuleHash(event.target.value)}
                placeholder="64 hex characters"
                spellCheck={false}
              />
            </Field>
          </div>
          <Field label="Class" htmlFor="verifier-class" hint="What kind of evidence it consumes.">
            <Select id="verifier-class" value={verifierClass} onChange={(event) => setVerifierClass(event.target.value as VerifierClass)}>
              {VERIFIER_CLASSES.map((entry) => (
                <option key={entry} value={entry}>
                  {entry}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Input schema" htmlFor="verifier-input-schema" error={schemaIssue}>
            <TextInput id="verifier-input-schema" value={inputSchema} onChange={(event) => setInputSchema(event.target.value)} />
          </Field>
          <Field label="Output schema" htmlFor="verifier-output-schema" error={schemaIssue}>
            <TextInput id="verifier-output-schema" value={outputSchema} onChange={(event) => setOutputSchema(event.target.value)} />
          </Field>
        </div>

        <fieldset className="mt-6 border-t border-platinum/10 pt-5">
          <legend className="font-mono text-[10px] uppercase tracking-[0.16em] text-platinum-muted">Limits</legend>
          <div className="mt-3 grid gap-4 sm:grid-cols-4">
            <Field label="Fuel" htmlFor="verifier-fuel">
              <TextInput id="verifier-fuel" value={fuel} onChange={(event) => setFuel(event.target.value)} inputMode="numeric" />
            </Field>
            <Field label="Memory pages" htmlFor="verifier-pages">
              <TextInput id="verifier-pages" value={memoryPages} onChange={(event) => setMemoryPages(event.target.value)} inputMode="numeric" />
            </Field>
            <Field label="Max input bytes" htmlFor="verifier-input-bytes">
              <TextInput id="verifier-input-bytes" value={maxInputBytes} onChange={(event) => setMaxInputBytes(event.target.value)} inputMode="numeric" />
            </Field>
            <Field label="Max run ms" htmlFor="verifier-run-ms">
              <TextInput id="verifier-run-ms" value={maxRunMs} onChange={(event) => setMaxRunMs(event.target.value)} inputMode="numeric" />
            </Field>
          </div>
          {limitsIssue && <p role="alert" className="mt-2 text-xs text-amber-300">{limitsIssue}</p>}
        </fieldset>

        <div className="mt-6 border-t border-platinum/10 pt-5">
          <Field
            label="Test vectors"
            htmlFor="verifier-vectors"
            hint="The bytes, not the hashes: the hashes are computed from them. Names must be lowercase; at most 64 vectors and 1 MiB of bytes."
            error={parsed.ok ? null : parsed.problem}
          >
            <TextArea
              id="verifier-vectors"
              value={vectorsText}
              onChange={(event) => setVectorsText(event.target.value)}
              spellCheck={false}
              className="min-h-56 font-mono text-[11px]"
            />
          </Field>
          {vectorProblems.length > 0 && (
            <ul className="mt-2 space-y-1" role="alert">
              {vectorProblems.slice(0, 4).map((problem) => (
                <li key={problem} className="text-xs leading-5 text-amber-300">
                  {problem}
                </li>
              ))}
            </ul>
          )}
          {drafts.length > 0 && vectorProblems.length === 0 && (
            <div className="mt-2 space-y-1">
              <p className="font-mono text-[10px] leading-5 text-platinum-muted">
                {drafts.length} vector{drafts.length === 1 ? "" : "s"}: {drafts.map((draft) => draft.name.trim()).join(", ")}
              </p>
              {/* The commitment the wallet signs is over the hashes in name order. Showing it before signing is the
                  difference between "I pressed submit" and "I know what this signature covers". */}
              <p className="break-all font-mono text-[10px] leading-5 text-platinum-muted">
                commitment{" "}
                {verifierCommitmentHex(
                  drafts.map((draft) => {
                    const hashes = hashesForVector(draft);
                    return {
                      name: draft.name.trim(),
                      inputHash: hashes?.inputHash ?? "",
                      expectedOutputHash: hashes?.expectedOutputHash ?? "",
                    };
                  }),
                )}
              </p>
            </div>
          )}
        </div>

        {(error || done) && (
          <div className="mt-5 space-y-3">
            {error && <RefusalNotice message={error.message} code={error.code} />}
            {done && (
              <p role="status" className="border border-cyan-glow/40 bg-cyan-glow/[0.06] px-3 py-2 text-sm leading-6 text-platinum/85">
                {done}
              </p>
            )}
          </div>
        )}
      </Panel>

      {portal.versions.length > 0 && (
        <Panel title="Versions already submitted" eyebrow="Newest first">
          <ul className="space-y-2">
            {[...portal.versions].reverse().map((entry) => (
              <li key={entry.verifierId} className="flex flex-wrap items-center justify-between gap-2 border border-platinum/10 px-3 py-2">
                <span className="font-mono text-[11px] text-platinum">v{entry.version}</span>
                <span className="font-mono text-[10px] text-platinum-muted">{entry.verifierId.slice(0, 12)}…</span>
                <span className="font-mono text-[10px] uppercase tracking-[0.12em] text-platinum-muted">
                  {verifierStatusLabel(entry.status)}
                </span>
              </li>
            ))}
          </ul>
        </Panel>
      )}
    </div>
  );
}

function VerifierTestsStep() {
  const portal = usePortal();
  const verifier = portal.verifier;
  const [vectors, setVectors] = useState<TestVectorRecord[]>([]);
  const [state, setState] = useState<"idle" | "loading" | "ready" | "error">("idle");
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    if (!verifier) {
      setVectors([]);
      setState("idle");
      return;
    }
    const controller = new AbortController();
    setState("loading");
    setProblem(null);
    fetchVerifierVectors(verifier.verifierId, controller.signal)
      .then((rows) => {
        if (controller.signal.aborted) return;
        setVectors(rows);
        setState("ready");
      })
      .catch((error) => {
        if (controller.signal.aborted) return;
        setProblem(error instanceof Error ? error.message : "The vectors could not be read.");
        setState("error");
      });
    return () => controller.abort();
  }, [verifier]);

  if (!verifier) {
    return (
      <EmptyState title="No verifier submitted">
        A submission is what publishes vectors to look at. Complete step 8, then come back to see exactly what was
        published and what the service says about it.
      </EmptyState>
    );
  }

  return (
    <div className="space-y-6">
      <Callout tone={verifier.status === "approved" ? "info" : "warning"} title={`Status: ${verifier.status}`}>
        {approvalIsNotVectorSuccess(verifier.status)}
      </Callout>

      <Panel title="The submission on record" eyebrow="Step 9">
        <KeyValue
          items={[
            { label: "Verifier id", value: <span className="font-mono">{verifier.verifierId}</span>, copy: verifier.verifierId },
            { label: "Version", value: <span className="font-mono">v{verifier.version}</span> },
            { label: "Class", value: verifier.verifierClass },
            { label: "Status", value: verifierStatusLabel(verifier.status) },
            { label: "Module hash", value: <span className="font-mono">{verifier.moduleHash}</span>, copy: verifier.moduleHash },
            { label: "Vectors commitment", value: <span className="font-mono">{verifier.testVectorsHash}</span>, copy: verifier.testVectorsHash },
            { label: "Schemas", value: <span className="font-mono">{verifier.inputSchema} → {verifier.outputSchema}</span> },
            { label: "Submitted by", value: <span className="font-mono">{verifier.submittedBy}</span> },
            {
              label: "Approved at",
              value: verifier.approvedAt ? new Date(verifier.approvedAt * 1000).toISOString() : "not approved",
            },
            {
              label: "Revoked at",
              value: verifier.revokedAt ? new Date(verifier.revokedAt * 1000).toISOString() : "not revoked",
            },
          ]}
        />
      </Panel>

      <Panel title="Published vectors" eyebrow="Expectations, not results">
        {state === "loading" && <p className="text-sm text-platinum/70">Reading the published vectors.</p>}
        {state === "error" && (
          <p role="alert" className="text-sm leading-6 text-platinum/85">{problem}</p>
        )}
        {state === "ready" && vectors.length === 0 && (
          <EmptyState title="This verifier published no vectors">
            The service answered that there are none. It does not serve module bytes at all.
          </EmptyState>
        )}
        {state === "ready" && vectors.length > 0 && (
          <div className="overflow-x-auto border border-platinum/10">
            <table className="w-full min-w-[44rem] border-collapse text-left">
              <caption className="sr-only">
                The test vectors this verifier published. These are the expected outputs an approval executes
                against the module; nothing on this page has run them.
              </caption>
              <thead>
                <tr className="border-b border-platinum/10 bg-platinum/[0.02]">
                  {["Vector", "Input", "Expected output", "Input hash"].map((heading) => (
                    <th
                      key={heading}
                      scope="col"
                      className="px-3 py-2 font-mono text-[10px] uppercase tracking-[0.14em] text-platinum-muted"
                    >
                      {heading}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {vectors.map((vector) => (
                  <tr key={vector.name} className="border-b border-platinum/10 last:border-0">
                    <th scope="row" className="px-3 py-2 align-top font-mono text-[11px] font-normal text-platinum">
                      {vector.name}
                    </th>
                    <td className="px-3 py-2 align-top font-mono text-[10px] text-platinum/70">
                      {vector.input ? `${vector.input.length / 2} bytes` : "not served"}
                    </td>
                    <td className="px-3 py-2 align-top font-mono text-[10px] text-platinum/70">
                      {vector.expectedOutput ? `${vector.expectedOutput.length / 2} bytes` : "not served"}
                    </td>
                    <td className="max-w-[18rem] break-all px-3 py-2 align-top font-mono text-[10px] text-platinum-muted">
                      {vector.inputHash}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        <p className="mt-3 text-sm leading-6 text-platinum/70">
          A passing expectation is not an approval. Approval is an operator running every one of these against the
          module inside the registry&apos;s own transaction, and revoking it later withdraws the authorisation
          entirely — whatever the vectors say.
        </p>
      </Panel>

      <Panel title="What a submission is checked against" eyebrow="Before a row exists">
        <CodeBlock
          caption="each vector, as the service validates it"
          code={`input          must hash to input_hash
expected_output must be exactly 38 bytes and hash to expected_output_hash
name            lowercase letters, digits, '.', '-', '_', '/'; unique
order           ascending by name (the commitment is taken over that order)
budget          at most 64 vectors and 1 MiB of bytes in total`}
        />
      </Panel>
    </div>
  );
}
