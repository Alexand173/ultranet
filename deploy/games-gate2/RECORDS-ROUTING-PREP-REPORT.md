# Prep report — Records routing, before any window exists

**Nothing was run against production.** No `systemctl` of any kind, no file written under `/etc/caddy`, no reload, no restart,
no push, no merge, and **no edit to `RECORDS-ROUTING-APPROVAL-REQUEST-V2.md`**. The Caddyfile crossed from the host to the
workstation **once**, in Phase A. What follows is what the preparation produced, what it proved, and the two defects it found
before they could be found by a failed run.

## 1. Phases, and what each ended at

| Phase | Deliverable | Result |
|---|---|---|
| **A** | `artefacts/Caddyfile.e36983eb` pinned from the live path | `e36983eb…3fb937`, `4 888` B, `163` lines — matches the host |
| **B** | `artefacts/records-block.caddyfile` + `tools/check-block-matches-doc.py` | block matches V2 §2.1 **byte for byte**, `22` lines, `96f4eb31…` |
| **C** | `artefacts/Caddyfile.records.eb4f4448` + `artefacts/artefact.json`, both script-written | `+22/−0`, one hunk, `185` lines, `@records` `2`, `8096` `1` |
| **D** | `caddy validate` and `caddy adapt` on the pinned `2.6.2` build | **`Valid configuration`, `rc=0`**; compiles |
| **E** | `artefacts/route-map.md` from the adapted JSON, before and after | five-handler order correct, **`17` paths move**, none duplicated |
| **F** | `tools/records-gate.mjs` + the negative control | `R1`–`R11` as `14` request rows; **`R12` implemented** as a separate cap step returning `PASS`/`FAIL`/`INCOMPLETE`; `PRE-STATE` on all eight records rows, **on the host run only** |
| **G** | `RECORDS-ROUTING-EVIDENCE-TEMPLATE.md` | every `P0`–`P11` and `R1`–`R14` slot present and empty |

## 2. The artefact a grant will name

| | |
|---|---|
| Post-image | `artefacts/Caddyfile.records.eb4f4448` |
| SHA-256 | **`eb4f4448c78275e4aecc02510d80412715cc2002098eced6f776c83fb2c725b6`** |
| Size | `5 698` B, `185` lines |
| Diff against the pre-image | `+22/−0`, **one** hunk, at the anchor on line 9 |
| Block | `96f4eb312a0c01027f723a36089ebf3d826861620bb75b3702f2b8b36d2c1b53`, `657` B, `22` lines |
| Manifest | `artefacts/artefact.json` — written by the generator, not typed |

## 3. The validation, and what it actually proves

```
pre  163 lines ──insert 22 at api.ultranetwork.cc { ──▶ post 185 lines, eb4f4448…
                                                        │
                          caddy validate (2.6.2, rc=0) ─┤ Valid configuration
                          caddy adapt                  ─┤ @records → verifier → @games_routes (negation intact) → /internal 404 → :8081
                                                        └─ 17 paths move, 14 do not
```

`caddy validate` on this build prints a **`caddy fmt` warning about line 6**. The pre-image produces the same warning: the live
file is deliberately space-indented, and `fmt` would rewrite all `163` lines. The warning is **pre-existing** and is not
evidence against the block. `R13` is about the diff; the evidence form says so explicitly.

## 4. Two defects found by preparing

### F1 — `R9` carries a false expectation, and a run would fail on a correct change

V2 §4 asks that all three near misses — `/api/recordsXYZ`, `/api/appsXYZ`, `/api/games/registryXYZ` — stay on the **node**,
"with its header". The first two do. **The third does not, and did not before this change.**

`@games_routes` negates `/api/games/g`, `/api/games/g/*` and `/api/games/registry/*`. `/api/games/registryXYZ` has no slash
after `registry`, so it matches none of those three patterns and falls to `/api/games/*` — Games, not the node. Both
`artefacts/route-map.md` (pre and post) and the `--state pre` run agree: edge `404`, **no** node header, i.e. answered by the
Games service. `R10`'s pattern is what actually holds for it: unchanged, still Games.

Judged literally, `R9` fails this change although the change is correct — and a `PASS`-shaped run would be recorded as a
failure. **This is a wording defect in a granted document, not a routing defect.** It is not repaired here: V2 is bound and
approval documents are never rewritten in place. The remedy is a **V3** of the request that restates `R9` (two near misses to
the node, `registryXYZ` to Games as a *must-not-move* row) and a re-grant of field 7 against it. Until then the evidence form
records the measured behaviour and declares the deviation in its §9 — it does not re-judge the row after the run.

### F2 — the harness would have reported a false state

The first two dry runs had **every request time out** — `28` rows in each — and the verdict logic turned that into
`PRE-STATE-BROKEN`: a failure of the network read as evidence of routing. Two causes, both fixed:

* an environment proxy swallowed both `127.0.0.1:443` and `127.0.0.1:8096`; the harness now passes `--noproxy '*'`;
* the workstation cannot reach the host's loopback at all — `8095`, a known-live service, times out from here too. **The
  harness runs on the host**, where `/usr/bin/node` exists.

A harness that cannot fail loudly on its own plumbing is not evidence, and the negative control is what exposed it.

### F3 — `R12` had no harness step; it has one now

The first version of this report said the harness covered "fourteen rows". It covered **fourteen request rows**, which is
`R1`–`R11` plus `R9`×2 and `R10`×3 — **not** the matrix's `R12`–`R14`.

**Why it was missing.** `R1`–`R11` are all one request and one status; they fit a table where a row is a URL. `R12` does not:
it is the only row that is **two bodies of an exact size** (`32 768` and `32 769` bytes), the only one whose pass condition is
about **which layer** answered, and the only one that has to read the **service journal** to be true. A row shaped that way is
not expressible in the row table, and it was left out rather than approximated — but leaving it out silently is what made the
report overstate its coverage.

**What changed.** `records-gate.mjs` now has a `runR12()` step, run after the row loop, with `r12.json` beside `run.json`. It:

* posts a JSON body of **exactly** `32 768` B and then exactly `32 769` B with `Content-Length`, each with its own nonce;
* at the cap requires a **service-authored** answer — a non-empty body carrying `"code"`; an empty edge refusal at exactly
  the cap is a `FAIL`, because it means the edge refused one byte early (`32KB` is `32 000` on `2.6.2`, so the block writes
  the bare integer);
* over the cap requires a **refusal** — `413` or `502`, either shape, since both occur on this build — with an **empty** body;
* reads `journalctl -u ultranet-records` for both nonces and **fails** if a line shows the over-cap body parsed or answered at
  the application level, i.e. it arrived whole.

**Three outcomes, and only one of them is a pass.** `PASS` requires both halves classified *and* a readable journal that
contradicts nothing. `FAIL` is a `2xx`, a body on an over-cap refusal, a parsed over-cap body, or an empty refusal at the cap.
Everything else — an unreachable request, an unreadable journal, a path still on the node — is **`INCOMPLETE`**, and an
`INCOMPLETE` `R12` makes the whole run `INCOMPLETE`, never `PASS`.

**Measured now, against today's pre-state:** `at 404/0B(not service) · over 404/0B(as-is) · journal 0 line(s) · INCOMPLETE` —
both bodies are answered by the node because `/api/records` is not routed yet, so the cap cannot be exercised. That is the
correct answer before the change, and it is **not** recorded as a pass.

`R13` and `R14` remain static and are covered by `gen_records_artefact.py`, `git diff --numstat` and `route_map.py`; they are
not harness rows and are not claimed as such.

## 5. Host contact, counted — and what was reachable

| Category | Count | What it touched |
|---|---|---|
| Caddyfile transfer to the workstation | **1** | `install` of `/etc/caddy/Caddyfile`, read-only |
| Requests that reached a process | **31** | `3` diagnostics + `28` matrix rows (`14` rows × edge and loopback), **all on the host** |
| Attempts that reached **no** process | **58** | `2` diagnostics + two `28`-request runs, **all from the workstation**; every one timed out and no process saw it |
| Files written on the host | **1** | `/tmp/records-run-pre/{run.json,summary.txt}` — the harness's own run directory, not a service file |
| Writes to `/etc/caddy`, reloads, restarts, `systemctl` | **0** | none |
| `P1` re-read of the live file | **not performed** | it belongs to a window that does not exist yet |

### 5.1 Availability, per observation — not a blanket `PRE-STATE`

The `58` attempts were **unavailable**, not negative. They are not evidence of routing, they are not evidence of *no* routing,
and they are **not** folded into the negative control's result. Only the `28` host observations are evidence, and where an
observation is unavailable it is marked `UNAVAILABLE` — never `PASS`, never `PRE-STATE`.

| Invocation | Rows | Edge column | Loopback column | Usable as evidence |
|---|---|---|---|---|
| Run 1, workstation, before `--noproxy` | `14` | `UNAVAILABLE` ×14 | `UNAVAILABLE` ×14 | **no** — all `28` timed out |
| Run 2, workstation, after `--noproxy` | `14` | `UNAVAILABLE` ×14 | `UNAVAILABLE` ×14 | **no** — all `28` timed out |
| Run 3, **on the host** | `14` | observed ×14 | observed ×14 | **yes** — `28` of `28` reached a process |

**What that means precisely.** The `14` rows of the negative control are carried by **run 3 only**. Runs 1 and 2 contribute
nothing to the verdict; they are recorded because they are why `--noproxy '*'` and "run it on the host" exist. A reader must not
conclude from two green-looking rows that all fourteen probes were confirmed twice — they were confirmed **once**, on the host.

**The same rule applies in the window.** A row whose request does not reach a process — a timeout, a closed port, a broken
tunnel — is recorded as `UNAVAILABLE` and the row is not counted as passed. A run in which any row is `UNAVAILABLE` cannot end
in `PASS`; it ends in `INCOMPLETE` or in a rollback.

## 6. What this report does not claim

* that a run will pass — `R12`'s status is still not stable on `2.6.2`, and `R9` is still worded wrong;
* that the artefact applies cleanly to the **host's** file tomorrow — `P1` re-reads it inside the window, and a drift is a STOP;
* that anything is approved — **no window is proposed and no grant is requested** until F1 is resolved, because until it is,
  nobody can say what the run would be judged against.

## 7. Definition of done

- [x] `artefacts/Caddyfile.e36983eb` — `e36983eb…3fb937`, `163` lines, matches the host
- [x] `artefacts/records-block.caddyfile` — byte-identical to V2 §2.1, checked by `check-block-matches-doc.py`
- [x] `artefacts/Caddyfile.records.eb4f4448` — generated by script, `+22/−0`, `185` lines, `@records` `2`, `8096` `1`, hash in `artefact.json`
- [x] `caddy validate` `rc=0` on the host's exact build; `adapt` proves the five-handler order and no duplicate claim
- [x] `artefacts/route-map.md` — `31` probes, before and after, including the near misses and the Games paths that must not move
- [x] `records-gate.mjs` — `R1`–`R11` as `14` request rows, serial, nonce per request; negative control `PRE-STATE` on every records row, **from the host run alone**; unavailable attempts marked `UNAVAILABLE`
- [x] `R12` — implemented as `runR12()`: exact `32 768`/`32 769` B bodies, layer attribution, journal correlation; three outcomes, and `INCOMPLETE` in the pre-state rather than a pass
- [x] `RECORDS-ROUTING-EVIDENCE-TEMPLATE.md` — every `P` and `R` slot present and empty
- [x] this report — post-image hash, validation, route map, the loopback count, and what failed
- [x] the host was written never; the Caddyfile crossed once; `P1` not performed
- [x] no reload, no restart, no push, no merge, no V2 edit
- [x] `RECORDS-ROUTING-APPROVAL-REQUEST-V3.md` — `R9` reduced to the two node near misses, `registryXYZ` moved to `R10`, all
      ten fields unfilled, nothing inherited from V2; **promoted to the request in force on the owner's instruction**, with
      every field still unfilled and no window named
- [ ] **not done, and deliberately:** any window, any date, any grant, any field value — all of it waits on the owner's
      decision about F1
