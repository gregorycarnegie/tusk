# Formal verification

This crate contains the executable HID byte codec and token decoding used by
Tusk through `src/reader/protocol.rs` and `src/reader/token.rs`. The application's own pure
decisions are proved where they live, in `verus!` blocks in `src/`. Both are
the actual implementations linked into the application. The specifications and
proofs are erased by ordinary Cargo builds.

## Run it

Use **Verus 0.2026.11.29.f823b28**, **Rust 1.100.0**, and the exact
`vstd = "=0.0.0-2026-11-29-0413"` pin in the root manifest.
Download the archive for your platform from the
[official pinned release](https://github.com/verus-lang/verus/releases/tag/release/0.2026.11.29.f823b28),
unzip it, and put its directory on `PATH`. Install the matching Rust toolchain:

```sh
rustup toolchain install 1.100.0
cargo verus verify -p tusk -p tusk-verified --locked --fwd-verus-args-to roots -- --no-cheating
```

Run this from the repository root. `--no-cheating` rejects `assume`, `admit`,
`external_body` and `assume_specification` in both crates. Arguments are forwarded
to these root crates because `vstd` contains trusted standard-library specifications.
The command also checks `vstd`'s proofs. While editing a proof in `src/`,
`cargo verus focus -p tusk -- --no-cheating` skips the dependencies' proofs.

Code outside `verus!` is compiled but not checked, including calls into proved
functions. So the functions the rest of `src/` calls take any input: none has a
`requires` that an unproved caller could break. The queue's methods do need one
thing, `ok`. Its fields are private to `src/batch/queue.rs`, which holds nothing but
proved code: `Queue::new` starts with `ok` and every method keeps it.

For a fresh check of this crate using the release's bundled, preverified `vstd`
(without Cargo's incremental verification cache):

```sh
verus --crate-type lib --edition 2024 verified/src/lib.rs --no-cheating
```

The CI `verify` job downloads the pinned Linux release, checks its SHA-256,
and runs Cargo verification before the site can deploy. Normal development
still uses `cargo test --locked` and the existing browser tests.

## Proved properties

In this crate, all executable functions inside `verus!` are checked for their contracts,
index bounds, arithmetic overflow and loop termination:

| Implementation or theorem | Guarantee |
| --- | --- |
| `mask_byte` | Exact `Elephant` XOR phase for every address and every `usize` index; plaintext addresses are unchanged. |
| `masking_is_its_own_inverse` | Applying the same mask twice restores every possible byte. |
| `checksum` | Bitwise complement of the sum modulo 256, for any byte slice. |
| `frame` | For payloads of 0–35 bytes, exactly the specified 41-byte frame: header, masked body, checksum, zero padding and EOT. |
| `parse` | For any byte slice, returns a reply exactly when STX, declared length and checksum are valid; returns the exact decoded opcode and payload, respecting plaintext NAKs. |
| `frame_roundtrip` | Every allowed payload and address decode back to the input when the wire opcode avoids the NAK ambiguity. |
| `used_opcodes_are_unambiguous` | Every currently documented Tusk command/reply opcode meets the round-trip restriction for all 256 addresses. |
| `is_read_reply` | Exactly ACK with at least 16 payload bytes. |
| `token_data` | Returns a token exactly for a read reply with a nonzero payload byte. Keeps UID endings padded to 4, 7 or 10 bytes (longer nonzero data is preserved), and returns the first four bytes big-endian modulo 100,000,000. Every returned number is below 100,000,000. |

In `src/`:

| Implementation or theorem | Guarantee |
| --- | --- |
| `Queue::new` | Everyone starts without a new card. Nobody expired is queued, nor, unless cards are being replaced, anyone whose Card Number cell is filled in. |
| `QueueView::ok` | True of every queue at every moment. Nobody else has a card that was handed out, not even as a number in the spreadsheet, and that stays true however many steps are undone. This needs no duplicate-free spreadsheet, and covers undo bringing back a replaced number. While Net2 is answering, the card is still free and its person still waiting. The reader only signals a card somebody was given. |
| `Queue::current` | The first person still waiting: never one assigned, skipped, unsure or not queued, and no waiting person is passed over. |
| `Queue::observe` | Exactly what each tap does. A paused queue, a card still held from before, and one tapped while Net2 is answering do nothing. A card someone else has is refused, naming who has it. Any other card goes to the next person, or to Net2 first for a direct queue. |
| `Queue::saved`, `refused` | Only an accepted card is recorded, for the person it was sent for. After a refusal that person is still next, unless they keep their old card or the outcome is unknown. |
| `Queue::skip`, `undo` | Only that person's row changes. Undo returns the last person assigned or skipped to waiting, and refuses while Net2 is answering or when their card is saved there. |
| `Queue::resume`, `pause`, `take_signal`, `set_format`, `downloaded` | Change only what they say. The format cannot change once a card has been handed out, and a signal is sent once. |
| `holder` | Finds another person with the tapped card exactly when there is one, whether just assigned or already in the spreadsheet. Numbers match whatever their surrounding spaces or leading zeros, and hex whatever its case. |
| `net2::number` | Reads exactly the digit strings that fit a `u32`, without overflow. |
| `net2::user_id` | Reads exactly the digit strings with no leading zero that fit an `i32`. |
| `a_user_id_has_one_name` | Two different portrait names never give the same user ID. |
| `net2::duplicate_flags` | True exactly for the IDs that appear more than once. |
| `net2::fit`, `scale` | Both sides at most 1200, small photos unchanged, the longest side exactly 1200 otherwise, nothing enlarged, and each side its share rounded to the nearest pixel, or 1 at the least. |
| `people::real_date` | Exactly the Gregorian calendar's days from 1900 to 9999. |
| `manage::moves` | The renames from the vacant year down to the lowest, in order. |
| `a_stopped_run_leaves_one_gap` | After any number of those renames exactly one year is vacant, and the next rename goes into it, so no two year groups share a year number. |
| `sheet::column_letters` | A to Z, then AA, for every index, without overflow. |
| `manage::years_before` | The purge cutoff is a real date exactly that many years ago, or 28 February when that year has no 29th. Never later, which would purge someone too soon. |
| `sheet::only` | A column is guessed only when exactly one heading matches. |
| `tsql::escape`, `text_stays_in_its_quotes` | Any text put in a query is read back by SQL Server as exactly that text, and the SQL after it is untouched. So a name cannot run as SQL. |
| `protocol::hex_digits`, `hex_names_one_card` | The hex of a card, and that two different cards never have the same hex. |
| `net2_image::difference`, `undifference` | The TIFF predictor, and that undoing it restores every row byte for byte. |

The parser intentionally retains its existing acceptance rules: it does not
require a 41-byte slice or validate EOT/padding on replies. Captured short
replies are supported. The frame wrapper in `src/reader/protocol.rs` checks the
35-byte precondition at runtime and retains its oversized-payload panic.

## Coverage and trust boundary

This is partial application verification. The rest of the repository has the
following status:

| Code | Status |
| --- | --- |
| `src/reader/protocol.rs`, `src/reader/token.rs` | Hex is proved. Otherwise they call the proved implementations; wrappers and opcode constants are tested Rust outside the proof boundary. |
| `src/batch/queue.rs` | The whole queue is proved. |
| `src/batch/mod.rs` | Reads names and columns, words the notices and exports the CSV. Tested, not proved. |
| `src/people/mod.rs`, `src/manage/mod.rs`, `src/net2/mod.rs` | The functions above are proved. Splitting date text, finding year groups, record updates and API parsing have tests, not formal proofs. |
| `src/designer/net2_image.rs` | Differencing is proved. LZW, the TIFF layout and image IDs have tests. |
| The rest of `src/designer/` | Floating-point drawing and the card designer are outside the proofs. |
| `src/sheet.rs`, `src/net2/tsql.rs` | The functions above are proved. Spreadsheet parsing/export and the rest of SQL generation, including names in brackets and their dependencies, are outside the proofs. |
| `src/client.rs`, every feature's `client.rs`, `src/net2/portraits.rs`, `src/manage/site_client.rs` | Browser I/O, polling, async state, authentication and Net2 writes are outside the proofs. |
| `src/app.rs`, `src/main.rs`, CSS | Page generation and presentation are outside the proofs. |

The mathematical protocol model comes from [PROTOCOL.md](../PROTOCOL.md).
Proofs establish agreement with that model, not the correctness of the model
against hardware. Existing captured-frame tests remain essential. Rust,
Verus, Z3, `vstd`'s standard-library specifications and the compilation/ghost
erasure process are trusted. Allocation failure and actual device/server
behavior are not proved.

## Validation on 2 January 2027

- Verus, with `--no-cheating`: **92 verified, 0 errors** in `src/` and
  **20 verified, 0 errors** in this crate. `vstd`: **2357 verified, 0 errors**.
- Host tests: **188 library tests and 1 site test passed**. Browser tests:
  **12 passed** in headless Chrome.
- Bugs planted in the proved functions in `src/` each made verification fail.

Physical hardware and a real Net2 server were not exercised during this change.
