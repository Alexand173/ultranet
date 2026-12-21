//! The canonical Ultra Chess test vectors, byte-complete.
//!
//! **Generated. Do not edit by hand.** `scripts/chess-vectors.py` produced this file from the
//! scenarios it documents, adjudicated by an independent reference (`python-chess 1.11.2`),
//! and encoded from `docs/ULTRACHESS_REFEREE_SPEC_V1.md` — not from the Rust referee, which is the
//! thing these vectors exist to check.
//!
//! `input` is the whole ABI frame the host writes; `expected_output` is the 38 bytes the module must
//! return for it. The two hashes are SHA3-256 over those exact bytes, computed here, so a vector whose
//! bytes were edited out of band fails before anything runs.

/// One scenario: the request, the answer, and what the answer means.
pub struct Vector {
    pub name: &'static str,
    pub note: &'static str,
    /// The ABI outcome byte this vector is about: 0 invalid, 1 win, 2 loss, 3 tie, 4 cancelled.
    pub outcome: u8,
    /// The ABI input frame, hex.
    pub input: &'static str,
    /// The 38-byte verdict expected for it, hex.
    pub expected_output: &'static str,
    /// SHA3-256 of `input`, hex.
    pub input_hash: &'static str,
    /// SHA3-256 of `expected_output`, hex.
    pub expected_output_hash: &'static str,
}

/// The reference the expectations came from.
pub const REFERENCE: &str = "python-chess 1.11.2";

pub const VECTORS: &[Vector] = &[
    Vector {
        name: "fools-mate/white-is-mated",
        note: "1. f3 e5 2. g4 Qh4# — the player is white",
        outcome: 2,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b1b000000010203000000204e000000000004000d15003424000e1e003b1f00",
        expected_output: "0102040000003d983fa704c57ffa6b1db075bee5ea9eca57473f5ca01be70e7f901e0b38aec0",
        input_hash: "503865bc466c0132c9e7f26bf5890d00a994980216d6ac1f6d2bcea0717fc111",
        expected_output_hash: "4ac8adadb4e1f33863f8011bf4dfc989f3f9599948c35d9d07535af8882b013a",
    },
    Vector {
        name: "fools-mate/black-wins",
        note: "the same game, the player is black",
        outcome: 1,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b1b000000010203000000204e000001000104000d15003424000e1e003b1f00",
        expected_output: "01010400000089362cf988d407d0cf3b18dc5ce31b6a0051151e7beb2dc3757ce8e9c7123c0f",
        input_hash: "862b0e0da029f4333b31277e6c5bb5651f4565232e76f564b029b9e49e96f434",
        expected_output_hash: "b659fd8626cfbfaf33689ab8da0edeab549538050f555c77481ddcb735dd68af",
    },
    Vector {
        name: "illegal/black-moves-first",
        note: "a move by the side that is not to move",
        outcome: 0,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b12000000010203000000204e00000000000100342400",
        expected_output: "0100000000006fbecf6cbccf0ad1d0152529f05970a71c5a1b96e217a7d8806fb080b7273f1d",
        input_hash: "1fa1f15c35333ba57a3c12094fd05e29721de84f140ddaf768ec8f4c139853cb",
        expected_output_hash: "00d23f26229e2090c60b63a66dcd569fabec16adb54dd6db8828e04f42664da3",
    },
    Vector {
        name: "illegal/pinned-knight",
        note: "the knight is pinned on the e-file and every move leaves the king in check",
        outcome: 0,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b33000000010203000000204e00000001000100203472326b2f382f382f382f382f382f344e332f344b332077202d202d203020310c1200",
        expected_output: "0100000000003df5e8c32e7f487483312d2ced21320a70c61bb49831d42c46ae7f4ef8a1fbd4",
        input_hash: "fb09b0b613ced18f99e6e10809a138416349f450aac999a9e5c0116765b07e9a",
        expected_output_hash: "01e49d110b872bed7a2f34cbdebff907c2b2421d5908b25bbc55bc0029c9a462",
    },
    Vector {
        name: "stalemate/cornered-king",
        note: "black to move, not in check, no legal move",
        outcome: 3,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2e000000010203000000204e000000010300001e376b2f3551322f364b312f382f382f382f382f382062202d202d20302031",
        expected_output: "01030000000013caaf112eb7dde901a94704f65f9ab54bff4aed8e5a555d69bb5d254de9a79b",
        input_hash: "f85856a007df41c3673d7b8666b8b34b51e0695d2ca44648ce00d71c59941f62",
        expected_output_hash: "1259c80798086041aae234fb6229f1b22cb05e951c7f4edc133fbe4529fa892b",
    },
    Vector {
        name: "checkmate/back-rank-rook",
        note: "Ra8# on an empty eighth rank",
        outcome: 1,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b33000000010203000000204e0000000100010020366b312f357070702f382f382f382f382f382f52364b2077202d202d20302031003800",
        expected_output: "01010100000050a7dbbbb4246671aec4c7eb617881693f1f2f1ff000b4e1b078be745ff32fad",
        input_hash: "416b4f6c9e19c428e25f46b92fadcee5581d66c0077912b341283592bdf54017",
        expected_output_hash: "653b5f85f4aaca7a62e1231d0e232363c2d8007f68ace14f9321113fb7d0d280",
    },
    Vector {
        name: "castling/long-castle-then-rook-to-the-eighth",
        note: "white castles long (king c1, rook d1) and the third move is made by that rook, from d1",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b3d000000010203000000204e000000010003002472336b32722f382f382f382f382f382f382f52334b32522077204b516b71202d20302031040200383900033b00",
        expected_output: "010403000000699e78d1f8e33b526ba163c03dc1fc273c13aca2d5ba97a7f35c29ea55b0718b",
        input_hash: "d062f6b928045fe876e24e75f296775b4d8ab0034fbbb0717bae2de1549ac5bf",
        expected_output_hash: "783a9c5ef6b92b5c59e6472b7adcc6b13a6fbaf55b11e1c8f165a3cfdca149a3",
    },
    Vector {
        name: "en-passant/capture-on-the-target",
        note: "exd6 en passant removes the pawn on d5",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b34000000010203000000204e0000000100010021346b332f382f382f337050332f382f382f382f344b332077202d20643620302031242b00",
        expected_output: "010401000000096fb15ea49bab34e2df810cb0b62b0cf04dffac337c78af4a2efa370c1dd03f",
        input_hash: "6c12361c2ce613eb69db44ceb17541632a6fe6b6231d0d3cc4e90662b12e06c9",
        expected_output_hash: "f72ec92c449c78a6fba168114b8114fb80ea7c34f2dd7c302aaa64eba583daee",
    },
    Vector {
        name: "promotion/queen-mates",
        note: "e8=Q# — a rook mates too, a bishop or knight does not",
        outcome: 1,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b31000000010203000000204e000000010001001e6b372f3450332f314b362f382f382f382f382f382077202d202d20302031343c01",
        expected_output: "010101000000086d826bd74a99b78a46cc08ff22c3e4d56aef2b4129aa9205c7861421c36f00",
        input_hash: "2465fe88b3fe8c9c13aa82e54abf36d6ba21d796c359c42f72b41ca792a9e6f1",
        expected_output_hash: "88f21262d860d8c88f36cdea18c90daae471dd93af9da96bafa3bbff3f7bdc7e",
    },
    Vector {
        name: "repetition/threefold-knight-shuffle",
        note: "the standard position occurs three times",
        outcome: 3,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b27000000010203000000204e000000000008000615003e2d001506002d3e000615003e2d001506002d3e00",
        expected_output: "010308000000419c86340e83cc2d016397faf2c3cb2c0bec35db9ddfd12bb4437c283b05192b",
        input_hash: "b44fac34ab383238bea00eede60faa9a2bd052ab66adf7757c0b95c758a177f0",
        expected_output_hash: "32a1b0f96659b061be7c6fcd961a4449c35236ea875246b973f5f5b0a04a02c9",
    },
    Vector {
        name: "fifty-move/hundredth-quiet-ply",
        note: "the clock reaches 100 without a capture or a pawn move",
        outcome: 3,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b32000000010203000000204e000000010001001f346b332f382f382f382f382f382f382f52334b332077202d202d2039392031000100",
        expected_output: "01030100000098bbbbf6fb5162b105a863bc116d7c8e216c6c428e471d6e745b31645147261d",
        input_hash: "62918d8fde8161f6f10ff29844a5ebca688af0373c5632ebb174deed2c2d09ab",
        expected_output_hash: "72273a3bb9e8696c6ba37d689263fba294a5ab4f510647dd40eae53494941425",
    },
    Vector {
        name: "draw-agreed/flag-and-claim",
        note: "the protocol records an agreement; the position is not terminal",
        outcome: 3,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b15000000010203000000204e000000020302000c1c00342400",
        expected_output: "01030200000079b6fa7a893e129f76298a4c17cbb8934aafef711440b791b018539a742d5942",
        input_hash: "5e3b01b78adc73cd6a2c23ddc794f3826329cea7627b1a6cb598a7adfff4227b",
        expected_output_hash: "1edaaeec3fd67bd5830579ad0ff0dce949eec858f76549b18fc74d1f92bd6b58",
    },
    Vector {
        name: "long-game/one-hundred-and-twenty-plies",
        note: "120 legal plies from a seeded generator; the fuel it costs is why the per-ply check is the single-move one",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b77010000010203000000204e000000000078000617003626000b1300392800171d00332b00020b003727000c1c003424000b02003b2d001d2c003d34000810003a33002c32003c3d000f1700261e000a1a00383b001a22003f37000919003b3a00030c00312100171e003e2f000717002819000214003a3b00323800302800101900271f003832002f25000d1d002d2e000c0b003d36001e2600343d00131b003b3c00052100352d000b0300332c000110003c3a003238002b2200210500252f00040c00221900170f002e26000c0400363500050c002820003832003d22000c28001f17000f0700223000281a00353400323800263e00031800170e001d24003736000727003a3200142f00361e00181900343b002717003222001001003e2600172700262e00270f000e06033832002e2f001912001e16001a0500060d00040c00222a00322c003b3300120900162e000018002a02000c13002f37000f1f00373e00130b000d0600090a000614000b1200333c001f1d00141b00",
        expected_output: "01047800000017cd0ef2afc99b7731e6f8a98386b783d77b12f86775ea5e5f5286de89d42f6f",
        input_hash: "f16b3e64903f73931eda3f09a54c006967726044b6a7c6fa1577d9b930b6bb2b",
        expected_output_hash: "bbace6548353969d949d49638acc9762bd305d005d996b2a65407b79ce67bd2d",
    },
    Vector {
        name: "unfinished/two-plies",
        note: "no terminal condition, so the result is not decided",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b15000000010203000000204e000000000002000c1c00342400",
        expected_output: "010402000000a6966770a134b84c02a19931621d86b9b9f42df5dfd709c6a86b13f39ab5c1e6",
        input_hash: "838834732e25fbb4a58b226aa5c153de6dea0617c286769e75a9319d30ee8413",
        expected_output_hash: "fec199eab79ac079fd59f84ba5d90e80c894dc06e12c07c654b78ab90381f3f5",
    },
    Vector {
        name: "castling/kingside",
        note: "O-O: the king goes e1->g1 and the h1 rook to f1, over an empty f1 and an unattacked g1",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b24000000010203000000204e000000000007000c1c00342400061500392a00051a003e2d00040600",
        expected_output: "01040700000051612014ed828df2865cb078e856cfb737f3ec0c4340a0e78834217def30b42e",
        input_hash: "20b58ec44e4a3f4a5edc4e039fdae877a34ce53662c49f74421a606d25472548",
        expected_output_hash: "87f22ee8379486e8ff848aaa5683cc4ac7e80a76e79624e9473956710e6affdd",
    },
    Vector {
        name: "castling/through-check",
        note: "f1 is attacked by the a6 bishop, so O-O is not a legal move and the replay refuses it",
        outcome: 0,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b32000000010203000000204e000000010001001f346b332f382f62372f382f382f382f382f344b32522077204b202d20302031040600",
        expected_output: "0100000000001c539fb2e985765127e343d3aa20eb84684531f24f7507b843cd03ed199a052e",
        input_hash: "dfce638b19d045f308e705700bd937001a2fb754f7217c1cbea99d9f99bf7d53",
        expected_output_hash: "fd3664657fb74795f1d32b8120f78150493faff03a2a32d18ff07dcc9becb1cf",
    },
    Vector {
        name: "promotion/capture",
        note: "the b7 pawn captures the a8 rook and promotes: promotion onto an occupied square",
        outcome: 4,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b33000000010203000000204e000000010001002072336b332f3150362f382f382f382f382f382f344b332077202d202d20302031313801",
        expected_output: "0104010000005bdb6a55b46edbc7f5acd82eb77ecd7f386daa685f2f3aba9a6e781fc6c3f299",
        input_hash: "be48cb847203b1b6a45aaafe4c8bf9ab54b95f66b7468296f6f1e45318833969",
        expected_output_hash: "7d5ce8b345780799762b99026a769990843a31ac95242140a0782538822a93e4",
    },
    Vector {
        name: "malformed/trailing-byte",
        note: "one byte after the last move, so the payload is not the length it declares",
        outcome: 0,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b13000000010203000000204e000000000001000c1c0000",
        expected_output: "010000000000955dfccc1a23175067fb1d720b254e755caa9441da7ed1d0da76edce698067c7",
        input_hash: "68490b07e155616dfbacea653287df7b54fce9e187f31aa7b39c03a7c28a31b3",
        expected_output_hash: "11ab94cfea7258095e327aed4d845b0fa46f52514947ae20394c88c2e9f7a588",
    },
    Vector {
        name: "malformed/missing-promotion",
        note: "a pawn reaches the last rank without naming a piece",
        outcome: 0,
        input: "012b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b31000000010203000000204e000000010001001e346b332f50372f382f382f382f382f382f344b332077202d202d20302031303800",
        expected_output: "01000000000084bc4eb506f397d3892096acfb7bbe1a68af50148c1b7e4c2f6ceee6d292a266",
        input_hash: "090a70deb4bed9611cb1799dd7373774514c1fba8c4788c05322481dc1f79b82",
        expected_output_hash: "c0624552ac4a44acfffb636fbe6f25798247800b8e9a9dc66c2a42b37cc23da4",
    },
];
