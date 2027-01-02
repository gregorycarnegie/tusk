# Changelog

All notable changes to this project are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.5-beta.2] - 2027-01-02

### Changed

- The source is grouped into a folder per feature. Nothing works differently.

## [0.7.5-beta.1] - 2027-01-02

A beta: the card queue has been reorganised around the proofs, and has not yet
been tried on a real reader or Net2.

### Added

- Verus proofs of the whole card queue: taps, Net2's answers, skip, undo,
  pause and format changes. Also of SQL text quoting, the purge cutoff date,
  card hex and column guessing.

### Fixed

- A date with a plus sign, like `+1/02/2027`, is refused instead of guessed at.

## [0.7.4] - 2027-01-02

### Added

- Verus proofs that assigning, skipping and undoing change only the right
  person, and that a card handed out never belongs to anyone else, whatever
  is undone.

## [0.7.3] - 2027-01-02

### Added

- Verus proof that a card someone else in the batch already has is always
  refused, however a spreadsheet writes its number.

## [0.7.2] - 2027-01-01

### Added

- Verus proofs beside the code in `src/` for the card queue's next person,
  portrait user IDs, duplicate portraits, photo sizes, calendar dates, the
  year change order, spreadsheet column letters and TIFF differencing; see
  [verification coverage](verified/README.md).

### Changed

- Verus 0.2026.11.29 and Rust 1.100.0 for the proofs.
- wasm-bindgen 0.2.132. Install the matching `wasm-bindgen-cli` to build.

## [0.7.1] - 2026-12-26

### Changed

- Update the spreadsheet reader (calamine 0.41), ZIP writer (zip 9.10) and
  other dependencies.
- wasm-bindgen 0.2.131. Install the matching `wasm-bindgen-cli` to build.

## [0.7.0] - 2026-12-07

Card Designer leaves beta: its exports import into a real Net2 Card Designer
with every layer showing, native where Net2 can draw it and as an image where
it cannot.

### Added

- **Card Designer** opens existing Net2 XML templates or starts a blank card.
  Edit and arrange text, images and live fields, preview with sample names and
  photos, and download the design as UTF-16 XML. All five sample templates
  round-tripped in Chrome, and exports import into a real Net2. Printing from
  Net2 has not been checked.
- Round or chamfer photo and image corners in **Card Designer**. Net2 XML
  exports use transparent GIF masks with image IDs that survive Net2 import.
- Undo and redo design edits, and open layer properties from the preview
  context menu. The optional live preview reads names, custom fields and
  portraits through the existing Net2 sign-in.
- Lock the aspect ratio when resizing a layer or editing its width and height.
  Holding Shift while dragging the resize handle also preserves proportions.
- Add the stock Net2 live text fields, ellipses, rectangles and blank areas
  to Card Designer.
- **Card Designer** now works like an image editor. Pick a tool from the tool
  strip and click or drag on the card to place a layer; resize from any of
  eight handles; drag with smart guides that snap to the card and other
  layers. Type into text layers on the card, nudge with the arrow keys,
  Alt-drag to copy, align to the card, zoom, and restack or lock layers from
  the Layers panel. Shortcuts follow Photoshop: V, T, Ctrl+J, Ctrl+[ and ].
- Pick an L-system fractal from ten recipes, and fill the enclosed area of
  closed ones such as the Koch snowflake with any fill style.
- Give ellipses and rectangles an outline width and colour. Net2 draws them
  itself, except on transparent shapes or outlines too wide for Net2, which
  export as images.

### Fixed

- Flattened artwork and uploaded images no longer show a red X in Net2. Net2
  re-saves imported images and rehashes their IDs, so Tusk now exports them as
  TIFFs that Windows re-saves byte for byte, at up to 300 dpi and 1200 px.
- Plain ellipses and rectangles no longer show a red X in Net2. They export in
  Net2's one-colour mode, and linear gradients at 0° or 90° as Net2's own
  left-right or top-bottom gradient; other angles export as images. Net2
  templates' two-colour shapes open as linear gradients.
- Card Designer draws shapes and artwork at the size they appear on screen,
  so they are no longer blurry when zoomed.
- Card Designer accepts Net2 templates with document type declaration syntax
  inside comments or CDATA while still rejecting actual declarations.

## [0.6.1] - 2026-11-27

### Fixed

- **Cards straight to Net2 keeps its results.** The downloaded CSV has a
  Result column (Saved to Net2, Kept, Skipped, Expired, Waiting or Check in
  Net2), so a save Net2 never confirmed can still be found after the tab is
  closed. Leaving the page now warns while such a result is not downloaded.

## [0.6.0] - 2026-11-27

Roll call reports are gone, so every Net2 workflow left in Tusk has been
checked on a real Net2.

### Added

- **MFA sign-in.** When MFA is turned on in Net2, Tusk asks Net2 to email
  the code (or asks for the authenticator app code), then asks for it in the
  sign-in sheet, which names the masked address the code went to. With MFA
  off, sign-in is the one request it was. Clear messages cover a Net2 whose
  MFA days are set to 0 (the code passes but Net2 asks again) and app MFA
  not yet set up in the Net2 desktop app. Renewing a session never asks for
  a code.
- **Temporary access** on the Manage tab, under Access level: gives the
  ticked people the chosen level until a date and time, checks who has it,
  and revokes it. It replaces their level until then, and Net2 gives them
  their own level back when it ends or is revoked.
- Checked on a real Net2: email and app MFA, including in Chrome through the
  sign-in sheet; temporary access at a door opens it while active, and the
  card is refused within a minute of the end and straight after a revoke.

### Removed

- **Roll call reports** on the Manage tab. They need areas set up in Net2,
  so they could never be checked on a real Net2. The section is now
  **Site activity**.

## [0.5.0] - 2026-11-26

The first release out of beta. Every Net2 workflow has been checked on a real
Net2 except roll call reports.

### Added

- More on the **Manage** tab: **Undo a leaver** changes or clears the expiry
  and reads it back from Net2; **Replace a card** saves the card on the desk
  reader for one ticked person and marks their other cards lost; **Access
  level** sets or removes a level, keeping individual door permissions;
  **Site activity and roll call** shows a person's last access and recent
  events, or a Net2 roll call report; **Assign a card tapped at a door**;
  **Door commands** to open once, hold open or return a door to normal; and
  **Purge expired leavers** after downloading a review and confirming twice.
- Checked on a real Net2: marking a leaver changes only the expiry; JSON
  `null` clears it; department renames keep their people; a year change run
  twice changes nothing the second time; the purge removes the person and
  their cards; replacing a card with the desk reader works; site activity,
  assigning an unknown card tapped at a door, and opening, holding and
  reinstating a door all work. A card works on its expiry date and is refused
  the day after.
  Roll call reports are not yet checked on a real Net2.

### Changed

- Net2 gives each person one access level. **Add people** holds back a row
  that names several, instead of Net2 silently keeping only the first.
- A **Year change** now needs one department per year in the chosen range,
  so a stopped run resumes correctly even with mixed `Y7` and `Year 8`
  names.

## [0.5.0-beta.3] - 2026-11-22

### Added

- Formal verification with Verus and `vstd` for the HID frame codec and token
  decoder used by the application. Proofs cover frame layout, checksums,
  malformed-input handling, XOR masking, round trips for supported opcodes,
  UID padding and Net2's eight-digit token-number conversion. All 20 checks
  pass with `--no-cheating`; pinned verification tools run in CI before the
  site can deploy. Browser behavior, Net2 workflows and spreadsheet handling
  remain outside the proofs; see [verification coverage](verified/README.md).
- A **Manage** tab for people already in Net2. Show a department or all
  users, tick people, and **Move** them to another department, or **Mark as
  leavers**: their access ends at 23:59 on the day you choose and, if you
  pick one, they move to a leavers department first. Someone whose access
  already ends sooner keeps that date. Each change is confirmed first and
  the table shows what happened to each person.
- A **Year change** on the Manage tab moves every year group up in one go by
  renaming the year departments from the top down (Y13 becomes the leavers
  department named for the year, Y12 becomes Y13, and so on), then makes a
  new, empty lowest year. Students keep their department, so nobody is moved
  one at a time. If it stops, running it again carries on without moving
  anyone twice.
- Not yet checked on a real Net2: renaming and creating departments, and
  marking a leaver, which sends the person's whole record back with only the
  expiry changed. Try both on a test person and department first.

### Fixed

- **Mark their old cards lost** did nothing on a real Net2: the request left
  out the card's ID, which Net2 requires, so Net2 refused it and the old card
  kept working. The result said so, but the card stayed live until it was
  marked lost by hand. Checked on a real Net2: the old card now shows as lost and is refused at a
  door.
- The reader's amber light after a saved card could stay lit for minutes
  after the card was lifted: Tusk repeated the token-found LED command on
  every poll while the card was held. It now sends it once, as Net2 does
  (from net2.pcap). Checked on a real reader saving to a real Net2: the light
  comes on with the saved card, not a refused one, and goes off as it is
  lifted.
- A department made in Net2 after signing in now appears in Batch assign's
  Department list as soon as you come back to the page, instead of only
  after signing in again.

## [0.5.0-beta.2] - 2026-10-18

### Added

- Reader LED feedback after a successful card assignment, cleared when the
  card is lifted. Direct assignments wait for Net2 to confirm saving; rejected
  or uncertain writes do not signal success. Uses the documented token-found
  LED state. Checked on a real Paxton reader with a local CSV assignment:
  the LED changed on success, held-card reading continued, and lifting the
  card restored idle. Net2 confirmation and failure cases use stand-in tests.
- Add people's preview now includes access levels and activation/expiry
  dates. After checking, it shows Net2's matched level names and normalized
  dates, without displaying PINs or custom fields.

- **Download results** for Add people: a separate CSV keeps each attempted
  addition's sheet row, name, User ID and outcome, including partial failures
  and uncertain writes. Undownloaded results trigger the leave-page warning
  and a confirmation before replacing the sheet. The existing User ID sheet
  download remains available for reimporting.

- **Add people**, a new tab that creates Net2 users from a spreadsheet: names,
  department, activation and expiry dates, PIN, phone numbers, Net2's custom
  fields (by the site's own names for them), and a photo file name. Each
  person is given their department, access levels (several in a cell, split
  by semicolons) and portrait as they are created. Check against Net2 comes
  first and holds back a row that already has a User ID, a department or
  access level Net2 lacks, a photo that was not chosen, and dates it cannot
  read for certain (day before month, as UK sites write them). Someone whose
  first name and surname Net2 or an earlier row already has is held back too,
  with an **Add anyway** tick for when it really is a different person. The
  download is the sheet with each new User ID filled in, so running it again
  adds nobody twice. Checked on a real Net2 with 20 people, stopped after 5
  and resumed from the downloaded sheet: each was added once, and an unknown
  access level and an existing name were held back. Checked with one person: `POST /users`,
  the department and access level `PUT`s, and the portrait upload. The
  expiry date was later checked on a real Net2 too: it arrives on the right
  day and survives the department and access level `PUT`s. Its time (end of
  the day, 23:59) is not yet checked.
- Spreadsheets as well as CSV: Batch assign and Add people read tab-separated
  text and the first sheet of an Excel (xlsx, xlsm, xlsb, xls) or
  OpenDocument (ods) workbook, with [calamine](https://crates.io/crates/calamine).
  Downloads are always CSV.
- Column mapping: headings no longer have to be spelled Net2's way. Each
  field is matched to the one heading that means it (`Forename`, `Last name`,
  `FIRST_NAME`...), and a picker per field lets you choose another column, or
  one no heading names.

- **Whose card is this?** on Read a card: once connected to Net2, each tapped
  card shows who holds it, their department, and whether it is marked lost,
  or that Net2 does not know it. The REST API cannot search by card, so this
  is one fixed query through Net2's `customquery/querydb`, joining `sdk.Cards`
  to `sdk.UsersEx`, with only the card number put into it. The idea of
  querying Net2's own views comes from greboid/net2 and the HelloID
  connector. Checked on a real Net2 with real cards.

### Changed

- A new design that uses the whole screen. The reader and Net2 connections
  sit under the header on every tab, and Net2 sign-in opens as a sheet from
  any of them, rather than from two of the three tools. The token shows on a
  drawn white MIFARE access card, with its slot punch and the antenna coil
  showing through, that a scan line sweeps while the reader waits; the card
  holder and copy buttons sit beside it. Batch assign and Portraits put their
  settings in a rail on the left and the queue or photos on the right, with
  a progress bar for the queue. On a phone a loaded queue comes before its
  settings. Fonts are now Schibsted Grotesk and Martian Mono.
- The card holder reads "Jane Doe (user 8) · Year 7", without "In Net2:".
- SQL for Net2's `customquery` is built with sea-query, through a small SQL
  Server backend of Tusk's own (`src/tsql.rs`): sea-query ships none, and its
  others would quote text in ways T-SQL reads differently. Text is written as
  `N'…'` with quotes doubled, names in brackets, booleans as 1 and 0. Ready
  for queries that match on text, such as personnel numbers. The WebAssembly
  module grows by about 170 KB.

### Removed

- Hitag2 support. The beta decoding of Paxton's Hitag2 fobs is gone, and the
  reader now polls for Mifare only instead of alternating with
  `TOKEN_R_DATA` (`0x14`). Hitag2 is a legacy 125 kHz technology, the USB
  desktop reader never returned a fob from it, and it was never tested. The
  handshake still sends `TOKEN_R_DATA` once, exactly as Net2 does, and
  ignores the answer.

## [0.5.0-beta.1] - 2026-10-02

A beta: the new Net2 features below are partly tested on a real Net2, as
Verification says. Check the first few results in Net2.

### Added

- **Mark their old cards lost**: when giving new cards to people who already
  have one, Tusk can mark their other cards lost in Net2 once the new card is
  saved. The new card goes in first, so a failure leaves both cards working
  and the result names the one to mark lost by hand.
- An expired Net2 session renews itself. Sign-in asks for a refresh token
  (`scope=offline_access`), and a request Net2 refuses as signed out gets a
  new access token and is tried once more, instead of stopping the batch for
  the password. Ported from greboid/net2's re-authenticate-and-retry.
- People loaded from Net2 whose access has expired are listed as Expired and
  left out of the queue, even with new cards requested. The expiry day itself
  still counts, and a placeholder date such as 0001-01-01 means no expiry.

### Verification

- On a real Net2, sign-in with `scope=offline_access` is accepted and returns
  a refresh token; access tokens last 1800 seconds, so any batch over half an
  hour used to end in a sign-out. Renewing also works on a real Net2: it
  returns a new 30-minute token but no new refresh token, and the same refresh
  token renews again, so a session lasts as long as the page is open.
- Expired people show as Expired on a real Net2.
- Marking cards lost is tested against the stand-in Net2 in
  `tests/static_site.py` only, and whether Net2 then refuses the old card at
  a door is not yet checked.

### Changed

- wasm-bindgen 0.2.129. Install the matching `wasm-bindgen-cli` to build.

## [0.4.3] - 2026-09-25

### Added

- The header shows Tusk's version next to its name.

### Fixed

- A bug in Tusk froze the page without a word. The status line now says Tusk
  stopped and to reload, on any tab, and the details go to the console.
- A sign-in reply whose access token could not go in a request header, such
  as one with a space or line break, crashed the page at the first request.
  Sign-in now refuses it instead.

## [0.4.2] - 2026-09-24

### Fixed

- A wrong operator name or password at sign-in said "Not signed in to Net2.
  Connect again.", which reads like an expired session. It now says "Net2
  didn't accept the operator name or password."
- PNG portraits uploaded without an error but showed no picture in Net2. Net2
  stores a PNG and displays only JPGs, so every PNG is now converted to a JPG
  in the browser first. JPGs within Net2's limits still upload unchanged.

### Documentation

- The README explains how to trust the Net2 Local API certificate on each
  computer, and what `invalid_client` and a refused operator mean at
  sign-in: restart the Local API after installing a licence, and enter the
  operator exactly as Net2 names it.

## [0.4.1] - 2026-09-23

### Fixed

- A card lifted off the reader stayed on screen, and in batch mode a card on
  the reader at Start was never released. The reader answers an empty Mifare
  read late, after the next read has gone out, and Tusk credited each reply to
  the latest read. Replies are now matched to reads in order. Found with a live
  log of the reader: its "no card" reply is `0x12 01`, not the all-zero ack
  PROTOCOL.md described.

### Changed

- Portraits in any format the browser can open are accepted. A JPG or PNG
  within Net2's limits still uploads unchanged; anything else, or anything too
  big, is converted in the browser to a JPG of at most 1200 pixels on its
  longest side, upright and with transparency on white.

### Verification

- Tested against a real Net2 with a real reader: 20 Mifare cards saved straight
  to Net2 users with the chosen card type, and 20 portraits uploaded, including
  a WebP that was converted. This settles 0.4.0's known issue about untested
  saves and uploads. MFA sign-in and Hitag2 fobs remain untested.

## [0.4.0] - 2026-09-23

### Added

- **Upload portraits**: match JPG and PNG files named by Net2 user ID, check
  every match, then upload them to Net2. Existing portraits are kept unless
  replacement is ticked, and each upload re-reads the person first. Ported from
  the net_to_rest prototype, without its local server.
- **Cards straight to Net2**: load people from Net2, all users or one
  department, and save each tapped card to its person as it is read. People
  who already have a card keep it unless new cards were requested. CSV import
  and download still work as before. Pick the Net2 card type to record; it
  defaults to Proximity ISO card no magstripe and is remembered.
- Net2 sign-in with an operator account and integration ClientID, from the page
  itself. Net2's nginx allows cross-origin requests, so no server is needed.
  An `invalid_client` error now says to use the licence's ClientID, not its Id.
  Sign-in is sent as a form so the browser skips its CORS preflight: Net2's
  nginx allows one sign-in request per 500 ms from any non-loopback address,
  and a preflight followed by the real request always got a 429.

### Changed

- Pin dependency requirements to the versions in use.
- The build instructions serve the site on port 8000. Net2's own web server
  uses 8080 for its setup page.

### Known issues

- A real portrait upload and a real card save have been tested only against a
  fake Net2. Signing in to a real Net2 has been checked as far as its
  `invalid_client` refusal. Check the first few in Net2.
- Accounts that need MFA cannot sign in yet.

## [0.3.0] - 2026-09-21

### Added

- Guided CSV card assignment: prompt for each person's card, advance after a new
  tap, and download a Net2 import CSV. Decimal is the default; raw hex is optional.
- Preserve existing card numbers unless replacement is selected, refuse duplicate
  cards, and support pause, skip, undo, partial downloads, and an unsaved-work warning.

### Changed

- Replace the Leptos UI with a Topcoat page rendered at build time. Keep the
  Rust WebHID reader in WebAssembly and host the exported files on GitHub Pages.
- Replace Trunk with the Topcoat exporter and wasm-bindgen build commands;
  add a browser smoke test for the exported site under a repository subpath.

## [0.2.2] - 2026-09-19

### Added

- Tests for the polling loop, run in headless Chrome against a fake reader
  (`cargo w`), and mutation testing with cargo-mutants.
- Linux setup instructions. Chrome reaches the reader through `/dev/hidrawN`,
  which is root-only by default, so without a udev rule the device never
  opens and the reader looks broken. Windows needs no equivalent.

### Changed

- The host is now the default build target, and wasm32 is named where it is
  wanted. `cargo test` runs the host tests on any machine; `cargo w` runs the
  browser ones. The old `cargo t` alias hardcoded the Windows triple and
  could not build anywhere else.

### Fixed

- Error messages show the browser's own text once, instead of a debug print
  that repeated it. A reader that will not start now says to unplug it and
  plug it back in.

## [0.2.1] - 2026-09-19

### Changed

- Split `src/main.rs` into `protocol`, `token`, `reader` and `app` modules.
  No change in behaviour.

## [0.2.0] - 2026-09-19

Shows the token number Net2 uses, adds beta support for Paxton's Hitag2 fobs,
and is now hosted on GitHub Pages with CI.

### Added

- The Net2 token number, shown as Net2 shows it, with the raw hex beneath. For
  Mifare that is the first four UID bytes, big-endian, modulo 10^8. Checked
  against Net2 with a real card.
- **Beta:** Paxton Hitag2 fobs, read with `TOKEN_R_DATA` (`0x14`) in
  alternation with the Mifare read, and decoded following Net2's own decoder.
  Not yet tested on a real fob.
- Paxton's names for every opcode, from Net2's `BOARD_CMD` enum, in
  `PROTOCOL.md`.
- Hosted on GitHub Pages at <https://gregorycarnegie.github.io/tusk/>.
- GitHub Actions CI: formatting, clippy on the wasm target and the host with
  warnings as errors, and the tests, on every push and pull request. Pushes
  to `master` that pass are deployed to Pages.
- A redesign in Paxton-style colours (their green, charcoal and warm
  off-white), with light and dark themes that follow the system and a toggle
  that remembers the choice. The status line has a coloured dot for idle,
  connecting, ready and problem states, and the header links to the source.
- **Copy number** and **Copy hex** buttons, which say "Copied" once the
  clipboard has taken it.

### Changed

- What was called the prime (`0x24`) is `RWD_LEDS`, and the read (`0xD7`) is
  `RWD_READ_MIFARE`. Code and docs now use those names.

### Removed

- Automatic reconnection after a replug, which 0.1.0 listed as a feature but
  which never ran. The reader has no USB serial number, so Chrome drops the
  permission on unplug and never reports the reader coming back. The status
  now says to click **Connect reader** instead.

### Fixed

- A Mifare UID ending in `00` was treated as no card or shown short. UIDs are
  now cut at 4, 7 or 10 bytes, the sizes Mifare uses.
- "Ready" was shown once the handshake had been written, whether or not the
  reader answered. It now waits for the first reply to a read.
- A reader that stopped answering while still accepting writes kept showing
  the last token. The display clears after four polls without an answer.
- Startup and the connect button could both start a polling loop for
  the same reader, and an old loop ending could wipe a newer connection's
  state. The reader is now claimed before the first await, and only the newest
  connection resets shared state.
- The frame builder claimed to panic on an oversized payload but overwrote the
  checksum instead. It now panics.

## [0.1.0] - 2026-09-19

First working version: reads tokens from a Paxton Net2 USB desktop reader in
the browser, with no Net2 software running.

### Added

- WebHID connection to the reader, filtered to Paxton's vendor ID
  (`USB\VID_1071&PID_0001`), with a clear message on browsers that lack WebHID.
- The five-message startup handshake the reader needs before it will answer a
  read. Without it a freshly plugged-in device refuses every command.
- Token polling four times a second: prime with opcode `0x24`, collect with
  `0xD7`, decode, display.
- `PROTOCOL.md`, documenting the reverse-engineered protocol: framing,
  checksum, the `Elephant` XOR obfuscation and its phase rule, the plaintext
  and obfuscated dialects, the handshake, and the command map.
- Test suite pinned to frames captured from the real device, plus property
  tests covering the obfuscation across every address.
- `cargo t` alias, so tests run on the host rather than the wasm target.

### Fixed

Problems found and fixed while getting to the first working version, kept here
because each was a wrong assumption worth remembering:

- Reads were sent without the prime that must precede them. This appeared to
  work only because earlier probing had already primed the reader; a cold
  start failed.
- The prime's acknowledgement was treated as a token read, so it wiped the
  display immediately after each successful read.
- NAK replies are sent unobfuscated even when the address asks for
  obfuscation. Unmasking them turned `0x13` into a meaningless message type.
- A disconnected reader was left stored, so the connect button silently did
  nothing afterwards.
- Connecting while already connected did nothing at all, which was
  indistinguishable from a failure. It now says so.
- Nothing held a reference to the device after connecting, so Chrome could
  garbage-collect the handle and quietly stop delivering reports.
- A write to a reader that had re-enumerated never settled, wedging the poll
  loop. Writes now time out.

### Known issues

- The reader reports uninitialised memory as its USB product string, so it
  appears under a different unreadable name every time it enumerates. Nothing
  a web page can do; the device picker is browser UI showing what the device
  reports.
- Tokens are assumed to be 4 to 8 bytes. Longer ones would be ignored.

[Unreleased]: https://github.com/gregorycarnegie/tusk/compare/v0.7.5-beta.2...HEAD
[0.7.5-beta.2]: https://github.com/gregorycarnegie/tusk/compare/v0.7.5-beta.1...v0.7.5-beta.2
[0.7.5-beta.1]: https://github.com/gregorycarnegie/tusk/compare/v0.7.4...v0.7.5-beta.1
[0.7.4]: https://github.com/gregorycarnegie/tusk/compare/v0.7.3...v0.7.4
[0.7.3]: https://github.com/gregorycarnegie/tusk/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/gregorycarnegie/tusk/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/gregorycarnegie/tusk/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/gregorycarnegie/tusk/compare/v0.6.1...v0.7.0
[0.6.1]: https://github.com/gregorycarnegie/tusk/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/gregorycarnegie/tusk/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/gregorycarnegie/tusk/compare/v0.5.0-beta.3...v0.5.0
[0.5.0-beta.3]: https://github.com/gregorycarnegie/tusk/compare/v0.5.0-beta.2...v0.5.0-beta.3
[0.5.0-beta.2]: https://github.com/gregorycarnegie/tusk/compare/v0.5.0-beta.1...v0.5.0-beta.2
[0.5.0-beta.1]: https://github.com/gregorycarnegie/tusk/compare/v0.4.3...v0.5.0-beta.1
[0.4.3]: https://github.com/gregorycarnegie/tusk/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/gregorycarnegie/tusk/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/gregorycarnegie/tusk/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/gregorycarnegie/tusk/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/gregorycarnegie/tusk/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/gregorycarnegie/tusk/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/gregorycarnegie/tusk/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/gregorycarnegie/tusk/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/gregorycarnegie/tusk/releases/tag/v0.1.0
