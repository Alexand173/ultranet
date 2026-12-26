# C2.3 korak 5: dva uređaja, od `declare` do settlementa

Napisano 2026-12-25. Ovaj dokument je **plan**, ne izveštaj: korak 5 se ne izvršava ovim putem. Ono što je izvršeno je
korak 3 (tabla i prijava rezultata) i njegov device test na jednom uređaju; ovde je zapisano kako se isti tok proteže na
dva uređaja i šta lokalno može, a šta ne može da se dokaže.

## 1. Šta već postoji i šta se dodaje

`android-app/run-pvp-stake-e2e.sh` (143 linije, zelen 2026-12-24) već radi: dva emulatora, dva novčanika po frazi,
koordinacija preko `adb logcat` markera (`ADDRESS=`, `DECLARED=`, `BOTH_HELD=`), i `curl` provere na servisu. Korak 5 ga
**produžava** — ne pravi novi skript.

```
  A (beli)                     servis                     B (crni)
     │  announce ADDRESS=         │                           │
     │                           │◀── declare + stake ───────│
     │◀── CODE iz logcat-a ──────│                           │
     │── accept + stake ────────▶│                           │
     │                           │── both held ─────────────▶│
     │── start ─────────────────▶│◀── start ─────────────────│
     │── playMyPlies ───────────▶│◀── playMyPlies ───────────│
     │── report (pobednik) ─────▶│                           │
     │                           │◀── report (gubitnik) ─────│  → odbijeno, prikazano, ne pad
     │                           │── match_charges ──────────│
     ▼                           ▼                           ▼
```

## 2. Faze i tvrdnje

| faza | ko | kako | šta se tvrdi |
| --- | --- | --- | --- |
| stake | kao danas | `PvpStakeDeviceTest` role | oba steka `held` |
| start | A i B paralelno | `PvpBoardFlow.begin` | `match_state = playing`; drugi dobija `playing`, ne grešku |
| igra | A i B paralelno | `playMyPlies` — svaki poll-uje transkript i igra **svoje** poteze | transkript raste naizmenično; nijedan plij nije `wrong_mover`; svaki uređaj prikaže tuđi potez (`pvp-board-plies`) |
| kraj | deterministička linija | Scholar's mate | `outcome = white_wins`, `finished` na oba; ekran kaže „You won" / „You lost" |
| prijava | pobednik | dugme `pvp-report` | meč `settled`; `transcript_digest` u odgovoru == onaj iz `GET /moves` |
| dupla prijava | gubitnik | isto dugme | odbijeno (`already_settled` / `match_not_playing`), prikazano; meč ostaje `settled` |
| naplata | host | `curl /matches/…` + `pool-audit` | red u `match_charges`; stanje `queued`/`submitted`/`failed` |
| negativ | A | plij van reda | `not_your_turn`, transkript nepromenjen |

## 3. Šta je jedan uređaj već naučio, a skript mora da poštuje

Tri stvari iz `PvpBoardDeviceTest`-a koje bi dva uređaja ponovile kao greške:

1. **Kod se čita iz ekrana formatiran** („a17a 9b38 …"). `MatchCode.normalize` ga pretvara u id; API traži id. Skript
   čita marker, a ne ekran, pa mora da nosi **normalizovan** kod.
2. **`delay` u `LaunchedEffect` je virtuelno vreme u Compose testu.** `compose.mainClock.advanceTimeBy(3_000)` po
   iteraciji, uz 0,5 s stvarnog vremena za mrežu — inače lobi nikad ne vidi da je protivnik ušao (prvi pokušaj je
   prijavio „lobby se ne osvežava" dok je servis odavno rekao `active`).
3. **Tabla mora da zna da je stigao tuđi plij pre nego što se potpiše sledeći.** Test čeka `pvp-board-plies == "N plies"`,
   ne samo transkript: potpisivanje na osnovu zastarelog broja plijeva traži `wrong_ply`.

## 4. Šta lokalno ne može

Prenos steka do kraja. Naplata je odvojen red (`match_charges`) i worker šalje **unapred potpisan** transfer; test
novčanici na chain 3 nemaju sredstava, pa naplata ostaje `queued`/`failed` sa razlogom, a meč i dalje `settled` — to je
ispravno ponašanje, ne greška.

Zato skript dobija `EXPECT_CHARGE=on|off`:

* `off` (lokalno): tvrdi se `settled` + postojanje reda u `match_charges` + `pool-audit` ga vidi.
* `on` (LIVE): operator jednom finansira dva test novčanika (faucet traži Turnstile, pa to radi čovek), i tada se tvrdi
  `match_charges.state = settled` sa `tx_hash`.

Bez tog flag-a bi svaka tvrdnja o novcu bila pretpostavka.

## 5. Sadržaj skripta (kada se bude pisao)

```
run-pvp-game-e2e.sh
  preflight: /status, oba APK-a, servis na 8095
  start_device A 5554; start_device B 5556; install_on oba
  A announce              → ADDRESS
  B declareAndStake       → DECLARED (kod)
  A acceptAndStake        → BOTH_HELD
  B startGame      &      → PLAYING
  A playMyPlies    &      → GAME_OVER (outcome)
  B playMyPlies    &
  A reportGame            → SETTLED
  B reportGame            → ALREADY_SETTLED (ne pad)
  curl /matches + pool-audit → tvrdnje iz §2
  EXPECT_CHARGE=on → čekaj match_charges.settled + tx_hash
```

## 6. Definition of done za korak 5

- [ ] Dva uređaja odigraju partiju kroz servis, svaki svojim potpisima, i transkript je naizmeničan.
- [ ] Pobednik prijavi i meč je `settled`; gubitnikova prijava je odbijena i prikazana.
- [ ] `EXPECT_CHARGE=off` prolazi lokalno; `on` je dokumentovan kao LIVE korak sa finansiranim novčanicima.
- [ ] Nijedan Rust test, sudijino pravilo, pool računovodstvo ni payout flag nije menjan.
- [ ] Nijedna rola ne pravi novčanik sama: `unlock()` otvara postojeći zapis i odbija ga ako se izvedeni identitet ne
      poklapa sa zapisom. Jedini pisac zapisa u prolazu je `seedWallet` (`@Before`), a `@After` ga briše — to je
      izolacija rola, ne kreiranje novčanika od strane aplikacije.
- [ ] Zapis je isti zapis u svakoj roli na istom uređaju: adresa, `keyHash` i `createdAt` se poklapaju
      (`same_wallet`), a svaka rola koja potpisuje potpisuje tim istim novčanikom (`signed_matches`).
- [ ] `createdAt` je fiksiran u fixture-u (`seededCreatedAtMillis`), pa razlika u njemu znači stvarnu razliku, a ne
      ponovno kreiranje zapisa.

---

## 7. Redosled izvršenja (iz `plan-pvp-settled-key-mismatch`, §5, koraci 1–5)

Dijagnostika iz §3 tog plana je već u kodu, a potpisni mismatch je zatvoren time što svaki uređaj ima svoju frazu
(`PvpStakeDeviceTest.phrase()`, marker `pvpWalletA` samo za A). Ono što sledi je **merenje**, ne istraga.

| # | komanda | šta se tvrdi |
| --- | --- | --- |
| 0 | `. android-app/env.sh`; QA servis na `127.0.0.1:8095` sa svežom `GAMES_DB_PATH` | servis odgovara na `/status`; baza je prazna, pa je svaki red u njoj iz ovog prolaza |
| 1 | `./gradlew :app:testDebugUnitTest` | JVM testovi zeleni, 0 padova |
| 2 | `./gradlew :app:assembleDebug :app:assembleDebugAndroidTest` | oba APK-a postoje pre nego što se uređaji pokrenu |
| 3 | `EXPECT_CHARGE=off ./run-pvp-game-e2e.sh` | `announce → declare → oba steka `held` → start `playing` → 7 plijeva → report` |
| 4 | logcat oba uređaja | `SETTLED=<code>` kod pobednika, `ALREADY_SETTLED` kod gubitnika; `WALLET`/`SIGNED` adrese iste u svim rolama jednog uređaja |
| 5 | `match_charges` + `pool-audit` + `GET /moves` | red za taj meč postoji, `pool-audit` ga vidi, `transcript_digest` iz prijave == `GET /moves` |

`pool-audit` je **podkomanda servisnog binarnog fajla**, ne ruta (`src/bin/ultranet-games.rs`), pa se čita iz
kopije baze napravljene SQLite backup API-jem — servis radi sa WAL-om i kopija je jedini konzistentan čitanj bez
otvaranja žive baze za pisanje.

## 8. P2P provere posle settlementa

| provera | ko | šta dokazuje |
| --- | --- | --- |
| treći pokušaj prijave | gubitnik | `already_recorded`; `transcript_digest` se ne menja (u skriptu) |
| plij van reda (`playOutOfTurn`) | A | `not_your_turn`, transkript nepromenjen — **sledeći potez** |
| prijava sa 3 plija umesto 2 | A | `transcript_mismatch`, ništa upisano — **sledeći potez** |
| reconnect oba uređaja posle `start` | A i B | tabla se vraća iz servisa, ista plija — **sledeći potez** |
| `EXPECT_CHARGE=on` | host | `match_charges.state = settled` + `tx_hash`; traži dva finansirana novčanika, dakle LIVE korak |

---

## 9. Rezultat: 2026-12-26, 07:01–07:02 UTC

Radno stablo `/home/valerian/ultranet-worktrees/chess-live` (grana `fix/chess-verified-per-result`), QA servis na
`127.0.0.1:8095` sa **svežom** bazom `.kombai/tmp/qa-pvp/step5-20261226/games.db`, uređaji `UltraVerse_API_36`
(port 5554) i `UltraVerse_E2E_B` (port 5556). `EXPECT_CHARGE=off`. Meč **`5026d1e8d46de209`**.

### Koraci 1–5

| # | komanda | rezultat |
| --- | --- | --- |
| 1 | `:app:testDebugUnitTest --rerun` | 25 klasa, **219 testova, 0 padova, 0 grešaka**, 07:02 UTC (posle izmena u §9.1) |
| 2 | `:app:assembleDebug :app:assembleDebugAndroidTest` | BUILD SUCCESSFUL, oba APK-a |
| 3 | `EXPECT_CHARGE=off ./run-pvp-game-e2e.sh` | `announce → declare → oba steka held → start playing → 7 plijeva → report`, **PASS**, exit 0 |
| 4 | logcat oba uređaja | `SETTLED=5026d1e8d46de209` (pobednik, beli); `ALREADY_SETTLED=event_already_recorded` (gubitnik, crni) |
| 5 | `match_charges` + `pool-audit` | red `5026d1e8d46de209`, `queued`, 100 jedinica; `pool-audit` ga lista; digests se poklapaju |

PASS linija:

```text
[07:02:21] seven plies played by the two devices themselves
[07:02:24] the loser reports the same game, and the service refuses it as already settled
[07:02:27] one key per device across every role: A 55f7cc8984f1…, B 225f3c24df3c…
[07:02:27] transcript_digest=49dcd2e7a2e16ab2… plies=7 verified=true
[07:02:27] the report bound the transcript the service answers with: 49dcd2e7a2e16ab2…
[07:02:27] the event's own digest (a different quantity): 6bc8c1982157d9b4…
[07:02:29] match_charges: 5026d1e8d46de209 queued, 100 unit(s), 0 attempt(s)
[07:02:29] pool-audit lists 5026d1e8d46de209 as queued
PASS  two devices, seven plies, one report, a refused second report, match 5026d1e8d46de209 settled (EXPECT_CHARGE=off)
```

### Settlement, kako ga baza vidi

```
matches       5026d1e8d46de209  settled  white_wins
match_stakes  pobednik 55f7cc89…5657  charged      ← kladionica je naplaćena
              gubitnik 225f3c24…d118  held         ← njegov stek nije diran
match_charges 5026d1e8d46de209  queued  100  attempts=0  tx_hash=—
pool-audit    queued    5026d1e8d46de209  55f7cc8984…5657 → 225f3c24df…d118  0.000100  0 attempts, never tried
```

`queued` je ispravan ishod za `EXPECT_CHARGE=off`: red nastaje u transakciji koja je meč proglasila `settled`
(`record_signed_event → stake_claim → charge_in_tx`), a transfer nema odakle da se plati jer test novčanici na
chain 3 nemaju sredstava. Raniji prolazi u istoj bazi su isti red završili kao `failed` sa razlogom *„the node
rejected the transfer the payer signed"* — ista činjenica, dva stanja, zavisno od toga da li je worker stigao.

### 9.1 Tri defekta koja je ovaj potez našao i popravio

Zato što su koraci 4 i 5 bili **tvrđeni** a ne logovani, tri provere su se pokazale kao prazne ili pogrešne:

1. **`same_wallet` nije poredio ništa.** `WALLET` linija je nosila ceo Dilithium-5 javni ključ (2 592 B = 5 184 hex
   znaka), a `logcat` seče liniju na 4 000 — `address=` i `createdAt=` nikad nisu stigli u bafer, pa je regex
   nalazio nula redova, a `[ -n "$line" ] || continue` je to pretvorio u prolaz. Sada se loguje
   `address=… createdAt=… keyHash=<32 hex> keyLength=5184`, a **rola bez linije je pad**, ne preskok.
2. **`createdAt` se menjao u svakoj roli.** `@After removeTheSeededWallet()` briše zapis posle svake role, a
   `@Before seedWallet()` ga pravi ponovo sa `deriveIdentity(seed)` koji upisuje „sada". Adresa i ključ su ostajali
   isti (adresa ne zavisi od `createdAtMillis`), a polje koje je *harness sam* generisao izgledalo je kao zamenjen
   novčanik. Sada je `createdAt` fiksiran (`seededCreatedAtMillis`), pa je zapis zaista isti zapis u svakoj roli.
   Ovo **nije** `createWallet()` u aplikaciji i `unlock()` nije menjan.
3. **Dva „digesta" su bila jedna promenljiva.** `Recorded.digest` je događajev digest (preko bajtova događaja), a
   `/moves` odgovara `transcript_digest`-om (preko plijeva). Prva verzija tvrdnje poredila je prvi sa drugim i
   padala je na svakom ispravnom prolazu (`d91a832e…` vs `49dcd2e7…`). `EventReport` sada čita i
   `transcript_digest` (polje koje servis već vraća), `Recorded` ga nosi, a skript tvrdi **transcript** digest.

Promenjeni fajlovi ovog poteza:

```
android-app/run-pvp-game-e2e.sh                                   pool-audit kroz kopiju + match_charges tvrdnja,
                                                                  same_wallet pre settlementa i bez preskoka,
                                                                  transcript_digest iz prijave
android-app/app/src/androidTest/.../PvpStakeDeviceTest.kt         WALLET fingerprint, fiksiran createdAt,
                                                                  TRANSCRIPT= marker
android-app/app/src/main/.../data/GamesApi.kt                     EventReport.transcriptDigest
android-app/app/src/main/.../ui/chess/ChessResignation.kt         Recorded.transcriptDigest
android-app/app/src/main/.../ui/chess/ChessEndingFlow.kt          prosleđuje ga
deploy/games-gate2/PVP-C2.3-STEP5-PLAN.md                         §7, §8, §9
```

Nijedan Rust fajl, `match_payouts`, worker, payout flag ni `WalletController.unlock()` nije menjan. Bez `git add`,
commit-a, push-a, merge-a i deploy-a.

### 9.2 Šta ovaj prolaz ne dokazuje

- `EXPECT_CHARGE=on` (`match_charges.state = settled` + `tx_hash`): traži dva **finansirana** novčanika na chain 3 i
  ljudski faucet. Ostaje LIVE korak.
- Negativne P2P provere iz §8 (plij van reda, prijava sa 3 plija, reconnect posle `start`): nisu deo koraka 1–5.
- Zapažanje bez popravke: `failed` red nosi `attempts = 0` iako nosi razlog pokušaja. Ili worker ne broji prvi
  pokušaj, ili se neuspeh upisuje pre nego što se pokušaj evidentira. Nije dirano — menja `match_payouts`, ne ovaj
  korak.


