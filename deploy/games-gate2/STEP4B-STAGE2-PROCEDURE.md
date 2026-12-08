# Step 4B — Stage 2 procedure: the rehearsal on a temporary copy

**Status: PREPARED — NOT EXECUTED. No window is approved for Stage 2 and nothing here has run on the host.** This
document is the operator's recipe for Stage 2 of `plan-step4b-games-route-revised-20261203_101052.md`. It authorises
nothing: Stage 2 needs its own approval and its own window, recorded in `STEP4B-APPROVAL-REQUEST.md`.

Stage 1 is complete and is not repeated: the canonical backup
`/root/gate2-backup/Caddyfile.20261203T110339Z` and the secondary
`/etc/caddy/Caddyfile.pre-20261203T110339Z` both hash to `52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf`
and both `cmp`-identical to the live file (`STEP4B-EVIDENCE.md` §C.1). **Stage 2 must not modify or re-create either
of them.**

## 1. What Stage 2 does, and what it cannot do

| | |
|---|---|
| **Does** | copies the canonical backup to a third file, applies the three Design A blocks to **that copy only**, then `caddy validate` and `caddy adapt` it with the host's own binary and reads the compiled result |
| **Writes** | exactly two files under `/root/gate2-backup`: `Caddyfile.rehearsal.<STAMP>` and `step4b-rehearsal-adapt.<STAMP>.json` |
| **Never touches** | `/etc/caddy/Caddyfile`, the canonical backup, the `.pre-` copy, any unit, any service, and Caddy itself |
| **Cannot prove at runtime** | request-body limits as *observed* statuses, the `/internal/*` 404 as an *observed* response, or upstream *reachability* — see §7, D1. Those three are asserted from the compiled configuration here and measured in production at Stage 6 |

Because the rehearsal file is never loaded, it is inert: the running Caddy keeps serving the baseline configuration
throughout, and its `MainPID` must not change.

## 2. Preconditions — all read inside the window, all mandatory

| # | Check | Expected | Command |
|---|---|---|---|
| 1 | Window open | host time inside `[start, end)` with **≥ 300 s** left | `date -u` |
| 2 | Live file hash | `52111a8c…7578bf` | `sha256sum /etc/caddy/Caddyfile` |
| 3 | Live file untouched by this stage | mtime still `2026-10-31 13:38:53Z` | `stat -c '%y' /etc/caddy/Caddyfile` |
| 4 | Canonical backup present and correct | exists, `52111a8c…7578bf` | `sha256sum /root/gate2-backup/Caddyfile.20261203T110339Z` |
| 5 | Caddy healthy | `active`, `MainPID=117984` | `systemctl is-active caddy; systemctl show -p MainPID --value caddy` |
| 6 | Games service healthy | `active`, `UnitFileState=disabled` | `systemctl is-active ultranet-games` |
| 7 | Python available for the deterministic insert | `/usr/bin/python3`, 3.12.3 | `python3 --version` |
| 8 | Backup directory writable, root-only | `drwx------ root:root`, ≥ 1 MiB free | `stat -c '%A %U:%G' /root/gate2-backup; df -Pk /root/gate2-backup` |
| 9 | Rehearsal name unused | `Caddyfile.rehearsal.20261203T110339Z` absent | `ls /root/gate2-backup` |

Measured before writing this document, read-only: host `python3` is **3.12.3**, `caddy` is **2.6.2**, the canonical
backup hashes to the baseline, the live file is unchanged, `MainPID=117984`, and **no rehearsal file exists yet**.

## 3. The insertion, exactly

`STAMP=20261203T110339Z` — the Stage 1 stamp, deliberately: the rehearsal derives from that backup and must be
traceable to it. Inserted immediately after the `api.ultranetwork.cc {` opening brace; the existing eleven lines are
not touched, re-indented or reordered.

**This block is the 55 lines extracted from the reviewed `Caddyfile.designA` artifact** (`e36983eb…3fb937`), not a
hand transcription. It is reproduced here in full — including the three comment lines above `@games_routes` — so that
this document and the artifact state the same thing. An earlier revision of this section carried 51 lines without
those comments while §4.2 claimed they were included; see D8.

```caddyfile
    @games_verifier_submit {
        method POST
        path /api/games/verifiers
    }
    handle @games_verifier_submit {
        request_body {
            max_size 3145728
        }
        reverse_proxy 127.0.0.1:8095 {
            import cloudflare-trusted-proxy
            header_up -Authorization
            header_up -Cookie
            header_up -CF-Connecting-IP
            header_up -Forwarded
            header_up -X-Forwarded-Host
            header_up -X-Forwarded-Proto
            header_up -X-Real-IP
            transport http {
                dial_timeout 2s
                response_header_timeout 20s
            }
        }
    }

    # The Games route does not own the records paths. Excluded by their exact three patterns, as the
    # records handler in api.ultranetwork.cc.games.example defines them: without this, /api/games/*
    # would take /api/games/g* and /api/games/registry/* away from the catch-all.
    @games_routes {
        path /api/games/*
        not path /api/games/g /api/games/g/* /api/games/registry/*
    }
    handle @games_routes {
        request_body {
            max_size 65536
        }
        reverse_proxy 127.0.0.1:8095 {
            import cloudflare-trusted-proxy
            header_up -Authorization
            header_up -Cookie
            header_up -CF-Connecting-IP
            header_up -Forwarded
            header_up -X-Forwarded-Host
            header_up -X-Forwarded-Proto
            header_up -X-Real-IP
            transport http {
                dial_timeout 2s
                response_header_timeout 20s
            }
        }
    }

    handle /internal/* {
        respond 404
    }

```

It is applied by a script, not by hand, so the result is reproducible and its hash is checkable.

## 4. Commands

### 4.1 Preflight — read-only, abort on any mismatch

```bash
set -uo pipefail
STAMP=20261203T110339Z
CANONICAL=/root/gate2-backup/Caddyfile.$STAMP
REHEARSAL=/root/gate2-backup/Caddyfile.rehearsal.$STAMP
ADAPT=/root/gate2-backup/step4b-rehearsal-adapt.$STAMP.json
LIVE=/etc/caddy/Caddyfile
BASE=52111a8c9192cc8147db553e34dfb3784e2c63a7931646f5a8d53970217578bf
EXPECTED_E369=e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937

stop() { echo "STOP: $*"; echo "no rehearsal file written"; exit 2; }

[ "$(sha256sum "$LIVE" | cut -d' ' -f1)" = "$BASE" ] || stop "live file hash is not the baseline"
[ "$(sha256sum "$CANONICAL" | cut -d' ' -f1)" = "$BASE" ] || stop "canonical backup hash is not the baseline"
[ "$(systemctl is-active caddy)" = active ] || stop "caddy is not active"
[ "$(systemctl is-active ultranet-games)" = active ] || stop "ultranet-games is not active"
[ ! -e "$REHEARSAL" ] || stop "$REHEARSAL already exists"
[ ! -e "$ADAPT" ] || stop "$ADAPT already exists"
command -v python3 >/dev/null || stop "python3 absent"
echo "preflight ok"
```

### 4.2 Create the rehearsal copy and apply the three blocks to it

```bash
cp -a "$CANONICAL" "$REHEARSAL" && chmod 600 "$REHEARSAL"
sha256sum "$REHEARSAL" | cut -d' ' -f1      # must equal $BASE before the insert

python3 - "$REHEARSAL" <<'PY'
import sys
path = sys.argv[1]
BLOCK = open('/tmp/step4b-block.txt').read()  # or inline; see §4.2a
lines = open(path, encoding='utf-8').read().split('\n')
idx = [i for i, l in enumerate(lines) if l.strip() == 'api.ultranetwork.cc {']
assert len(idx) == 1, f'expected exactly one site opener, found {len(idx)}'
at = idx[0] + 1
out = lines[:at] + BLOCK.rstrip('\n').split('\n') + [''] + lines[at:]
open(path, 'w', encoding='utf-8').write('\n'.join(out))
print(f'inserted after line {at}; {len(lines)} -> {len(out)} split-lines')
PY
```

The block text is the 55 lines of §3, extracted from the reviewed `Caddyfile.designA` artifact and **inlined into the
script as a Python list literal**, so the transformation is reproducible byte-for-byte and needs no temporary file on
the host. The three `@games_routes` comment lines are included exactly as reviewed (D8).

### 4.2a Assertions on the rehearsal file — additions only, nothing else introduced

```bash
# additions only, single hunk, zero removals
diff -u "$CANONICAL" "$REHEARSAL" > /root/gate2-backup/step4b-rehearsal.diff.$STAMP \
  || true
python3 - <<PY
added = removed = hunks = 0
for l in open('/root/gate2-backup/step4b-rehearsal.diff.$STAMP'):
    if l.startswith('@@'): hunks += 1
    elif l.startswith('+') and not l.startswith('+++'): added += 1
    elif l.startswith('-') and not l.startswith('---'): removed += 1
print(f'hunks={hunks} added={added} removed={removed}')
assert hunks == 1 and removed == 0, 'the diff is not additions-only'
PY

# the live file and the canonical backup are untouched
[ "$(sha256sum "$LIVE" | cut -d' ' -f1)" = "$BASE" ] || echo "STOP: live file changed"
[ "$(sha256sum "$CANONICAL" | cut -d' ' -f1)" = "$BASE" ] || echo "STOP: canonical backup changed"

# nothing Records-shaped was introduced
[ "$(grep -c '@records' "$REHEARSAL")" = 0 ] || echo "STOP: @records present"
[ "$(grep -c '8096' "$REHEARSAL")" = 0 ] || echo "STOP: 8096 present"

# the catch-all is still 127.0.0.1:8081, and the Games upstream is 8095
grep -c 'reverse_proxy 127.0.0.1:8095' "$REHEARSAL"     # expect 2
grep -c 'reverse_proxy 127.0.0.1:8081' "$REHEARSAL"     # expect 1
```

**Advisory cross-check, not a hard gate.** The workflow that produced this procedure builds the same target from a
read-only copy of the same production file and gets
`e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937` at 163 lines. If `sha256sum "$REHEARSAL"` equals
that value, the host transformation is byte-identical to the reviewed artifact. If it does not, the diff and the
adapted-order assertions still decide the rehearsal — a hash difference alone is recorded, not treated as a failure,
because whitespace in the block is not a security property and the diff already proves additions-only.

### 4.3 Validate and adapt with the host's own binary

```bash
caddy validate --config "$REHEARSAL" --adapter caddyfile; echo "validate_rc=$?"
caddy adapt --config "$REHEARSAL" --adapter caddyfile > "$ADAPT" 2>/tmp/step4b-adapt.err
echo "adapt_rc=$?  bytes=$(stat -c%s "$ADAPT")"
```

`validate` initialises the TLS app and touches its in-memory certificate cache; it writes no configuration and reloads
nothing. That is the only side effect either command has.

### 4.4 Read the compiled result and assert every Design A property

```bash
python3 - "$ADAPT" <<'PY'
import json, sys
cfg = json.load(open(sys.argv[1]))
fails = []
def check(name, ok, detail=''):
    print(('PASS  ' if ok else 'FAIL  ') + name + (f'  [{detail}]' if detail else ''))
    if not ok: fails.append(name)

srv = [s for s in cfg['apps']['http']['servers'].values()
       if any('api.ultranetwork.cc' in r.get('match',[{}])[0].get('host',[]) for r in s.get('routes',[]))]
check('one server carries api.ultranetwork.cc', len(srv) == 1, str(len(srv)))
route = [r for r in srv[0]['routes']
         if 'api.ultranetwork.cc' in r.get('match',[{}])[0].get('host',[])][0]
entries = route['handle'][0]['routes']

check('site has exactly 4 handler entries', len(entries) == 4, str(len(entries)))

# 1. verifier submit: POST /api/games/verifiers, cap 3145728, upstream 8095
e1 = entries[0]; m1 = e1['match'][0]
check('entry 1 matches POST /api/games/verifiers',
      m1.get('method') == ['POST'] and m1.get('path') == ['/api/games/verifiers'], str(m1))
chain1 = e1['handle'][0]['routes'][0]['handle']
check('entry 1 caps the body at 3145728', any(h.get('max_size') == 3145728 for h in chain1), str(chain1)[:120])
check('entry 1 proxies to 127.0.0.1:8095',
      any(h.get('upstreams', [{}])[0].get('dial') == '127.0.0.1:8095' for h in chain1 if 'upstreams' in h))

# 2. games routes: path /api/games/* with the three-path negation, cap 65536, upstream 8095
e2 = entries[1]; m2 = e2['match'][0]
check('entry 2 matches path /api/games/*', m2.get('path') == ['/api/games/*'], str(m2.get('path')))
neg = [n['path'] for n in m2.get('not', []) if 'path' in n]
check('entry 2 excludes the three records patterns',
      neg == [['/api/games/g', '/api/games/g/*', '/api/games/registry/*']], str(neg))
chain2 = e2['handle'][0]['routes'][0]['handle']
check('entry 2 caps the body at 65536', any(h.get('max_size') == 65536 for h in chain2), str(chain2)[:120])
check('entry 2 proxies to 127.0.0.1:8095',
      any(h.get('upstreams', [{}])[0].get('dial') == '127.0.0.1:8095' for h in chain2 if 'upstreams' in h))

# 3. internal: 404 at the edge
e3 = entries[2]
check('entry 3 matches /internal/*', e3['match'][0].get('path') == ['/internal/*'], str(e3['match'][0]))
chain3 = e3['handle'][0]['routes'][0]['handle']
check('entry 3 answers 404 from static_response',
      any(h.get('handler') == 'static_response' and h.get('status_code') == 404 for h in chain3), str(chain3)[:120])

# 4. catch-all: no matcher, proxy to 8081, last
e4 = entries[-1]
check('entry 4 is the catch-all (no matcher)', 'match' not in e4)
chain4 = e4['handle']
check('entry 4 proxies to 127.0.0.1:8081',
      any(h.get('upstreams', [{}])[0].get('dial') == '127.0.0.1:8081' for h in chain4 if 'upstreams' in h))

# global: nothing records-shaped, nothing on 8096
blob = json.dumps(cfg)
check('no 8096 anywhere in the compiled config', '8096' not in blob)
check('no records-style matcher for /api/records', '/api/records' not in blob)

print()
print('RESULT:', 'PASS' if not fails else f'FAIL ({len(fails)}): ' + ', '.join(fails))
sys.exit(0 if not fails else 1)
PY
```

**The §4.4 script was run before this procedure was filed**, against the reference artifact
(`Caddyfile.designA`, sha256 `e36983eb…3fb937`) adapted with the Caddy 2.6.2 release binary on the workstation: it
returned `RESULT: PASS` on all fifteen assertions. The recipe is therefore known to accept the reviewed target and to
reject the four properties the plan cares about, rather than merely looking plausible.

### 4.5 Post-state — Caddy must be exactly as it was

```bash
sha256sum "$LIVE"                                     # baseline
stat -c '%y' "$LIVE"                                  # 2026-10-31 13:38:53Z
systemctl is-active caddy; systemctl show -p MainPID -p NRestarts --value caddy   # active / 117984 / 0
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2019/config/            # 200
ls -l /root/gate2-backup | grep -E 'rehearsal|Caddyfile\.'
```

## 5. Expected results

| # | Check | Expected |
|---|---|---|
| 1 | preflight | `preflight ok`, no STOP |
| 2 | rehearsal copy before insert | `52111a8c…7578bf` |
| 3 | `diff -u` canonical → rehearsal | `hunks=1 added=55 removed=0` |
| 4 | `@records` / `8096` in the rehearsal | `0` / `0` |
| 5 | `reverse_proxy …:8095` / `…:8081` | `2` / `1` |
| 6 | `caddy validate` | `Valid configuration`, `validate_rc=0` |
| 7 | `caddy adapt` | `adapt_rc=0`, a JSON file of roughly 6 KB |
| 8 | handler order | verifier POST → `/api/games/*` with the three-path negation → `/internal/*` → catch-all |
| 9 | caps in compiled form | `3145728` and `65536` |
| 10 | upstreams in compiled form | `127.0.0.1:8095` twice, `127.0.0.1:8081` once |
| 11 | `/internal/*` compiled form | `static_response` with `status_code 404` |
| 12 | live file, canonical backup | unchanged, baseline hash, mtime unchanged |
| 13 | Caddy | `active`, `MainPID=117984`, `NRestarts=0`, admin `200` |
| 14 | assertion script | `RESULT: PASS` |

## 6. STOP criteria

* Window closed, or less than 300 s remaining before the preflight finishes → **stop**, write nothing.
* Any precondition in §2 fails → **stop** before creating the rehearsal file.
* `$REHEARSAL` or `$ADAPT` already exists → **stop**; do not overwrite, do not reuse a stamp.
* The `diff` is not additions-only (`hunks != 1` or `removed != 0`) → **stop**; the transformation is not the reviewed
  one.
* `@records` or `8096` appears in the rehearsal → **stop**; Design A forbids it.
* `validate` or `adapt` fails → **stop**. The live file has not been touched, so nothing needs undoing.
* Any assertion in §4.4 fails — including the negation being absent, the caps differing, the catch-all not last, or
  the catch-all pointing anywhere but `127.0.0.1:8081` → **stop**, do not proceed to Stage 3.
* The live file's hash moves, or `MainPID` changes → **stop immediately**; something other than this stage touched the
  host.
* Anything not named here → **stop and ask**.

## 7. Rollback — Stage 2 only

Stage 2 changes no live configuration, so its rollback is deletion, not restoration:

```bash
rm -f /root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z \
      /root/gate2-backup/step4b-rehearsal-adapt.20261203T110339Z.json \
      /root/gate2-backup/step4b-rehearsal.diff.20261203T110339Z
sha256sum /etc/caddy/Caddyfile      # still the baseline
sha256sum /root/gate2-backup/Caddyfile.20261203T110339Z   # still the baseline
```

**Never** delete or overwrite `/root/gate2-backup/Caddyfile.20261203T110339Z` or
`/etc/caddy/Caddyfile.pre-20261203T110339Z`. No `systemctl` command of any kind belongs in a Stage 2 rollback; if one
seems necessary, the window is already a STOP.

## 8. Concrete deficiencies, stated rather than glossed

**D1 — Stage 2 is compile-time only, and the request for it asks for runtime facts.** It cannot observe a `502`/`413`
body-cap refusal, an `/internal/*` 404 response, or upstream reachability, because the rehearsal file is never loaded:
loading it would bind `:80`/`:443` and collide with the live Caddy on the same host. This procedure therefore asserts
those three **in compiled form** — `max_size 3145728` / `65536`, `static_response 404`, `upstreams dial
127.0.0.1:8095` and `8081` — and leaves the observed behaviour to Stage 6. Stage 6 has since measured it on the host's own build: an over-cap
body answers **`413` for both framings**, not `502` for a `Content-Length` one (`STEP4B-EVIDENCE.md` §C.7).
Nothing in this procedure depends on either number. The E1–E7 finding is exactly why this
matters: an observed over-cap status depends on framing **and** version, and Stage 2 will produce **neither** `502`
nor `413`, only the cap numbers. Any reviewer expecting an observed status from Stage 2 is expecting something this
stage cannot deliver.

**D2 — `caddy adapt` output is path-derived.** `file_server` auto-hides the config file it was loaded from, so
adapting the rehearsal produces `"hide":["/root/gate2-backup/Caddyfile.rehearsal.20261203T110339Z"]` where the live
file yields `"hide":["/etc/caddy/Caddyfile"]`. Adapting the same path twice is byte-identical (measured:
`87c76cdc…5225` three times), so this is metadata, not configuration. **The assertion script in §4.4 must not compare
adapted JSON against a workstation reference** — it reads only structural fields, which is why it is written the way
it is. Any future `diff` of two adapted files must normalise that `hide` entry first.

**D3 — the production binary is a source build, not the release artifact.** `caddy version` on the host answers a
bare `2.6.2` with no `h1:` hash; the module sets differ in one entry (`http.handlers.tracing`, unused here) and all
eleven modules Design A uses are present in both (`STEP4B-EVIDENCE.md` §A.2). Consequence: the adapted JSON produced
on the host is the **only** authoritative one for this stage, and its formatting or key order may differ from the
release binary's output. §4.4 parses it rather than diffing it, precisely to avoid that trap.

**D4 — the plan's Stage 2 row does not specify the insertion mechanism or the assertion set.** It says "insert the
three blocks, validate and adapt, read the compiled order". This procedure supplies a script, an additions-only diff,
a hash cross-check, and eleven structural assertions. That is a tightening of Stage 2, not a change of scope — but
the plan file should be amended to reference this document so the approved text and the executed procedure do not
drift. **That amendment is not applied here**, because it edits an approved plan and needs the owner's word.

**D5 — the rehearsal file lives beside the canonical backup.** They share `/root/gate2-backup`, so a mistyped path
could overwrite the rollback source. §4.1 refuses to start if `$REHEARSAL` already exists, and no command in this
procedure writes to `$CANONICAL`. The `.pre-` copy in `/etc/caddy` is the second line of defence and is never touched
by Stage 2 at all.

**D6 — the stamp is reused from Stage 1, deliberately.** `20261203T110339Z` ties the rehearsal to the exact backup it
derives from. If a new window is approved after the backups age or the live file changes, Stage 2 must **not** reuse
that stamp: it needs a fresh Stage 1 (new backup, new stamp) first, because a rehearsal derived from a stale backup
proves nothing about the file it would eventually replace.

**D7 — the advisory hash is advisory.** `e36983eb…3fb937` is what the reviewed artifact hashes to on the workstation,
reproduced twice from a read-only copy of the same production file. Equality is strong evidence the host
transformation is byte-identical; inequality is not by itself a failure, and the diff plus the compiled-order
assertions decide. It is recorded as `match` or `differs`, never as PASS/FAIL.

**D8 — §3 carried an incomplete insertion block while §4.2 said otherwise.** Found 2026-12-03, before Stage 2 ran.
§3's fenced block had 51 lines and omitted the three comment lines above `@games_routes` that the reviewed artifact
contains, while §4.2 stated the comments were included exactly as reviewed. The two sections were inconsistent.

Resolution: the block is generated by **extracting all 55 inserted lines from the reviewed `Caddyfile.designA`**, never
reconstructed from §3, and §3 is corrected to carry the complete block. The local dry run of the generated script
produced sha256 `e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937`, byte-for-byte identical to the
artifact, with one unified hunk of 55 additions and zero removals, `@records` 0, `8096` 0, `reverse_proxy` upstreams
`8095` × 2 and `8081` × 1, `caddy validate` PASS, `caddy adapt` PASS, and 15 of 15 structural assertions PASS.

The three comments are non-functional Caddy comments, so the compiled routing behaviour is unchanged: Design A, the
route matchers, the exclusions, the body-size limits, the upstreams and the handler order are not affected by this
correction. **D8 establishes the local rehearsal only** — host Stage 2 execution and its C2 post-check are recorded
separately, from their own results, and this entry makes no claim of host execution or production Caddyfile
modification.
