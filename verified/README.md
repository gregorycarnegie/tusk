# Formal verification

This crate contains the executable HID byte codec and token decoding used by
Tusk through `src/protocol.rs` and `src/token.rs`. The application's own pure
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
`requires` that an unproved caller could break.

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
| `batch::next_waiting` | The first row still waiting: never one assigned, skipped, unsure or marked ineligible, and no waiting row is passed over. Marking kept and expired people ineligible is tested, not proved. |
| `batch::holder` | Finds another row with the tapped card exactly when there is one, whether just assigned or already in the spreadsheet. Numbers match whatever their surrounding spaces or leading zeros, and hex whatever its case. |
| `batch::record` | An assignment or skip changes only that person's row, and adds them to the undo history. |
| `batch::take_back`, `last_step` | Undo returns the last person recorded to waiting, with no card, and changes nobody else. It refuses when their card is saved in Net2. |
| `undo_restores_the_rows` | Undoing what was just recorded gives back every row exactly as it was. |
| `recording_is_sound`, `undoing_is_sound`, `no_cards_is_sound`, `a_refusal_is_sound` | Nobody else ever has a card that was handed out, not even as a number in the spreadsheet, after any sequence of assignments, skips, undos and Net2 refusals. This holds even if undo brings back a replaced number, and even if the spreadsheet itself has duplicates. |
| `net2::number` | Reads exactly the digit strings that fit a `u32`, without overflow. |
| `net2::user_id` | Reads exactly the digit strings with no leading zero that fit an `i32`. |
| `a_user_id_has_one_name` | Two different portrait names never give the same user ID. |
| `net2::duplicate_flags` | True exactly for the IDs that appear more than once. |
| `net2::fit`, `scale` | Both sides at most 1200, small photos unchanged, the longest side exactly 1200 otherwise, nothing enlarged, and each side its share rounded to the nearest pixel, or 1 at the least. |
| `people::real_date` | Exactly the Gregorian calendar's days from 1900 to 9999. |
| `manage::moves` | The renames from the vacant year down to the lowest, in order. |
| `a_stopped_run_leaves_one_gap` | After any number of those renames exactly one year is vacant, and the next rename goes into it, so no two year groups share a year number. |
| `sheet::column_letters` | A to Z, then AA, for every index, without overflow. |
| `net2_image::difference`, `undifference` | The TIFF predictor, and that undoing it restores every row byte for byte. |

The parser intentionally retains its existing acceptance rules: it does not
require a 41-byte slice or validate EOT/padding on replies. Captured short
replies are supported. The frame wrapper in `src/protocol.rs` checks the
35-byte precondition at runtime and retains its oversized-payload panic.

## Coverage and trust boundary

This is partial application verification. The rest of the repository has the
following status:

| Code | Status |
| --- | --- |
| `src/protocol.rs`, `src/token.rs` | Call the proved implementations; wrappers, opcode constants and hex formatting are tested Rust outside the proof boundary. |
| `src/batch.rs` | Who is next, which cards are duplicates, recording an assignment or skip, and undo are proved. The `Batch` methods that call these in order, including holding the queue still while Net2 answers, have tests, not formal proofs. So do notices, pausing and export. |
| `src/people.rs`, `src/manage.rs`, `src/net2.rs` | The functions above are proved. Splitting date text, finding year groups, record updates and API parsing have tests, not formal proofs. |
| `src/net2_image.rs` | Differencing is proved. LZW, the TIFF layout and image IDs have tests. |
| `src/lsystem.rs`, `src/card_*.rs`, `src/designer_*.rs` | Floating-point drawing and the card designer are outside the proofs. |
| `src/sheet.rs`, `src/tsql.rs` | Column letters are proved. Spreadsheet parsing/export and SQL generation, including their dependencies, are outside the proofs. |
| `src/reader.rs`, `src/*_client.rs`, `src/client.rs` | Browser I/O, polling, async state, authentication and Net2 writes are outside the proofs. |
| `src/app.rs`, `src/main.rs`, CSS | Page generation and presentation are outside the proofs. |

The mathematical protocol model comes from [PROTOCOL.md](../PROTOCOL.md).
Proofs establish agreement with that model, not the correctness of the model
against hardware. Existing captured-frame tests remain essential. Rust,
Verus, Z3, `vstd`'s standard-library specifications and the compilation/ghost
erasure process are trusted. Allocation failure and actual device/server
behavior are not proved.

## Validation on 2 January 2027

- Verus, with `--no-cheating`: **57 verified, 0 errors** in `src/` and
  **20 verified, 0 errors** in this crate. `vstd`: **2357 verified, 0 errors**.
- Host tests: **183 library tests and 1 site test passed**. Browser tests:
  **12 passed** in headless Chrome.
- Bugs planted in the proved functions in `src/` each made verification fail.

Physical hardware and a real Net2 server were not exercised during this change.
