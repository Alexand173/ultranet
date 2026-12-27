# C2.3 korak 7: `EXPECT_CHARGE=on` — naplata koja se stvarno desi

Napisano 2026-12-26, posle koraka 5 (§9) i koraka 6 (§7). Ovaj dokument je **plan za operaciju sa stvarnim
sredstvima**, ne izveštaj. Do sada je svaki prolaz tvrdio red u `match_charges`; nijedan nije tvrdio da je transfer
**leg'o**. To je jedino što ovaj korak dodaje i jedino što traži čoveka u petlji.

## 1. Ispravka pretpostavke: novac putuje L1, ne lancem 3

Do sada se u planovima govorilo „novčanici na chain 3 nemaju sredstava". To je pogrešna polovina slike:

```
   ugovor o meču / plijevi      →  AppChain #3 (chess)      potpisi, transkript, sidro
   ulog i naplata (transfer)    →  L1, chain_id 0           SignedTransfer.chainId = 0
```

`SignedTransfer.chainId` je podrazumevano `0` (`WalletModels.kt:63`), a `/api/transaction` prima **samo** L1 transfer
(`api.rs:655`: „Standard transfers require L1 chain_id 0 and transaction version 1"). Zato je ulog koji telefon potpiše
običan L1 transfer od 100 baznih jedinica, a naplata je slanje **tog istog potpisanog transfera**. Faucet plaća na L1 —
dakle isti novac koji naplata traži. `GAMES_REQUIRE_CHAIN_PRESENCE` na ovo ne utiče (čita se u `rules.rs:337/367` za
nagrade iz pool-a, a chess ne plaća iz pool-a).

Iznos: 100 jedinica (0.000100 $ULTRA) i fee 1% od iznosa (1 jedinica). Faucet daje red veličine 0.1 $ULTRA ili više,
pa je 101 jedinica pokriveno sa tri reda veličine rezerve.

## 2. Šta worker radi, i gde može da stane

```
match_charges.state = queued
        │  submit_charge: hex-decoded envelope == envelope_hash, sender == loser, recipient == winner, amount == 100
        ▼
POST {GAMES_NODE_API_BASE_URL}/api/transaction           → tx_hash se upisuje, state = submitted
        │  poll_charge: GET .../transaction_status(hash)
        ├─ "confirmed"  → state = settled          ← cilj ovog koraka
        ├─ "rejected"/"failed" → failed + razlog
        ├─ tišina 900 s → failed: „not confirmed in time; an operator must check it"
        └─ node nedostupan → attempts++, isti bajtovi idu ponovo
```

Tri posledice za plan:

1. **Bajtovi se ne menjaju.** Retry je isti envelope; nema druge signale i nema duple naplate.
2. **Ulog ima rok.** Stek ističe na `heldAt + 3600 s`; posle toga ga `stakes_release_expired` pušta i transfer nema šta
   da naplati. Ceo prolaz (dva emulatora + partija + prijava) mora da se završi unutar tog sata — merenje iz koraka 5/6
   je ~2,5 min, pa je rok udoban, ali se ne sme „pripremati" posle potpisivanja uloga.
3. **Node mora da poznaje L1 transfer.** Jedini node koji služi i L1 i AppChaine iz ovog okruženja je produkcijski API:
   `GAMES_NODE_API_BASE_URL=https://api.ultranetwork.cc`. Lokalni node ne zna chain #3, a i za L1 bi tražio sinhronu
   kopiju lanca.

## 3. Prethodni uslovi (svaki se proverava, nijedan se ne pretpostavlja)

| # | uslov | kako se proverava | ako ne važi |
| --- | --- | --- | --- |
| P1 | faucet je uključen i ima sredstava | `GET https://faucet.ultranetwork.cc/api/faucet/status` → `enabled`, `availability`, `amount_ultra` | stop; nema naplate bez sredstava |
| P2 | produkcijski node odgovara | `GET https://api.ultranetwork.cc/api/block/1` (2xx) | stop |
| P3 | oba test novčanika imaju ≥ 101 jedinicu na L1 | `GET https://api.ultranetwork.cc/api/balance/{address}` za A i B | čovek ide na faucet (korak 4) |
| P4 | QA servis radi sa produkcijskim node-om | `check-config` ispisuje `Node API: https://api.ultranetwork.cc` i `Payout signer: loaded` | restart sa tim env-om |
| P5 | odobrenje za prenos stvarnih sredstava | reč vlasnika, u ovom trenutku: **NIJE DATO** | korak 5 se ne pokreće |

### 3.1 Izmereno 2026-12-26, 07:35 UTC (samo čitanje)

```text
GET https://faucet.ultranetwork.cc/api/faucet/status
  enabled=true, availability=available, claim_amount_base_units=100000 (0.100000 $ULTRA),
  decimals=6, cooldown_seconds=86400

GET https://api.ultranetwork.cc/api/block/1                        HTTP 200

GET https://api.ultranetwork.cc/api/balance/55f7cc89…c835657       0 base units
GET https://api.ultranetwork.cc/api/balance/225f3c24…f916d118      0 base units
```

P1 ✔ (faucet plaća tačno 0,1 $ULTRA, dovoljno za 101 jedinicu sa tri reda veličine rezerve), P2 ✔, P3 ✗ (oba
novčanika su prazna, dakle §4 je obavezan), P4 se proverava na samom prolazu (`check-config`), P5 **nije dato**.

Cooldown je **po adresi**, ne po klijentu (`address_cooldown_seconds`, tabela `address_cooldowns`): dve različite
adrese mogu da uzmu po jedan claim istog dana. Posledica za ponovljene prolaze: **ista adresa ne može da se dopuni
24 h**, pa drugi LIVE prolaz istog dana traži nove novčanike — što je još jedan razlog za opciju (b) iz §3.

**P5 je odvojeno odobrenje.** Odobrenje plana nije odobrenje za prenos; odobrenje koraka 5 nije odobrenje za ovaj
korak. Do njega se ništa od §5 ne izvršava.

### Bezbednosna napomena koja mora da se reši pre finansiranja

`PHRASE_A` i `PHRASE_B` (`PvpStakeDeviceTest.kt:79-80`) su BIP39 test vektori i **stoje u repozitorijumu koji je
javno vidljiv**. Ko god pročita repo može da potpiše transfer iz tih novčanika. Za dust iznos to je prihvatljivo; za
bilo šta više nije. Dve opcije, odluka pre P3:

* **(a) dust**: finansiraj postojeće adrese i tretiraj ih kao javne. Najmanji posao, nula izmena koda.
* **(b) namenske fraze** *(preporučeno)*: skript pripremi fajl `/data/local/tmp/pvp-phrase` sa frazom za tu rolu, a
  `phrase()` ga pročita ako postoji. Fraza nikad ne ulazi u repo ni u log. Oko 15 linija u testu + `adb push` u skriptu.
  Bonus koji (a) nema: svaki prolaz dobija **nov par adresa**, pa 24-časovni cooldown po adresi iz §3.1 ne blokira
  ponovljeni LIVE prolaz istog dana.

Tačan oblik opcije (b), da odluka bude o diff-u a ne o opisu:

```kotlin
// PvpStakeDeviceTest.kt — phrase() dobija fajl ispred konstanti
private fun phrase(): String {
    // A funded run keeps its phrases out of the repository: each device is pushed its own file, and the wallet it
    // derives is one no reader of this source can spend from. Absent, the old test phrases apply unchanged.
    val pushed = java.io.File("/data/local/tmp/pvp-phrase")
    if (pushed.isFile) {
        val words = pushed.readText().trim()
        if (words.isNotEmpty()) return words
    }
    return if (argument("pvpWalletA") != null) PHRASE_A else PHRASE_B
}
```

```bash
# run-pvp-game-e2e.sh — u install_on(), posle pm clear; fajlovi dolaze iz env-a, ne iz repoa
[ -n "${PVP_PHRASE_A_FILE:-}" ] && adb -s emulator-5554 push "$PVP_PHRASE_A_FILE" /data/local/tmp/pvp-phrase
[ -n "${PVP_PHRASE_B_FILE:-}" ] && adb -s emulator-5556 push "$PVP_PHRASE_B_FILE" /data/local/tmp/pvp-phrase
```

Bez tih promenljivih skript radi kao i danas — dakle izmena je opt-in i ne menja postojeće prolaze.

## 4. Finansiranje: čovek, dva puta

Faucet je **API-only** host (`FAUCET_TECHNICAL_SPEC.md:659`) sa Turnstile kapijom; automatizovani profil je ne može
proći (widget vraća `400020` za pogrešan sitekey i ne pušta headless pretraživač). Zato:

```
POST https://faucet.ultranetwork.cc/api/faucet/claims
     Content-Type: application/json
     Idempotency-Key: <jedinstven po adresi>
     {"address": "<64 hex>", "captcha_token": "<Turnstile token sa hostname faucet.ultranetwork.cc, akcija faucet_claim>"}
```

1. Otvoriti widget za hostname `faucet.ultranetwork.cc`, akciju `faucet_claim`, u **pravom** pretraživaču, rešiti.
2. Poslati claim za adresu A; pa ponoviti za B (novi token, novi `Idempotency-Key`).
3. `GET /api/faucet/claims/{claim_id}` pratiti do `confirmed`; pa P3 ponovo izmeriti.

Dve adrese su potrebne zato što servis dodeljuje strane; ne zna se ko je crni pre nego što meč počne, a crni plaća.

## 5. Prolaz

```bash
cd /home/valerian/ultranet-worktrees/chess-live
PASS_DIR=$PWD/.kombai/tmp/qa-pvp/step7-$(date -u +%Y%m%d-%H%M)
mkdir -p "$PASS_DIR"     # iste ključeve i isti payout signer preneti iz koraka 5
export GAMES_PAYOUT_ADDRESS=… GAMES_PAYOUT_SIGNER_CREDENTIAL="$PASS_DIR/payout-signer.json" \
       GAMES_ABUSE_KEY_CREDENTIAL="$PASS_DIR/games-abuse.key" \
       GAMES_DB_PATH="$PASS_DIR/games.db" GAMES_BIND=127.0.0.1:8095 \
       GAMES_GRID_CHAIN_ID=1 GAMES_CHESS_CHAIN_ID=3 \
       GAMES_REQUIRE_CHAIN_PRESENCE=false GAMES_CHESS_PAYS=false \
       GAMES_PROBE_ENABLED=false GAMES_NODE_API_BASE_URL=https://api.ultranetwork.cc
./target/debug/ultranet-games check-config && ./target/debug/ultranet-games serve &

cd android-app
EXPECT_CHARGE=on GAMES_DB_PATH="$PASS_DIR/games.db" \
    PVP_PHRASE_A_FILE=/home/valerian/.kombai/tmp/step7-phrases/phrase-A.txt \
    PVP_PHRASE_B_FILE=/home/valerian/.kombai/tmp/step7-phrases/phrase-B.txt \
    ./run-pvp-game-e2e.sh
```

Skript ima granu za `on`, i ona je pre ovog koraka **ispravljena**: red u `match_charges` je `queued` u trenutku kad
se prijava vrati, a `settled` nastaje tek kad worker pošalje gubitnikov envelope i vidi ga u lancu. Zato `on` sada
čeka (`CHARGE_WAIT`, podrazumevano 300 s) i pada samo ako naplata postane `failed` ili ne stigne do `settled` u tom
roku — ranije bi tvrdila `settled` u istom trenutku i oborila prolaz koji radi ispravno.

### 5.1 Stanje pre prolaza (izmereno 2026-12-26, 08:05 UTC)

```text
HEAD                     1be6e1a  (radno stablo čisto osim ovog dokumenta)
pass dir                 .kombai/tmp/qa-pvp/step7-20261226-0736   (payout-signer, abuse key, games.db)
fraze                    ~/.kombai/tmp/step7-phrases/phrase-{A,B}.txt   (0600, van repoa, nikad ispisane)
A adresa                 cab255f10135e28f881eb321dd6a77aa5bf6138a43928e3b2cfe4288ef718b3c   0 jedinica
B adresa                 e630cf6f2f9aebe9dacd38ba03b9a97ddbaf4e03e3d037566388407d162dc8fd   0 jedinica
ADDRESSES_ONLY=on        prošao: oba uređaja nose svoju frazu, ništa nije potpisano
EXPECT_CHARGE=off        prošao posle izmena iz 1be6e1a (identitet, negativne provere, naplata `queued`)
```

Faucet: dve prijave po 100 000 baznih jedinica, cooldown 86 400 s **po adresi** — posle ovog prolaza iste adrese ne
mogu da se dopune 24 h, pa ponovljen prolaz traži nov par fraza.

Posle prolaza, nezavisno od skripta:

```bash
# 1. transfer kakav ga vidi node
curl -fsS https://api.ultranetwork.cc/api/transaction/<tx_hash>     # "confirmed"

# 2. saldo: gubitnik -101, pobednik +100
curl -fsS https://api.ultranetwork.cc/api/balance/<loser>
curl -fsS https://api.ultranetwork.cc/api/balance/<winner>
```

## 6. Definition of done

- [ ] `match_charges.state = settled` i `tx_hash` za meč iz ovog prolaza (ne `queued`, ne `failed`), i to u roku
      koji `CHARGE_WAIT` dopušta — tvrdnja je „stigne do settled", ne „već je settled".
- [ ] `pool-audit` broji settled naplatu i ne lista taj meč među otvorenim.
- [ ] Fraze nisu ušle u repo ni u ijedan log; skript ih je sam uklonio/poslao po uređaju.
- [ ] `GET /api/transaction/{tx_hash}` na produkcijskom node-u vraća `confirmed`.
- [ ] Saldo gubitnika se smanjio za 100 + fee, saldo pobednika porastao za 100 (u baznim jedinicama).
- [ ] Sve tvrdnje koraka 5 i 6 i dalje prolaze u istom prolazu.
- [ ] Nijedan Rust fajl, `match_payouts`, worker, pravilo uloga ni pool računovodstvo nije menjan.
- [ ] Zapis u ovaj dokument: adrese, tx_hash, stanja salda pre i posle, vreme do `settled`.
- [ ] Bez deploy-a i bez commit-a osim dokumenta i, ako se odabere (b), izmene testa.

## 7. Rizici

| rizik | kako se vidi | šta onda |
| --- | --- | --- |
| novčanici su javni (fraze u repou) | bilo ko potroši dust | opcija (b) pre finansiranja |
| ulog istekne pre naplate (3600 s) | `stakes_release_expired` u logu, transfer odbijen | nov prolaz, ne dirati pravilo |
| node odbije transfer (saldo, nonce, fee) | `state = failed` + `detail` iz `match_charges` | pročitati `detail`, ne popravljati servis naslepo |
| potvrda kasni > 900 s | `failed: not confirmed in time` | tx je verovatno u mempoolu — proveriti `tx_hash` pre ponovnog prolaza |
| faucet je isključen ili bez floata | P1 ne prolazi | stop; korak ostaje neizvršen, ne „preskočen" |
| sat na hostu kasni ~23 s u odnosu na node | potpis odbijen kao „too old" ili budući | vreme za prozor uzimati sa node-a, ne sa hosta |

## 8. Ne-ciljevi

Izmene Rust koda, izmene `rules.rs`, pool nagrade za chess (`GAMES_CHESS_PAYS` ostaje `false` — naplata PvP-a nije
pool novac), deploy servisa, i bilo kakav rad na `match_charges.attempts` koji ostaje nedosledan (`failed` sa 0
pokušaja — vidi korak 5, §9.2).

---

## 9. Rezultat: 2026-12-26, 08:14–08:16 UTC — naplata se stvarno desila

Meč **`b6f8684d2685a04e`**, novčanici iz §5.1 (A `cab255f1…`, B `e630cf6f…`), `EXPECT_CHARGE=on`, **PASS**.

```text
[08:15:45] the service reports the match settled
[08:15:48] a third report is refused and the transcript did not move
[08:16:13] the worker settled the charge after 25s
[08:16:13] match_charges: b6f8684d2685a04e settled, 100 unit(s), 1 attempt(s)
[08:16:13] pool-audit counts the charge as settled: b6f8684d2685a04e left the open list
[08:16:13] the charge settled: 8c65c7326283dea3948433ff8baa8f1763ea5018b07468502456ffc27f0db03e
PASS  two devices, seven plies, one report, a refused second report, match b6f8684d2685a04e settled (EXPECT_CHARGE=on)
```

Nezavisno od skripta, sa produkcijskog node-a:

```text
GET /api/transaction/8c65c732…
  status confirmed, sender cab255f1… (gubitnik), recipient e630cf6f… (pobednik), amount 100, fee 10

saldo A (gubitnik)   100000 → 99890     (−110 = iznos 100 + fee 10)
saldo B (pobednik)   100000 → 100100    (+100)
```

Gas se **ne naplaćuje** iz salda (`calculate_gas()` je provera, ne cena); teret je tačno iznos + fee.

### 9.1 Prvi finansirani pokušaj je pao, i to je bio nalaz

```text
match_charges: 7141cce74ff540b7 failed — "the node rejected the transfer the payer signed"
POST /api/transaction (isti bajtovi, ručno):
  {"success":false,"message":"Error: Gas limit is too low! Required: 81475, limit: 21000"}
```

Ulog koji je telefon potpisao nosio je `gas_limit = 21 000`. `Transaction::calculate_gas()` za Dilithium-5 transfer
je `21 000 (base) + 10 000 (nullifier) + veličina potpisa / 10` = **81 475**, pa je takav envelope neminovan — a
polje je **unutar potpisa**, tako da ga nijedna strana posle potpisivanja ne može popraviti.

Uzrok nije bio u aplikaciji: `ULTRA_GAS_LIMIT = 500 000` (`WalletModels.kt:136`), a produkcijski put ide preko
`controller.stakeTerms(payee)` → pravi `estimate` sa node-a. Pogrešan broj je bio u **tri test fikstura**:
`PvpStakeDeviceTest` (`stakeFlow` terms i `estimate`), `PvpBoardDeviceTest` i `PvpLiveResultTest`. Sve tri sada
koriste `ULTRA_GAS_LIMIT` / `ULTRA_GAS_PRICE`, uz komentar da limit putuje unutar potpisa.

Bez P5 ovo se ne bi našlo: sa dust prolazima envelope nikad ne stiže do node-a, pa je „naplata" bila tvrdnja o
redu u bazi, a ne o transferu.

### 9.2 Kriterijumi iz §6

- [x] `match_charges.state = settled` + `tx_hash`, u roku koji `CHARGE_WAIT` dopušta (25 s od prijave).
- [x] `pool-audit` broji settled naplatu; meč je napustio listu otvorenih.
- [x] `GET /api/transaction/8c65c732…` → `confirmed`.
- [x] Saldo gubitnika −110, pobednika +100 (bazne jedinice).
- [x] Sve tvrdnje koraka 5 i 6 prošle u istom prolazu (`one key per device…`, digest, negativne provere).
- [x] Nijedan Rust fajl, `match_payouts`, worker, pravilo uloga ni pool računovodstvo nije menjan.
- [x] Fraze nisu ušle u repo ni u log; skript ih je poslao po uređaju.
- [x] Zapis je ovaj odeljak; izmene test fikstura su u istom commit-u.

### 9.3 Šta ostaje otvoreno

- Saldo gubitnika je posle naplate 99 890, a pobednika 100 100 — dovoljno za još jedan prolaz, pa isti par adresa
  može da odradi još jedan meč bez fauceta (cooldown važi za *claim*, ne za trošenje). Treći prolaz istog dana traži
  nove fraze.
- `match_charges.attempts` i dalje može biti 0 uz `failed` (korak 5, §9.2) — nije dirano.
- Fraze iz `~/.kombai/tmp/step7-phrases/` su i dalje na disku; obrisati ih kad se par više ne koristi.
