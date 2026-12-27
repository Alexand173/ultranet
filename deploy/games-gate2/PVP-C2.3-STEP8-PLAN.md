# C2.3 korak 8: lokalna provera uslova transfera pre potpisivanja

Napisano 2026-12-26, posle koraka 7 (§9). Ovaj dokument je **plan**. Korak 7 je platio jednu partiju da bi otkrio
da envelope sa `gas_limit = 21 000` ne može biti minovan; ovaj korak pretvara to saznanje u proveru koja se dešava
**pre** nego što se potpis potroši.

## 1. Šta se desilo i zašto lokalna provera

```
telefon potpiše ulog (gas_limit 21 000)
        │
        ├─ servis prihvati i sačuva envelope            ← ovde je izgubljeno: potpis je već potrošen
        ├─ partija se odigra, meč `settled`
        └─ worker pošalje envelope → node: „Gas limit is too low! Required: 81475"
                                        → match_charges = failed, ulog `charged`, novac nije otišao
```

`gas_limit` je **unutar potpisa**, pa nijedna strana posle potpisivanja ne može ništa da popravi. Cena greške nije
samo jedan meč: ulog je označen kao iskorišćen, a gubitnik i dalje ima svoj novac — stanje koje traži čoveka.
Jedina odbrana koja nešto vredi je da telefon **ne potpiše** takav envelope.

## 2. Gde provera pripada

`PvpStakeFlow.build` već ima tačno to mesto, i ne treba mu nov izlaz:

```kotlin
// PvpStakeFlow.kt:215
request.problem(now)?.let { return Built.BadTerms(it) }     // → PvpStakeOutcome.Refused("bad_terms", …)
val payload = sign(request) ?: return Built.Unsigned        // potpis se troši tek posle ovoga
```

`MatchStakeRequest.problem()` je opisan kao „the same four rules the service applies without the signature"
(`MatchStake.kt:39`). Tu se dodaju dva pravila koja servis primenjuje **tek u lancu**, pa ih danas niko ne proverava:

| pravilo | šta node kaže kad padne | posledica danas |
| --- | --- | --- |
| `gas_limit ≥ calculate_gas()` | „Gas limit is too low! Required: 81475" | ulog potrošen, naplata `failed` |
| `fee ≥ max(1, amount/100)` | „Fee is too low! Minimum: 1" | isto — nijedna provera ne postoji |

Druga je nova: dok se pisalo ovaj plan, `problem()` je pregledan i **nema proveru fee minimuma**, iako je pravilo
deterministično i poznaто (`UltraBlockchain::minimum_transfer_fee`, `lib.rs:1614`).

## 3. Formula, izvedena a ne prepisana

`calculate_gas()` (`lib.rs:1058`) sabira četiri dela, i sva četiri su poznata telefonu:

```
21 000  base
+ 50 000  zk proof — /api/transaction uvek prikači Groth16 dokaz (api.rs:717), pa je `zk_proof.len() > 0`
+ 10 000  nullifier
+ (64 + 64 + 4 627) / 10 = 475      pošiljalac + primalac + Dilithium-5 potpis
= 81 475
```

`zk_gas` nije u pregledu na prvi pogled: dokaz se ne šalje iz telefona, nego ga **node napravi** pri prijemu
transakcije. Ako se to promeni, formula se menja za 50 000 — zato se izvodi iz imenovanih konstanti, a ne upisuje
kao `81_475`:

```kotlin
/** `Transaction::calculate_gas()` for the transfer a stake is, from the parts this app owns. */
internal const val TRANSFER_BASE_GAS = 21_000L
internal const val TRANSFER_ZK_GAS = 50_000L          // the node attaches a Groth16 proof to every transfer
internal const val TRANSFER_NULLIFIER_GAS = 10_000L

internal fun requiredTransferGas(
    signatureBytes: Int = DILITHIUM_SIGNATURE_BYTES,
    addressBytes: Int = 64,
): Long = TRANSFER_BASE_GAS + TRANSFER_ZK_GAS + TRANSFER_NULLIFIER_GAS +
    (2 * addressBytes + signatureBytes) / 10

/** `UltraBlockchain::minimum_transfer_fee`, for the amount this stake moves. */
internal fun minimumTransferFee(amountUnits: Long): Long = maxOf(1L, amountUnits / 100)
```

Pravila u `MatchStakeRequest.problem()`:

```kotlin
gasLimit < requiredTransferGas() ->
    "The node would refuse this transfer: it needs a gas limit of at least ${requiredTransferGas()}, and these " +
    "terms say $gasLimit. Nothing was signed."
fee < minimumTransferFee(amountUnits) ->
    "The node would refuse this transfer: the fee for $amountUnits base units is at least " +
    "${minimumTransferFee(amountUnits)}, and these terms say $fee. Nothing was signed."
```

Poruka imenuje broj koji nedostaje, jer jedino što se iz nje može popraviti je taj broj.

## 4. Šta se još menja, i šta ne

- `StakeTerms.stakeTermsOf` već odbija `gasLimit <= 0` i pogrešan iznos. Ostaje kakav je; provera u `problem()`
  pokriva i slučaj kada node vrati broj koji je pozitivan a premali.
- **Ne** dodaje se nov `PvpStakeOutcome`: `bad_terms` već postoji i ekran ga prikazuje.
- **Ne** menja se ništa u Rust-u: `calculate_gas`, `minimum_transfer_fee` i `/api/transaction` ostaju isti.
- Test fiksturi koji danas nose `ULTRA_GAS_LIMIT` (korak 7) ostaju; jedan test **namerno** koristi 21 000 kao
  negativan slučaj.

## 5. Testovi

| test | gde | šta tvrdi |
| --- | --- | --- |
| `requiredTransferGas() == 81_475` | JVM, `MatchStakeTest` | formula i konstante se poklapaju sa onim što node traži danas; ako padne, promenio se model gasa i to je odluka, ne popravka |
| `minimumTransferFee(100) == 1`, `(0) == 1`, `(10 000) == 100` | JVM | ista granica koju node primenjuje |
| `problem()` sa `gasLimit = 21 000` | JVM | vraća poruku sa 81 475 u sebi |
| `problem()` sa `fee = 0` | JVM | vraća poruku sa minimumom |
| `PvpStakeFlowTest`: terms sa 21 000 | JVM, flow | `Refused("bad_terms")` i **signer nije pozvan** — dokaz da potpis nije potrošen |
| device: `PvpStakeDeviceTest` sa ispravnim `ULTRA_GAS_LIMIT` | androidTest | i dalje prolazi (korak 7) |

## 6. Definition of done

- [ ] `problem()` odbija `gas_limit` pod `requiredTransferGas()` i `fee` pod `minimumTransferFee()`, sa brojevima u poruci.
- [ ] Potpis se ne troši: `PvpStakeFlowTest` pokazuje da signer nije pozvan za oba slučaja.
- [ ] `requiredTransferGas()` i `minimumTransferFee()` imaju testove koji pinuju današnje vrednosti.
- [ ] Nijedan Rust fajl, nijedan izlaz iz `PvpStakeOutcome`, nijedan ekran nije menjan.
- [ ] `219+` JVM testova zeleno; `EXPECT_CHARGE=off` prolaz na dva emulatora i dalje `PASS`.
- [ ] Zapis u ovaj dokument posle izvršenja.

## 7. Rizici

| rizik | kako se vidi | šta onda |
| --- | --- | --- |
| node prestane da prikačinje zk dokaz | `requiredTransferGas()` je 50 000 prevelik → odbija se validan ulog | provera je konzervativna; spustiti `TRANSFER_ZK_GAS` posle merenja, ne naslepo |
| node doda još jedan član gasa | naplata padne sa „required: N" većim od 81 475 | podići formulu; poruka iz koraka 7 već nosi broj |
| Dilithium potpis promeni veličinu | `requiredTransferGas()` se sam pomeri | test koji pinuje 81 475 pada i traži pregled |
| fee minimum se promeni | isto | isto |

## 8. Šta ostaje do deploy-a (pregled, nije deo ovog koraka)

Ovaj korak ne deployuje ništa. Redosled kojim se ovo delo zatvara:

1. **Ovaj plan izvršen i commit-ovan** na `fix/chess-verified-per-result` (kao koraci 5–7).
2. **Push grane i PR ka `main`** — CI se pokreće samo na `main` i na PR-ovima; push grane sam ne pokreće ništa.
3. **CI:** Windows suite je najduži korak; push tokom nje otkazuje run (`cancel-in-progress`), pa se ne push-uje dok se čeka.
4. **`main` push koji dira `website/**` deployuje sajt** — ovaj rad ne dira `website/`, pa nema deploy-a sajta.
5. **Games servis se ne deployuje ovim putem.** Sve u koracima 5–7 je QA lokalno; produkcijski `ultranet-games` je
   zasebna instalacija (`--bin ultranet-games`), i ovaj rad ne menja ni jednu liniju Rust-a.
6. **Android APK:** `release` varijanta na disku je debug-potpisana (`CN=Android Debug`); zvanično potpisan artefakt
   ne postoji. Ako ovo treba korisnicima, to je odvojen korak sa ključem, ne nastavak ovog.
7. **Dokumenti:** `PVP-C2.3-STEP5/6/7/8-PLAN.md` ostaju u repou kao zapis; jedini „release note" koji treba je
   rečenica u PR-u: naplata PvP-a je prvi put dokazana do lanca, i gas limit uloga je morao da bude ispravljen.

Ništa od 1–7 se ne izvršava bez odobrenja; push i merge su odvojene odluke od plana.

---

## 9. Rezultat: 2026-12-26, 08:21–08:24 UTC

`MatchStake` sada nosi tri imenovane konstante gasa, `requiredTransferGas()` (**81 475**) i `minimumTransferFee()`,
a `MatchStakeRequest.problem()` odbija oba slučaja pre potpisa:

```text
The node would refuse this transfer: it needs a gas limit of at least 81475, and these terms say 21000.
Nothing was signed.
The node would refuse this transfer: the fee for 100 base units is at least 1, and these terms say 0.
Nothing was signed.
```

| provera | rezultat |
| --- | --- |
| `:app:testDebugUnitTest --rerun` | **221 testa, 0 padova** (219 + 2 nova) |
| `requiredTransferGas() == 81_475`, `minimumTransferFee()` 1/1/100 | `theLedgerFloorForAStakeIsPinned` |
| `problem()` sa 21 000 i sa fee 0 | `aStakeTheServiceWouldRefuseIsRefusedBeforeSigning` |
| potpis se ne troši | `aGasLimitTheLedgerRefusesIsNeverSigned`: `Refused("bad_terms")`, `recorder.requests` prazan |
| `:app:assembleDebug :app:assembleDebugAndroidTest` | zeleno |
| `EXPECT_CHARGE=off ./run-pvp-game-e2e.sh` | **PASS**, meč `afdaf0cecaae89c8`, naplata `queued` |

### 9.1 Guard je odmah opravdao sebe: našao je isti bug u JVM fiksturu

`PvpStakeFlowTest` je kao podrazumevane terms imao `gasLimit = 21_000`. Sa guard-om bi **svaki** test koji potpisuje
bio odbijen sa `bad_terms` — dakle ista greška kao u tri device fikstura iz koraka 7, samo na JVM strani. Fikstur je
sada `ULTRA_GAS_LIMIT`, a 21 000 postoji samo u negativnom testu. Da guard nije napisan, taj fikstur bi i dalje
„prolazio" jer nikad ne stigne do lanca.

### 9.2 Zašto `fee = 10` u fiksturima nije menjan

`src/games/matches.rs` pinuje envelope sa `"fee":10` i `"gas_limit":100000`, a `MatchStakeTest` i
`website/src/lib/match-stake.test.ts` tvrde **iste bajtove** (`aa9a5035…`). Node za 100 jedinica inače daje fee **1**
(`/api/transaction/estimate`), pa je finansirani prolaz pomerio saldo za **110**, a ne 101 — razlika je fikstura, ne
ponašanje. Promena na 1 oborila bi pin preko tri implementacije, pa je ostalo kako je, i ovde zapisano.

### 9.3 Šta ostaje otvoreno

- Poruka korisniku je tehnička („the node would refuse this transfer: it needs a gas limit of at least 81475"). Ekran
  je prikazuje kako jeste; ako treba ljudskija rečenica, to je izmena u `PvpStakeFlow`, ne u pravilu.
- `stakeTermsOf` i dalje samo preslikava estimate; provera je u `problem()`. Time jedan ulaz ima dva mesta koja
  znaju isto pravilo — namerno, jer `stakeTermsOf` mora da ostane test od preslikavanja (`StakeTermsTest`).

---

## 10. Odluka o `fee = 10`: pinovi ostaju, fiksturi koji glume node prelaze na 1 — 2026-12-26, 08:36–08:42 UTC

### 10.1 Pravilo

```text
src/async_validator.rs:103   tx.amount <= 1_000_000 && tx.fee >= tx.amount / 100
src/lib.rs:1618              fee = max(1, amount / 100)
src/games/matches.rs:283     a PvP stake is exactly 100 base units
```

Za 100 jedinica floor je **1**, pa je `fee = 10` legalan — deset puta floor. Ništa nije bilo pokvareno: fikstura je
tvrdila o node-u ono što node ne kaže, i tu razliku je finansirani prolaz platio (110 umesto 101).

### 10.2 Šta je promenjeno

Pet fikstura koje glume `/api/transaction/estimate` sada odgovaraju **1**:

| fajl | mesto |
| --- | --- |
| `PvpStakeFlowTest.kt` | `schedule` terms |
| `PvpStakeDeviceTest.kt` | `stakeFlow` terms — ovaj je potrošio 110 |
| `PvpStakeDeviceTest.kt` | `SilentNode.estimate`: `feeBaseUnits` 1, `totalBaseUnits` `amount + 1` |
| `PvpBoardDeviceTest.kt` | `blackStakes` terms |
| `PvpLiveResultTest.kt` | `stakes` terms |

Pet pinova ostaje **bajt-identično** na 10, i svaki dobija rečenicu zašto — vektor fiksira bajtove, ne odgovor node-a:
`src/games/matches.rs` (doc komentar testa), `website/src/lib/match-stake.test.ts` (`PINNED_ENVELOPE`),
`MatchStakeTest.kt` (zaglavlje klase), `WalletControllerSignMatchStakeTest.kt` (nepromenjen, poziva se na vektore),
`deploy/games-gate2/PVP-STAKE-VERIFICATION.md` (red tabele).

### 10.3 Rezultat

| provera | rezultat |
| --- | --- |
| `:app:testDebugUnitTest --rerun` | **221, 0 padova** |
| `npx vitest run src/lib/match-stake.test.ts` | **12/12** — pinovi netaknuti |
| `cargo test --lib -j 1 the_canonical_stake` | `the_canonical_stake_and_envelope_bytes_are_pinned_for_the_clients ... ok` |
| `:app:assembleDebug :app:assembleDebugAndroidTest` | zeleno |
| `EXPECT_CHARGE=off ./run-pvp-game-e2e.sh` | **PASS**, meč `92062327f6c4e396`, naplata `failed` |

### 10.4 Šta ovo tvrdi, a šta ne

Tvrdi: telefon potpisuje i prijavljuje stake sa fee 1, pinovi su nepromenjeni, i cena finansiranog prolaza je sada
**101** (100 + 1) umesto 110.

**Ne tvrdi** da je node prihvatio fee 1 u praksi. Dust prolaz (`EXPECT_CHARGE=off`) nikad ne stigne do lanca, jer
novčanik nema novca — naplata se završi kao `failed` pre nego što transfer uopšte ode node-u. Prihvatanje sledi iz
`src/async_validator.rs:103` (1 ≥ 100/100), a **taj floor nema nijedan Rust test**. To je praznina koju ovaj korak
nije popunio, i tako je zapisana.

`PVP-C2.3-STEP7-PLAN.md` §9 ostaje kako je napisan: on beleži šta je taj prolaz zaista platio.

### 10.5 Otvoreno

- Rust test za floor (envelope sa `fee < amount/100` se odbija) ne postoji; predlog je jedinični test u
  `src/games/tests.rs`. **Zatvoreno u §11.**
- `src/games/tests.rs:10893` ima `unused variable: b` upozorenje koje postoji pre ovog koraka.

---

## 11. Fee floor na strani servisa — 2026-12-26, 09:09–09:11 UTC

Grana `test/games-stake-fee-floor`, izvedena iz `143a46c` (vrh PR-a #58), jer fiksturi `stake_for` /
`transfer_envelope` / `hold` postoje samo tamo.

### 11.1 Praznina je bila veća od „nema testa"

`hold_stake` (`src/games/service.rs`) odbija stake zbog neaktivnog meča, tuđih novčanika, hash-a koji ne odgovara
bajtovima, pogrešnog primaoca, pogrešnog iznosa, lošeg potpisa i već držanog stake-a — a **`transfer.fee` nikad ne
čita**. Polje se parsira i odbacuje. Ispravna formulacija §10.5 zato nije „nema Rust testa" nego „**nema Rust
pravila**": klijenti su odbijali pre potpisa, node posle naseljene partije, a servis u sredini nije imao šta da
proveri.

### 11.2 Pravilo

```rust
// src/games/service.rs, u hold_stake, posle provere iznosa:
let floor = matches::stake_fee_floor(transfer.amount);
if transfer.fee < floor {
    return Err(GamesError::StakeRefused(format!(
        "the envelope's fee is {}, and the ledger asks for at least {floor}",
        transfer.fee
    )));
}

// src/games/matches.rs:
pub fn stake_fee_floor(amount_units: u64) -> u64 {
    crate::UltraBlockchain::minimum_transfer_fee(amount_units)
}
```

**Ispravka prvobitne verzije.** Prva verzija je računala `(transfer.amount / 100).max(1)` i tvrdila da „prati ledger".
To je bilo numerički tačno za 100 jedinica, ali tvrdnja je bila prejaka: ledger ima **dve** formule i one se ne
poklapaju ispod 100 jedinica.

| mesto | pravilo | za iznos 50 |
| --- | --- | --- |
| `UltraBlockchain::minimum_transfer_fee` (`src/lib.rs`) — prijem transfera, `/api/transaction/estimate`, faucet, `rules::payout_fee` | `max(1, amount / 100)`, a `0` za `amount == 0` | **1** |
| `src/async_validator.rs:103` (inline) | `tx.amount / 100`, celobrojno | **0** |

Dakle asinhroni validator je **labaviji** od node-ovog sopstvenog minimuma, i to je jedino mesto koje odstupa. Servis
zato ne izvodi ni jednu formulu sam: pita `UltraBlockchain::minimum_transfer_fee`, funkciju koju node koristi i za
prijem i za quote. Time sedi na strožem od dva pravila — stake koji prođe njega prođe i oba, pa servis ne može da
drži transfer koji bi node odbio. `amount == 0` daje floor 0, ali do njega se ne stiže: provera iznosa odbija sve
osim tačno `PVP_STAKE_UNITS` pre nego što se fee pročita.

`GamesError::StakeRefused` doc komentar je dopunjen, jer je do sada nabrajao razloge bez ovog.

### 11.3 Testovi i dokaz da imaju zube

| test | tvrdi |
| --- | --- |
| `a_stake_whose_envelope_underpays_the_ledgers_fee_floor_is_refused` | `fee = 0` → `StakeRefused`, poruka imenuje oba broja, i **nijedan red ne ostaje** u `match_stakes` |
| `a_stake_whose_envelope_pays_exactly_the_fee_floor_is_held` | `fee = 1` → `held`; bez ovoga test odbijanja ne razlikuje floor od zabrane (`fee < 10` bi ga prošao) |
| `the_stake_fee_floor_is_the_nodes_own_answer_for_every_amount` | za `0, 1, 50, 99, 100, 101, 9 999, 10 000, 1 000 000`: servisov floor **je** `minimum_transfer_fee` i **nikad nije ispod** `amount / 100`; plus da se dve ledger formule razilaze na 50 (validator 0, node 1) i da servis prati node |

Treći test postoji jer je prva verzija tvrdila poklapanje sa ledgerom koje nije bilo provereno — sada je provereno,
i to na mestu gde se formule zaista razilaze.

**Mutaciona provera:** kada se floor privremeno postavi na `0`, test odbijanja pada sa
`an envelope the ledger would refuse must not be held: Ok(StakeResponse { … "state": "held" })` — dakle pre pravila
servis zaista **primi** stake sa fee 0. Pravilo je vraćeno i sve je ponovo zeleno.

| provera | rezultat |
| --- | --- |
| `cargo test --lib -j 1 games::tests::reward_pools::a_stake` | **8/8** (happy path, tuđi novčanik, pogrešan iznos, neaktivan meč, tuđi potpis, naplata, dva nova) |
| `cargo test --lib -j 1 the_canonical` | **5/5** — pinovi netaknuti |
| `cargo test --lib -j 1 a_stake_whose_envelope` | **2/2** |

### 11.4 Šta ostaje

- **Stacked PR ne pokreće CI.** Sva tri `pull_request` trigera (`windows-tests`, `version-consistency`,
  `adapter-reproducibility`) traže `branches: [main]`, a PR #59 je otvoren prema `fix/chess-verified-per-result`, pa
  GitHub ne prijavljuje nijedan check. Dokaz za ovaj commit je zato samo lokalni, serijski (`8/8` + `5/5`). Ručni
  `gh workflow run windows-tests.yml --ref test/games-stake-fee-floor` radi na grani i ne dira #58.
- **Preusmeravanje PR-a na `main` ne pokreće workflow.** `pull_request` se podrazumevano pokreće na `opened`,
  `synchronize` i `reopened` — `edited` nije među njima, pa je posle `gh pr edit 59 --base main` PR #59 i dalje
  prijavljivao „no checks reported". Checkovi se pojavljuju tek na sledeći push na granu. Zato ovaj commit i postoji:
  da pokrene pravi check suite na već preusmerenom PR-u.
- `gh pr edit --base` ume da padne na GraphQL grešci o `Projects (classic)` i da **ne primeni** izmenu; `gh api -X
  PATCH repos/<owner>/<repo>/pulls/<n> -f base=main` je radio iz prve.
- Gas floor (`81 475`) nije dodat u istu proveru: menja šta device fiksturi vežbaju i traži novi dust prolaz.
- Odbijanje je novi ugovor prema klijentima: `400`, kod `stake_refused`, poruka imenuje brojeve.
