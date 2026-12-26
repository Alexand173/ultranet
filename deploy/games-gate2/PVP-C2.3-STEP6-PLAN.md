# C2.3 korak 6: tri negativne P2P provere

Napisano 2026-12-26, posle koraka 5 (`PVP-C2.3-STEP5-PLAN.md`, §8 i §9). Ovaj dokument je **plan**. Ono što korak 5
dokazuje je srećan put: dva uređaja odigraju partiju, pobednik prijavi, gubitnik bude odbijen, naplata dobije red.
Tri provere koje ostaju su one u kojima servis treba da **odbije** i da se pri tom ništa ne promeni.

Nijedan Rust fajl se ne menja da bi ove provere prošle. Ako neka padne, to je nalaz o servisu, ne razlog da se
tvrdnja ublaži.

## 1. Šta se dodaje, u odnosu na sadašnji prolaz

| provera | šta se tvrdi | zašto sada nije dokazano |
| --- | --- | --- |
| N1 plij van reda | servis odgovara `not_your_turn`; transkript i njegov `transcript_digest` se ne menjaju | skript nikad ne pokuša nedozvoljen plij |
| N2 prijava kraćeg transkripta | servis odgovara `transcript_mismatch`; meč ostaje `playing` i ništa nije upisano | prijava se uvek šalje sa tačnim brojem plijeva |
| N3 reconnect posle `start` | nov proces pročita meč i transkript i dobije istu ploču — stanje je servisovo, ne iz memorije procesa | role se pokreću po jednom; niko ne čita meč drugi put |

Sve tri se izvode **na postojećem** `PvpStakeDeviceTest` i **postojećem** `run-pvp-game-e2e.sh`. Ne pravi se novi
skript i ne pokreće treći emulator.

## 2. Novi redosled skripta

```
announce (A) ─ declare + stake (B) ─ accept + stake (A) ─ oba steka held ─ start (B)
      │
      ├── N3a  reconnect (B)   pvpExpectPlies=0     → meč playing, 0 plijeva, turn=white
      ├── N1   playOutOfTurn (A)                    → not_your_turn, digest nepromenjen
      ├── playMyPlies A i B paralelno                → 7 plijeva
      ├── N3b  reconnect (B)   pvpExpectPlies=7     → ista tabla iz transkripta, finished
      ├── N2   reportShort (B)                      → transcript_mismatch, meč i dalje playing
      └── reportGame (pobednik) → SETTLED ─ reportGame (gubitnik) → ALREADY_SETTLED
                                    └── pa tvrdnje iz koraka 5: identitet, digest, match_charges, pool-audit
```

Redosled je namerni deo tvrdnje: N2 ide **pre** prave prijave, pa činjenica da meč posle nje postaje `settled`
dokazuje da odbijena prijava nije ništa upisala. Isto važi za N1 — plij van reda ide **pre** igre, pa je transkript
posle njega još uvek prazan i poređenje je tačno, a ne „nije se promenio mnogo".

## 3. Šta se dodaje u `PvpStakeDeviceTest`

Tri nove `@Test` metode, svaka pod `assumeTrue(role() == "…")`, po istom obrascu kao `declareAndStake`/`playMyPlies`:
`unlocked()` za novčanik, `boardFlow(controller, chainId())` za potpisivanje, `api` za čitanje.

### N1 `playOutOfTurn`

```kotlin
@Test
fun playOutOfTurn() {
    assumeTrue(role() == "outOfTurn")
    // Na plij 0 je na potezu beli. Uređaj koji je crni potpisuje svoj plij i servis ga odbija zato što nije
    // njegov red — potpis je njegov, pa odbijanje ne može biti o ključu.
    ...
    when (val answer = flow.play(...)) {
        is PvpPlyOutcome.NotYourTurn -> Log.i(TAG, "OUT_OF_TURN=not_your_turn")
        is PvpPlyOutcome.Refused     -> Log.i(TAG, "OUT_OF_TURN=${answer.code}")   // pad u skriptu
        else -> throw AssertionError("a ply out of turn was not refused: $answer")
    }
}
```

Ključna sitnica: plij se potpisuje **svojim** ključem za sopstvenu stranu. Da se potpisuje kao protivnik, servis bi
odbio potpis, a ne red — i tvrdnja bi dokazala pogrešnu stvar.

Skript, pre i posle:

```bash
BEFORE=$(digest_of "$CODE")
run_for "$A" playOutOfTurn -e pvpRole outOfTurn -e pvpCode "$CODE" -e pvpSide "$A_SIDE"
[ "$(marker "$A" "OUT_OF_TURN")" = "not_your_turn" ] || die "the ply out of turn was not refused as out of turn"
[ "$(digest_of "$CODE")" = "$BEFORE" ] || die "a refused ply moved the transcript"
[ "$(plies_of "$CODE")" = "0" ] || die "a refused ply was stored"
```

### N2 `reportShort`

```kotlin
@Test
fun reportShort() {
    assumeTrue(role() == "shortReport")
    // Isti potpis, isti novčanik, ista partija — ali payload nosi prva tri poteza umesto sedam. Servis vezuje
    // payload za transkript koji drži, pa ovo mora biti odbijeno pre nego što se ijedan red upiše.
    val claim = ChessPayload.claimFor(finished, side)
    val short = ChessGameSnapshot(..., moves = moves.take(3), ...)
    val outcome = reportChessResult(controller = controller, gamesApi = api, snapshot = short, claim = claim)
    when (outcome) {
        is ChessResignOutcome.Refused -> Log.i(TAG, "SHORT_REPORT=${outcome.code}")
        else -> throw AssertionError("a three-ply report of a seven-ply game was not refused: $outcome")
    }
}
```

Skript tvrdi **kod**, ne samo odbijanje (`transcript_mismatch`, `service.rs:279`), i to da meč posle toga još nije
`settled`, a `transcript_digest` je isti. Posle toga ide normalna prijava pobednika; ako ona uspe, odbijena prijava
nije ostavila ni red ni događaj.

### N3 `reconnect`

Jedna rola, dva poziva, argument odlučuje šta se očekuje:

```kotlin
@Test
fun reconnect() {
    assumeTrue(role() == "reconnect")
    val expected = argument("pvpExpectPlies")?.toInt() ?: error("pvpExpectPlies is required")
    // Nov proces: nema ploče u memoriji. Sve što zna je ono što servis kaže, što je i tvrdnja.
    val report = await("a transcript") { (api.matchMoves(CHESS_REGISTRY_ID, code) as? GamesResult.Ok)?.value }
    assertEquals(expected, report.plies)
    Log.i(TAG, "RECONNECTED=${report.plies} state=${report.matchState} turn=${report.turn} finished=${report.finished}")
}
```

Skript poređenje drži prema `/moves`, a ne prema sopstvenoj prethodnoj vrednosti:

```bash
run_for "$B" reconnect -e pvpRole reconnect -e pvpCode "$CODE" -e pvpExpectPlies 0
B_MOVES=$(curl -fsS "$MATCH_URL/moves")
printf '%s' "$B_MOVES" | grep -q '"plies":0' || die "the match is not at zero plies after start"
# … isto sa 7 posle playMyPlies
```

Dva mesta su namerno: `plies=0` posle `start` dokazuje da se prazna tabla vrati iz servisa, a `plies=7` posle igre
dokazuje da se **odigrana** tabla vrati iz transkripta. Drugo je jače i zato ne može biti jedino — prvo hvata
slučaj da se ploča „vraća" iz pogrešnog mesta.

## 4. Šta se ne menja

- Nijedan Rust fajl: `not_your_turn` (`service.rs:277`) i `transcript_mismatch` (`service.rs:279`) već postoje.
- Nijedan produkcijski Kotlin fajl: sve tri role koriste `PvpBoardFlow`, `reportChessResult` i `api` kakvi su.
- `match_charges`, `pool-audit`, `EXPECT_CHARGE` i sve tvrdnje koraka 5 ostaju na kraju i moraju ostati zelene.

## 5. Definition of done

- [ ] N1: `OUT_OF_TURN=not_your_turn`, `plies` i `transcript_digest` nepromenjeni.
- [ ] N2: `SHORT_REPORT=transcript_mismatch`, meč posle toga još `playing`, digest nepromenjen, a prava prijava
      zatim `settled` — dakle odbijena prijava nije upisala ni događaj ni naplatu.
- [ ] N3: oba `reconnect` prolaza (0 i 7 plijeva) vide ono što `/moves` kaže, u svežem procesu.
- [ ] Sve tvrdnje koraka 5 i dalje prolaze u istom prolazu (identitet, digest, `match_charges`, `pool-audit`).
- [ ] 219 JVM testova zeleno; `EXPECT_CHARGE=off` PASS na dva emulatora.
- [ ] Bez izmena u Rust-u, `match_payouts`, worker-u i payout flag-u; bez commit-a dok se rezultat ne pregleda.

## 6. Rizici

| rizik | kako se vidi | šta onda |
| --- | --- | --- |
| strane dodeljuje servis, ne skript | `A_SIDE` iz `MATCH_URL` | N1 uvek koristi `pvpSide` koji je skript pročitao, nikad pretpostavku |
| N2 payload nije potpisan pravim ključem | odbijanje stiže sa drugim kodom | tvrdi se `transcript_mismatch`; drugi kod je nalaz, ne prolaz |
| `reconnect` na 7 plijeva pre nego što je partija gotova | `finished=false` u markeru | N3b ide tek posle oba `playMyPlies` |
| servis odbije plij zbog potpisa, ne reda | `OUT_OF_TURN` nosi drugi kod | N1 potpisuje svojim ključem za svoju stranu |

---

## 7. Rezultat: 2026-12-26, 07:30–07:31 UTC

Isti QA servis na `127.0.0.1:8095`, sveža baza `.kombai/tmp/qa-pvp/step5-20261226/games-step6.db`,
`EXPECT_CHARGE=off`. Meč **`f44ce39b6d66138a`**, A (5554) crni `55f7cc89…`, B (5556) beli `225f3c24…` — strane je
opet dodelio servis, ne skript.

### Tri provere, sa odgovorima servisa

```text
[07:31:20] a fresh process on B reads the match back from the service
[07:31:22] the black device plays a ply that is not its own
[07:31:25] the refused ply left the transcript at 0 plies, same digest
[07:31:36] seven plies played by the two devices themselves
[07:31:36] a fresh process on B rebuilds the finished game from the transcript alone
[07:31:39] the loser reports the same game with three plies instead of seven
[07:31:41] the short report was refused, and the match is still playing
```

Markeri iz logcat-a:

```text
RECONNECTED=0 state=playing turn=white finished=false moves=0
RECONNECTED=7 state=playing turn=black finished=true  moves=7
OUT_OF_TURN=not_your_turn
SHORT_REPORT=transcript_mismatch
```

### Šta baza kaže o odbijenim zahtevima

```
signed_events  tačno jedan red za meč: ('f44ce39b6d66138a', 'result', 'white_wins')
matches        settled / white_wins          ← a posle odbijene prijave bio je još `playing`
match_stakes   winner charged, loser held
match_charges  failed, 100 units             ← worker je pokušao posle prolaza
```

Jedan red u `signed_events` je ono što korak 5 nije mogao da dokaže: kratka prijava nije upisala ni događaj, a meč je
posle nje bio `playing` i tek ju je prava prijava proglasila `settled`.

### Sve tvrdnje koraka 5 i dalje prolaze u istom prolazu

`one key per device across every role: A 55f7cc89…, B 225f3c24…` · `transcript_digest=49dcd2e7…` koji se poklapa sa
`/moves` · `match_charges: f44ce39b6d66138a queued, 100 unit(s)` · `pool-audit lists f44ce39b6d66138a as queued`.
`PASS`, exit 0. JVM: 219 testova, 0 padova (isti broj — nijedan JVM izvor nije menjan).

### Dva defekta koja je ovaj prolaz našao u skriptu, ne u servisu

1. **Ime role nije isto što i ime metode.** `same_wallet` gradi ime fajla od *metode* (`build/e2e-$serial-$role.logcat`),
   a prvi put je dobio ime markera (`outOfTurn`), pa je tražio fajl koji ne postoji. Sada se prosleđuju imena metoda
   (`playOutOfTurn`, `reportShort`, `reconnect`).
2. **`role=[a-z]*` ne čita camelCase.** Kada je fajl bio pravi, linija `WALLET role=outOfTurn …` nije matchovala,
   jer je `[a-z]*` stao na velikom `O` — pa je provera prijavila da linije nema. Obrazac je sada `[A-Za-z]*`, u
   `same_wallet` i u `signed_matches`.

Oba su padala kao *lažni nalaz o novčaniku*, što je i bio cilj stroge provere: bolje da padne na svom imenu nego da
prođe bez gledanja.

### Izmene ovog koraka

```
android-app/app/src/androidTest/.../PvpStakeDeviceTest.kt   playOutOfTurn, reportShort, reconnect, SHORT_PLIES
android-app/run-pvp-game-e2e.sh                            N1/N2/N3a/N3b blokovi, moves_field, imena rola, regex
deploy/games-gate2/PVP-C2.3-STEP6-PLAN.md                  ovaj zapis
```

Nijedan Rust fajl i nijedan produkcijski Kotlin fajl. Bez commit-a — rezultat se prvo pregleda.
