# Faza 4 na živom servisu, i prelaz na Fazu 5 — checklist i runbook

Ovo je operativni list, ne predlog. Redosled je obavezan: paket ne može bez šeme, registracija ne može bez
potpisa vlasnika, odobrenje ne može bez registracije, nagrada ne može bez odobrenog sudije i napunjeng pool-a.
Svaki korak ima svoj dokaz; korak bez dokaza nije završen.

Worktree: `/home/valerian/ultranet-worktrees/chess-live`. Sve komande se puštaju iz njega.

---

## Deo A — Faza 4: verifier verzija 2 na živom servisu

### A.0 Šta je već dokazano (ne ponavlja se)

| Šta | Dokaz |
|---|---|
| modul je isti i reproducibilan | `3ab9b9de…`, 41.785 B, `--verify` prolazi |
| P3 paket je verzija 2 | 24 vektora, `result/v2`, 14/14 testova |
| skripta sastavlja telo i odbija nesklad | `scripts/p32-chess-submit.py` |
| telo prolazi servis | ispravan potpis, ne-vlasnik → `403 only the current owner of AppChain #3 may do that` |
| potpis ide nad bajtovima | potpis preko heks teksta → `401 proof_invalid` |
| registracija i odobrenje rade | na ledger stubu: `c74b63bb…` `submitted` → self-approval odbijen → `approved`, 24 vektora izvršena |

Nepoznanica je samo jedna: **vlasnički ključ lanca #3**.

### A.1 Preduslovi (sve mora da važi pre potpisa)

- [ ] `python3 scripts/p32-chess-package.py --check` — paket je tekući
- [ ] `ADAPTERS=chess-referee ./scripts/build-adapters.sh --verify` — modul `3ab9b9de…`
- [ ] ključ vlasnika lanca 3 je pri ruci; adresu proveri **u tom trenutku**:
      `curl -s https://api.ultranetwork.cc/api/appchain/ledger/3 | python3 -c "import json,sys;print(json.load(sys.stdin)['chain']['owner'])"`
      (vlasnik se čita živo; ako se promenio, ključ koji imaš više nije vlasnički)
- [ ] `GAMES_NODE_API_BASE_URL` instaliranog servisa gleda isti ledger
- [ ] verzija 1 je i dalje `approved`: `ultranet-games verifier-list`

### A.2 Potpis i podnošenje (jedan prozor, 300 s)

```bash
NONCE=$(python3 -c "import os;print(os.urandom(16).hex())")   # 16–64 MALA heks slova
TS=$(date +%s)                                                 # svež, ne iz keša
python3 scripts/p32-chess-package.py --digest "$NONCE" "$TS"    # -> DIGEST

# potpis: Dilithium-5 nad 32 BAJTA digesta, vlasničkim ključem
#   sig = dilithium5.sign(bytes.fromhex(DIGEST), OWNER_SECRET_KEY)      # 4627 B
#   pk  = 2592 B

python3 scripts/p32-chess-submit.py \
    --digest "$DIGEST" --nonce "$NONCE" --timestamp "$TS" \
    --public-key owner-pk.hex --signature owner-sig.hex \
    --post https://<servis>/api/games/verifiers
```

Skripta odbija: digest koji ne odgovara paketu pri tom nonce-u i timestamp-u, nonce van formata, timestamp van
prozora (ispiše odstupanje u sekundama), zastareo paket, `http` van loopback-a.

### A.3 Odobrenje (host, druga adresa)

```bash
ultranet-games verifier-approve \
    --id <verifier_id iz A.2> \
    --module src/games/adapters/chess-referee.wasm \
    --operator <64-hex adresa različita od podnosioca>
```

Odobrenje **izvršava 24 vektora** u jednoj transakciji. Ista adresa kao podnosilac je odbijena
(„a verifier's submitter cannot approve it").

### A.4 Dokazi koji se traže posle A.3

- [ ] `verifier-list`: `v2 approved`, `approved by <druga>`, `revoked_at` prazan; **`v1` netaknut `approved`**
- [ ] `GET /api/games/verifiers/<id>/test-vectors` vraća **24** vektora
- [ ] stvarna anti partija (≥10 poteza, pobeda belog) kroz servis: u `wins` red `verified = 1`,
      `evidence.module_hash = 3ab9b9de…`
- [ ] negativno: anti partija sa **v1** payload-om odbijena **pre** referee-a

### A.5 Ako nešto padne

| Simptom | Uzrok | Popravka |
|---|---|---|
| `401 proof_invalid` (skripta je digest proverila) | potpis preko heks teksta, ili pogrešan ključ | potpiši `bytes.fromhex(digest)` |
| `403 only the current owner…` | ključ nije vlasnik **u tom trenutku** | vlasnički ključ, ne keširan |
| `403` posle uspešnog `--digest` | sat hosta iza servisa | ponovo potpiši svežim `date +%s` |
| `404 that AppChain is not registered` | `GAMES_NODE_API_BASE_URL` ne gleda pravi ledger | proveri env jedinice |
| `verifier-approve` ne nađe red | CLI gleda drugi `GAMES_DB_PATH` | isti put kao servis |

**Povratak:** `ultranet-games verifier-revoke --id <v2> --reason "..."` — v1 ostaje `approved`, servis se vraća
na starog sudiju bez deploy-a.

---

## Deo B — Prelaz na Fazu 5 (nagrade)

### B.0 Šta je u kodu spremno, a šta nije

Spremno: pool ledger, `reserve_in`, politike, depozit/povlačenje, payout worker, `pool-audit`,
`pools-unfreeze`, i **PvP veza** (`matches::stake_digest` / `verify_stake`, `match_stakes`, `match_charges`,
`stake_charge`) sa šemom **26**.

Nije spremno (i zato se ne uključuje):
- PvP naplata nema **svoj korak u worker-u** koji šalje već potpisan transfer i prati potvrdu. Do tada
  `stake_charge` upisuje `queued` i tu se zaustavlja.
- Klijenti ne šalju ulog (Web/Android): potpisivanje veze + transfera je posao klijenta.
- `catalog_economics` još javlja `rewards_enabled: false`.

### B.1 Redosled uključivanja (svaki korak je odvojena odluka)

1. **Šema 26 na kopiji baze.** `ultranet-games backup --to /var/backups/ultranet-games/pre-26.db`, pa otvori
   kopiju novim binarijem i proveri `status`. Migracija je aditivna (dve tabele), ali se ne pušta prvi put na
   živu bazu.
2. **Pool napunjen i proveren.** `pool-audit` pokazuje `funded` iz potvrđenog L1 transfera, `available` > 0,
   `books` reconcile; `frozen: no`.
3. **Politika predložena (vlasnik) i odobrena (operator).** `reward_units = 100`, `eligible_outcomes = win`,
   `per_player_per_day = 100`, `per_game_per_day` = dnevni budžet igre, `effective_from` u budućnosti.
   Predlog je potpisan HTTP poziv (`policy-propose`), odluka nosi `X-Games-Operator-Token`.
4. **Verifier verzija 2 odobrena** (Deo A) — bez toga `reserve_in` odbija svaki rezultat kao `NotVerified`.
5. **`GAMES_CHESS_PAYS=true`, poslednje.** Tek kada su 2, 3 i 4 dokazani. Ovo je jedini prekidač koji pušta
   novac; ne uključuje se „usput".
6. **Prva prava nagrada.** Jedna Classic, jedna Random, jedna Anti pobeda: sve tri `100` jedinica, sve tri iz
   **istog** pool-a, sve tri vidljive u `pool-audit` kao `reserved` → `paid`. Dnevni limit: 101. pobeda istog
   igrača ne plaća.

### B.2 Granice koje ostaju i posle uključivanja

- nema zajedničkog UltraNet reward wallet-a; jedan game pool ne finansira drugi;
- nema isplate pre potvrđenog L1 finansiranja pool-a;
- PvP naplata ne dira pool accounting (nema `reserved`/`paid` reda za nju);
- 100 je **base units** (0,000100 ULTRA); `MAX_REWARD_UNITS = 1.000` se ne menja;
- zamrznut pool se odmrznjava samo `pools-unfreeze`, sa razlogom i tek kad wallet pokriva sve obaveze.

### B.3 PvP — pravilo koje kod već nosi

| Pravilo | Gde je izvršeno |
|---|---|
| veza nosi match_id, platioca, primaoca, 100 jedinica, nonce i rok | `matches::stake_digest` — sva polja su u digestu |
| potpisuje je samo platilac | `verify_stake`: adresa se **izvodi** iz ključa, ne čita iz poruke |
| jedan ulog po wallet-u po partiji | `match_stakes` PK `(match_id, payer)` |
| jedna naplata po završetku | `match_charges` PK `match_id`; ponovni izveštaj vraća isti red |
| samo za pobedu potvrđenu od referee-a, uključujući predaju | `stake_charge` traži pobednika i gubitnika; predaja je pobeda |
| nikad za remi, prekid ili disconnect | remi nema pobednika → `Invalid`; prekid ne stiže do referee-a |
| istekao ulog se ne šalje | `stakes_release_expired`, pa `stake_charge` → `Conflict` |
| uplata ide baš onome koga ulog imenuje | `payee != winner → Mismatch` |
| jedan finish = jedan transfer | ključ u bazi + nonce na lancu |

Ne uključivati PvP u produkciju dok worker ne šalje i ne potvrđuje taj transfer.

---

## Deo C — Sign-off

| Korak | Dokaz (link/paste) | Ko | Kad |
|---|---|---|---|
| A.2 podnošenje | `verifier_id`, HTTP 200 | | |
| A.3 odobrenje | `verifier-list` red `approved` | | |
| A.4 stvarna partija | `wins` red: `verified=1`, `module_hash` | | |
| B.1.1 šema 26 | `status` na kopiji | | |
| B.1.2 pool | `pool-audit` izlaz | | |
| B.1.3 politika | `verifier-list` + politika v1 `approved` | | |
| B.1.5 zastavica | env izmena + restart + `status` | | |
| B.1.6 prve tri nagrade | `pool-audit`: `reserved`→`paid` ×3 | | |
