//! Topcoat renders this complete page at build time; GitHub Pages serves the result.
use topcoat::{
    context::Cx,
    view::{View, ViewExt, component, view},
};

const REPO_URL: &str = "https://github.com/gregorycarnegie/tusk";
/// What the spreadsheet pickers offer. Workbooks are read by their contents,
/// so this only narrows the file chooser.
const SHEET_TYPES: &str = ".csv,.tsv,.txt,.xlsx,.xlsm,.xlsb,.xls,.ods,text/csv";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn render() -> topcoat::Result<String> {
    let cx = Cx::default();
    Ok(futures_executor::block_on(page(&cx).single())?.render(&cx))
}

fn page(cx: &Cx) -> impl View {
    view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <title>"Tusk"</title>
                <meta
                    name="description"
                    content="Read Paxton Net2 tokens in the browser from a USB desktop reader, over WebHID, and send cards and portraits straight to Net2."
                >
                <link
                    rel="icon"
                    href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='9' fill='%2356AA1C'/%3E%3Cpath d='M9 6c-1 12 5 19 17 20-8-3-12-10-12-20a2.5 2.5 0 0 0-5 0Z' fill='%23fff'/%3E%3C/svg%3E"
                >
                <link rel="preconnect" href="https://fonts.googleapis.com">
                <link
                    rel="preconnect"
                    href="https://fonts.gstatic.com"
                    crossorigin="anonymous"
                >
                <link
                    rel="stylesheet"
                    href="https://fonts.googleapis.com/css2?family=Martian+Mono:wght@400;600&family=Schibsted+Grotesk:wght@400;500;600;700;800&display=swap"
                >

                <script>
                    (topcoat::view::Unescaped::new_unchecked(
                        r#"try { const t = localStorage.getItem("theme"); if (t) document.documentElement.dataset.theme = t; } catch (e) {}"#,
                    ))
                </script>
                <style>
                    (topcoat::view::Unescaped::new_unchecked(include_str!("style.css")))
                </style>
            </head>
            <body>
                <header class="top">
                    <div class="top-inner">
                        <span class="brand">
                            tusk_icon()
                            <span class="wordmark">"Tusk"</span>
                            if VERSION.contains('-') {
                                <span
                                    class="version pre"
                                    title="A pre-release: new features are still being checked on real Net2 systems"
                                >
                                    (VERSION)
                                </span>
                            } else {
                                <span class="version">(VERSION)</span>
                            }
                        </span>
                        <nav class="tool-nav" aria-label="Tools">
                            <a id="reader-tab" href="#reader" aria-current="page">
                                card_icon()
                                <span>"Read a card"</span>
                            </a>
                            <a id="people-tab" href="#people">
                                person_add_icon()
                                <span>"Add people"</span>
                            </a>
                            <a id="manage-tab" href="#manage">
                                people_icon()
                                <span>"Manage"</span>
                            </a>
                            <a id="batch-tab" href="#batch">
                                stack_icon()
                                <span>"Batch assign"</span>
                            </a>
                            <a id="portraits-tab" href="#portraits">
                                face_icon()
                                <span>"Portraits"</span>
                            </a>
                            <a id="designer-tab" href="#designer">
                                <svg
                                    viewBox="0 0 24 24"
                                    aria-hidden="true"
                                    fill="none"
                                    stroke="currentColor"
                                    stroke-width="2"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                >
                                    <path d="m14 6 4 4M5 19l4-.8L20 7a2.8 2.8 0 0 0-4-4L5 14z"></path>
                                </svg>
                                <span>"Card Designer"</span>
                            </a>
                        </nav>
                        <div class="top-tools">
                            <a
                                class="icon-button"
                                href=(REPO_URL)
                                aria-label="Source code on GitHub"
                                title="Source code on GitHub"
                            >
                                github_icon()
                            </a>
                            <button
                                id="theme"
                                class="icon-button"
                                aria-label="Switch between light and dark"
                                title="Switch between light and dark"
                            >
                                theme_icon()
                            </button>
                        </div>
                    </div>
                    <div class="links" aria-label="Connections">
                        <div id="reader-panel" class="link">
                            <span class="link-name">"Reader"</span>
                            <p
                                id="status"
                                class="status"
                                data-tone="busy"
                                role="status"
                            >
                                <span class="dot"></span>
                                <span id="message">"Loading reader support…"</span>
                            </p>
                            <button id="connect" class="primary small" disabled="">
                                "Connect reader"
                            </button>
                        </div>
                        <div class="link">
                            <span class="link-name">"Net2"</span>
                            <p
                                id="net2-state"
                                class="status"
                                data-tone="idle"
                                role="status"
                            >
                                <span class="dot"></span>
                                <span id="net2-message">"Not connected"</span>
                            </p>
                            <button
                                id="net2-open"
                                class="secondary small"
                                popovertarget="net2-panel"
                            >
                                "Sign in"
                            </button>
                            <button
                                id="net2-disconnect"
                                class="secondary small"
                                hidden=""
                            >
                                "Disconnect"
                            </button>
                        </div>
                    </div>
                </header>
                <main>
                    <section id="reader-intro" class="intro">
                        <h1>"Read a card"</h1>
                        <p>
                            "Present a card to the USB desktop reader to see its Net2 token number and who holds it."
                        </p>
                    </section>
                    <section id="people-intro" class="intro" hidden="">
                        <h1>"Add people"</h1>
                        <p>
                            "Create Net2 users from a spreadsheet, each with their department, access level and portrait."
                        </p>
                    </section>
                    <section id="manage-intro" class="intro" hidden="">
                        <h1>"Manage people"</h1>
                        <p>
                            "Move people already in Net2 to another department, mark leavers, and move every year group up at the end of the year."
                        </p>
                    </section>
                    <section id="batch-intro" class="intro" hidden="">
                        <h1>"Batch assign cards"</h1>
                        <p>
                            "Load people from a spreadsheet or straight from Net2, then tap each person’s card in turn."
                        </p>
                    </section>
                    <section id="portraits-intro" class="intro" hidden="">
                        <h1>"Upload portraits"</h1>
                        <p>
                            "Name each photo with a Net2 user ID, check who it matches, then upload them all to Net2."
                        </p>
                    </section>
                    <section id="designer-intro" class="intro" hidden="">
                        <h1>"Card Designer"</h1>
                        <p>"Design a card or edit a Net2 XML template."</p>
                    </section>
                    <section
                        id="reading"
                        class="reading empty"
                        aria-label="Card reader"
                    >
                        <div class="stage">
                            <div class="credential" aria-live="polite">
                                antenna_art()
                                <div class="cred-row">
                                    <span class="cred-label">"Net2 token"</span>
                                    <span id="kind" class="chip" hidden=""></span>
                                    contactless_icon()
                                </div>
                                <p id="number" class="number">"--------"</p>
                                <div class="cred-row">
                                    <span id="prompt" class="cred-prompt">
                                        "Present a card to the reader"
                                    </span>
                                    <code id="hex" hidden=""></code>
                                </div>
                                <span class="scan" aria-hidden="true"></span>
                            </div>
                        </div>
                        <aside class="side">
                            <section class="pane panel">
                                <h2 class="pane-title">"Card holder"</h2>
                                <p id="owner" class="owner" aria-live="polite" hidden=""></p>
                                <p class="hint owner-idle">
                                    "Each card you tap is looked up in Net2: who holds it, their department, and whether it is marked lost."
                                </p>
                                <button
                                    id="owner-connect"
                                    class="secondary"
                                    popovertarget="net2-panel"
                                >
                                    "Sign in to Net2"
                                </button>
                            </section>
                            <section class="pane panel">
                                <h2 class="pane-title">"Copy"</h2>
                                <div class="copy-buttons">
                                    for (id, label) in [
                                        ("copy-number", "Net2 number"),
                                        ("copy-hex", "Raw hex"),
                                    ] {
                                        <button id=(id) class="secondary" disabled="">
                                            <span class="copy-normal">copy_icon()</span>
                                            <span class="copy-done">check_icon()</span>
                                            <span class="copy-normal">(label)</span>
                                            <span class="copy-done">"Copied"</span>
                                        </button>
                                    }
                                </div>
                            </section>
                        </aside>
                    </section>
                    people_tool()
                    manage_tool()
                    batch_tool()
                    portrait_tool()
                    designer_tool()
                    <noscript>"Enable JavaScript to connect to the reader."</noscript>
                </main>
                net2_panel()
                <footer>
                    <a href=(REPO_URL)>"Source on GitHub"</a>
                    " · MIT licence · Not affiliated with or endorsed by Paxton Access Ltd."
                </footer>
                <script type="module">
                    (topcoat::view::Unescaped::new_unchecked(
                        r#"
          import('./tusk.js').then(({default: init}) => init()).catch(error => {
              document.getElementById('status').dataset.tone = 'problem';
              document.getElementById('message').textContent = 'Could not load reader support - reload the page';
              console.error(error);
          });
        "#,
                    ))
                </script>
            </body>
        </html>
    }
}

#[component]
async fn batch_tool(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section
            id="batch-tool"
            class="workspace"
            hidden=""
            aria-label="Batch card assignment"
        >
            <div class="rail panel">
                <div class="field">
                    <label for="batch-source" class="field-label">
                        "Who needs cards?"
                    </label>
                    <select id="batch-source">
                        <option value="csv" selected="">
                            "People in a spreadsheet"
                        </option>
                        <option value="net2">"People already in Net2"</option>
                    </select>
                </div>
                <div id="batch-csv" class="field">
                    <label class="drop">
                        upload_icon()
                        <span class="drop-title">"Choose a spreadsheet"</span>
                        <span class="drop-hint">
                            "CSV, Excel or OpenDocument, such as a Net2 import CSV. Needs first name, surname and card number columns. Every other field is kept, and the file never leaves this browser."
                        </span>
                        <input
                            id="batch-file"
                            type="file"
                            accept=(SHEET_TYPES)
                            aria-label="Spreadsheet of people"
                        >
                    </label>
                </div>
                <details id="batch-columns" class="columns" hidden="">
                    <summary>"Columns"</summary>
                    <div id="batch-map" class="map"></div>
                </details>
                <div id="batch-net2" class="field" hidden="">
                    <button
                        id="batch-signin"
                        class="secondary wide"
                        popovertarget="net2-panel"
                    >
                        "Sign in to Net2 first"
                    </button>
                    <label for="batch-department" class="field-label">
                        "Department"
                    </label>
                    <select id="batch-department">
                        <option value="">"All users"</option>
                    </select>
                    <label for="batch-token-type" class="field-label">
                        "Card type"
                    </label>
                    <select id="batch-token-type">
                        for (value, label) in tusk::net2::TOKEN_TYPES {
                            if value == tusk::net2::DEFAULT_TOKEN_TYPE {
                                <option value=(value) selected="">(label)</option>
                            } else {
                                <option value=(value)>(label)</option>
                            }
                        }
                    </select>
                    <button id="batch-load" class="primary wide">
                        "Load people from Net2"
                    </button>
                    <p class="hint">
                        "Each card is saved to its person in Net2 the moment it is tapped, as a Net2 decimal number."
                    </p>
                </div>
                <div class="field options">
                    <span class="field-label">"Options"</span>
                    <label class="checkbox">
                        <input id="batch-replace" type="checkbox">
                        <span>
                            "Give new cards to people who already have one"
                            <small>
                                "Applies to the next people you load. In a CSV the Card Number is replaced; in Net2 the new card is added, and the old one keeps working unless marked lost."
                            </small>
                        </span>
                    </label>
                    <div id="batch-retire-option" hidden="">
                        <label class="checkbox">
                            <input id="batch-retire" type="checkbox">
                            <span>
                                "Mark their old cards lost"
                                <small>
                                    "Once the new card is saved, the person’s other cards are marked lost in Net2."
                                </small>
                            </span>
                        </label>
                    </div>
                </div>
                <div id="batch-format-field" class="field">
                    <label for="batch-format" class="field-label">
                        "Card number format"
                    </label>
                    <select id="batch-format">
                        <option value="decimal" selected="">
                            "Net2 decimal (recommended)"
                        </option>
                        <option value="hex">"Raw card hex"</option>
                    </select>
                    <p class="hint">
                        "Choose before the first card; numbers already in the file are kept as they are."
                    </p>
                </div>
                <p id="batch-error" class="error" role="alert" hidden=""></p>
            </div>
            <div class="work">
                <div id="batch-session" hidden="">
                    <div class="task panel">
                        <div class="task-head">
                            <p id="batch-file-name" class="task-source"></p>
                            <p id="batch-progress" class="task-progress"></p>
                        </div>
                        <div class="meter" aria-hidden="true">
                            <span id="batch-meter"></span>
                        </div>
                        <h2 id="batch-prompt" aria-live="polite"></h2>
                        <p id="batch-notice" role="status"></p>
                        <div class="actions">
                            <button id="batch-start" class="primary">
                                "Start / resume"
                            </button>
                            <button id="batch-pause" class="secondary">"Pause"</button>
                            <button id="batch-skip" class="secondary">
                                "Skip person"
                            </button>
                            <button id="batch-undo" class="secondary">
                                "Undo last step"
                            </button>
                        </div>
                        <p class="hint">
                            "One card per person. Leave each card on the reader until its assignment appears; duplicates are refused."
                        </p>
                    </div>
                    <div class="review panel">
                        <div class="review-head">
                            <h2>"Assignments"</h2>
                            <button id="batch-download" class="primary small">
                                download_icon()
                                "Download CSV"
                            </button>
                        </div>
                        <div
                            class="table-scroll"
                            tabindex="0"
                            role="region"
                            aria-label="Assignments"
                        >
                            <table>
                                <thead>
                                    <tr>
                                        <th scope="col">"Row"</th>
                                        <th scope="col">"Name"</th>
                                        <th scope="col">"Card number"</th>
                                        <th scope="col">"Status"</th>
                                    </tr>
                                </thead>
                                <tbody id="batch-rows"></tbody>
                            </table>
                        </div>
                        <p class="hint review-foot">
                            "Download at any time, always as CSV; skipped and unassigned people keep their original values. Reopen the file to carry on."
                        </p>
                    </div>
                </div>
                <div class="empty-state">
                    stack_icon()
                    <p class="empty-title">"No one queued yet"</p>
                    <p class="hint">
                        "Choose a spreadsheet, or sign in to Net2 and load a department. Each person then comes up in turn: tap their card and the next one appears."
                    </p>
                </div>
            </div>
        </section>
    })
}

/// Sign-in lives in a popover, so it opens from any tab and keeps the page
/// underneath as it was.
#[component]
async fn net2_panel(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section
            id="net2-panel"
            class="sheet"
            popover=""
            role="dialog"
            aria-labelledby="net2-title"
        >
            <div class="sheet-head">
                <h2 id="net2-title">"Sign in to Net2"</h2>
                <button
                    class="icon-button"
                    popovertarget="net2-panel"
                    popovertargetaction="hide"
                    aria-label="Close"
                >
                    close_icon()
                </button>
            </div>
            <p id="net2-problem" class="error" role="alert" hidden=""></p>
            <form id="net2-form" class="net2-form">
                <label>
                    "Net2 server"
                    <input
                        id="net2-server"
                        type="url"
                        placeholder="https://net2-server:8443"
                        required=""
                        autocomplete="off"
                        spellcheck="false"
                    >
                </label>
                <label>
                    "Integration client ID"
                    <input
                        id="net2-client"
                        required=""
                        autocomplete="off"
                        spellcheck="false"
                    >
                </label>
                <div class="pair">
                    <label>
                        "Operator name"
                        <input id="net2-user" required="" autocomplete="off">
                    </label>
                    <label>
                        "Password"
                        <input
                            id="net2-password"
                            type="password"
                            required=""
                            autocomplete="off"
                        >
                    </label>
                </div>
                <details>
                    <summary>"Client secret, if your integration has one"</summary>
                    <label>
                        "Client secret"
                        <input id="net2-secret" type="password" autocomplete="off">
                    </label>
                </details>
                <p class="hint">
                    "The client ID is the ClientID attribute in your Net2 API licence, not the licence Id. This computer must trust the Net2 server’s certificate. Nothing is sent anywhere but your Net2 server."
                </p>
                <button id="net2-connect" class="primary" type="submit">
                    "Connect to Net2"
                </button>
            </form>
            <form id="net2-mfa" class="net2-form" hidden="">
                <p id="net2-mfa-hint" class="hint"></p>
                <label>
                    "Sign-in code"
                    <input
                        id="net2-code"
                        required=""
                        inputmode="numeric"
                        autocomplete="one-time-code"
                        spellcheck="false"
                    >
                </label>
                <button id="net2-verify" class="primary" type="submit">
                    "Finish signing in"
                </button>
                <button id="net2-mfa-back" class="secondary" type="button">
                    "Back"
                </button>
            </form>
        </section>
    })
}

#[component]
async fn people_tool(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section
            id="people-tool"
            class="workspace"
            hidden=""
            aria-label="Add people to Net2"
        >
            <div class="rail panel">
                <button
                    id="people-signin"
                    class="secondary wide"
                    popovertarget="net2-panel"
                >
                    "Sign in to Net2 first"
                </button>
                <div class="field">
                    <label class="drop">
                        upload_icon()
                        <span class="drop-title">"Choose a spreadsheet"</span>
                        <span class="drop-hint">
                            "CSV, Excel or OpenDocument, one person per row: names, and any of department, access level, dates, PIN, phone numbers, Net2’s custom fields and a photo file name."
                        </span>
                        <input
                            id="people-file"
                            type="file"
                            accept=(SHEET_TYPES)
                            aria-label="Spreadsheet of new people"
                        >
                    </label>
                </div>
                <div class="field">
                    <label class="drop">
                        face_icon()
                        <span class="drop-title">"Choose their photos"</span>
                        <span class="drop-hint">
                            "The files the sheet’s photo column names. Big photos are shrunk and other formats converted to JPG."
                        </span>
                        <input
                            id="people-photos"
                            type="file"
                            accept="image/*"
                            multiple=""
                            aria-label="Photos of new people"
                        >
                    </label>
                </div>
                <details id="people-columns" class="columns" open="" hidden="">
                    <summary>"Columns"</summary>
                    <div id="people-map" class="map"></div>
                    <p class="hint">
                        "Dates as 2027-07-31, 2027-Jul-31 or 31/07/2027. Net2 gives each person one access level. Departments and access levels must already exist in Net2."
                    </p>
                </details>
                <div class="actions stacked">
                    <button id="people-check" class="secondary">
                        "Check against Net2"
                    </button>
                    <button id="people-create" class="primary">
                        "Add people to Net2"
                    </button>
                    <button id="people-stop" class="secondary" hidden="">
                        "Stop after this one"
                    </button>
                </div>
                <p id="people-notice" class="notice" role="status">
                    "Sign in, then choose a spreadsheet. Nobody is added until you confirm."
                </p>
            </div>
            <div class="work">
                <div id="people-list" class="review panel" hidden="">
                    <div class="review-head">
                        <h2>"New people"</h2>
                        <button id="people-results" class="secondary small">
                            download_icon()
                            "Download results"
                        </button>
                        <button id="people-download" class="primary small">
                            download_icon()
                            "Download with User IDs"
                        </button>
                    </div>
                    <div
                        class="table-scroll tall"
                        tabindex="0"
                        role="region"
                        aria-label="New people"
                    >
                        <table>
                            <thead>
                                <tr>
                                    <th scope="col">"Row"</th>
                                    <th scope="col">"Name"</th>
                                    <th scope="col">"Department"</th>
                                    <th scope="col">"Access level"</th>
                                    <th scope="col">"Active from"</th>
                                    <th scope="col">"Expires"</th>
                                    <th scope="col">"Photo"</th>
                                    <th scope="col">"Result"</th>
                                </tr>
                            </thead>
                            <tbody id="people-rows"></tbody>
                        </table>
                    </div>
                    <p class="hint review-foot">
                        "Check access levels and dates before adding. After checking, dates are shown as year-month-day; access starts on the activation date and lasts through the expiry date. Blank dates send no date to Net2. Anyone whose first name and surname Net2 or an earlier row already has is held back until you tick Add anyway. A row with a User ID is never added: keep the download, and running it again adds nobody twice. Download results to keep each attempt’s User ID and outcome, including failures. Results stay in this tab until you close it or replace the sheet."
                    </p>
                </div>
                <div class="empty-state">
                    person_add_icon()
                    <p class="empty-title">"No one to add yet"</p>
                    <p class="hint">
                        "Choose a spreadsheet on the left. Each row is shown with what Net2 will get, and checked against the people already there, before anyone is added."
                    </p>
                </div>
            </div>
        </section>
    })
}

#[component]
async fn manage_tool(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section
            id="manage-tool"
            class="workspace"
            hidden=""
            aria-label="Manage people in Net2"
        >
            <div class="rail panel">
                <button
                    id="manage-signin"
                    class="secondary wide"
                    popovertarget="net2-panel"
                >
                    "Sign in to Net2 first"
                </button>
                <div class="field">
                    <label for="manage-department" class="field-label">"Who"</label>
                    <select id="manage-department">
                        <option value="">"All users"</option>
                    </select>
                    <button id="manage-load" class="secondary wide">
                        "Show people"
                    </button>
                </div>
                <div class="field">
                    <label for="manage-move-to" class="field-label">
                        "Move the ticked people"
                    </label>
                    <select id="manage-move-to">
                        <option value="">"Choose a department"</option>
                    </select>
                    <button id="manage-move" class="primary wide">
                        "Move to department"
                    </button>
                </div>
                <div class="field">
                    <span class="field-label">"Mark the ticked people as leavers"</span>
                    <label class="entry">
                        "Last day they can get in"
                        <input id="manage-leave-date" type="date">
                    </label>
                    <label class="entry">
                        "Then put them in"
                        <select id="manage-leavers-to">
                            <option value="">"The department they are in"</option>
                        </select>
                    </label>
                    <button id="manage-leave" class="primary wide">
                        "Mark as leavers"
                    </button>
                </div>
                <details class="columns">
                    <summary>"Undo a leaver"</summary>
                    <label class="entry">
                        "New last day of access (optional)"
                        <input id="manage-undo-date" type="date">
                    </label>
                    <p class="hint">"Leave the date blank to clear the expiry."</p>
                    <button id="manage-undo" class="secondary wide">
                        "Change or clear expiry"
                    </button>
                </details>
                <details class="columns">
                    <summary>"Replace a card"</summary>
                    <p id="manage-card" class="hint">
                        "Tick one person and tap their new card."
                    </p>
                    <button id="manage-replace" class="primary wide">
                        "Replace card"
                    </button>
                </details>
                <details class="columns">
                    <summary>"Access level"</summary>
                    <button id="manage-load-levels" class="secondary wide">
                        "Load access levels"
                    </button>
                    <label class="entry">
                        "Access level"
                        <select id="manage-level">
                            <option value="">"Choose an access level"</option>
                        </select>
                    </label>
                    <p class="hint">"Net2 gives each person one access level."</p>
                    <button id="manage-set-level" class="secondary wide">
                        "Set access level"
                    </button>
                    <button id="manage-remove-level" class="secondary wide">
                        "Remove access level"
                    </button>
                    <span class="field-label">"Temporary access"</span>
                    <p class="hint">
                        "Replaces their access level until then. When it ends or is revoked, Net2 gives them their own level back."
                    </p>
                    <label class="entry">
                        "Give the level above until"
                        <input id="manage-temp-until" type="datetime-local">
                    </label>
                    <button id="manage-temp-give" class="secondary wide">
                        "Give temporary access"
                    </button>
                    <button id="manage-temp-check" class="secondary wide">
                        "Check temporary access"
                    </button>
                    <button id="manage-temp-revoke" class="secondary wide">
                        "Revoke temporary access"
                    </button>
                </details>
                <details class="columns">
                    <summary>"Year change"</summary>
                    <div class="field">
                        <p class="hint">
                            "Renames each year group’s department one year up, from the top down, so every student moves with it. The top year becomes the leavers department named below, and a new, empty lowest year is made. Departments named like Y7 or Year 7 count; others are left alone. If it stops, run it again: it carries on without moving anyone twice."
                        </p>
                        <div class="pair">
                            <label class="entry">
                                "Lowest year"
                                <input
                                    id="manage-from"
                                    type="number"
                                    min="1"
                                    max="14"
                                    value="7"
                                >
                            </label>
                            <label class="entry">
                                "Top year"
                                <input
                                    id="manage-to"
                                    type="number"
                                    min="1"
                                    max="14"
                                    value="13"
                                >
                            </label>
                        </div>
                        <label class="entry">
                            "The top year becomes"
                            <input
                                id="manage-leavers-name"
                                type="text"
                                autocomplete="off"
                            >
                        </label>
                        <button id="manage-promote" class="secondary wide">
                            "Move every year group up"
                        </button>
                    </div>
                </details>
                <details class="columns">
                    <summary>"Site activity"</summary>
                    <button id="manage-activity" class="secondary wide">
                        "Show activity for one ticked person"
                    </button>
                </details>
                <details class="columns">
                    <summary>"Assign a card tapped at a door"</summary>
                    <button id="manage-load-unknown" class="secondary wide">
                        "Load recent unknown cards"
                    </button>
                    <label class="entry">
                        "Unknown card"
                        <select id="manage-unknown">
                            <option value="">"Choose a card by time and door"</option>
                        </select>
                    </label>
                    <button id="manage-assign-unknown" class="primary wide">
                        "Assign to one ticked person"
                    </button>
                </details>
                <details class="columns">
                    <summary>"Door commands"</summary>
                    <button id="manage-load-doors" class="secondary wide">
                        "Load doors"
                    </button>
                    <label class="entry">
                        "Door"
                        <select id="manage-door">
                            <option value="">"Choose a door"</option>
                        </select>
                    </label>
                    <button id="manage-open-door" class="secondary wide">
                        "Open once"
                    </button>
                    <button id="manage-hold-door" class="secondary wide">
                        "Hold open"
                    </button>
                    <button id="manage-normal-door" class="secondary wide">
                        "Return to normal operation"
                    </button>
                </details>
                <button id="manage-stop" class="secondary" hidden="">
                    "Stop after this one"
                </button>
                <details class="columns">
                    <summary>"Purge expired leavers"</summary>
                    <label class="entry">
                        "Years to keep expired records"
                        <input id="manage-retention" type="number" min="1" max="100">
                    </label>
                    <button id="manage-preview-purge" class="secondary wide">
                        "Review ticked leavers"
                    </button>
                    <button id="manage-download-purge" class="secondary wide">
                        "Download purge review"
                    </button>
                    <button id="manage-purge" class="secondary wide">
                        "Permanently purge reviewed records"
                    </button>
                </details>
                <p id="manage-notice" class="notice" role="status">
                    "Sign in, choose who to show, then tick people. Nothing changes in Net2 until you confirm."
                </p>
            </div>
            <div class="work">
                <section id="manage-site-results" class="pane panel" hidden="">
                    <h2 id="manage-site-heading" class="pane-title">"Site activity"</h2>
                    <p id="manage-site-status" role="status"></p>
                    <div
                        id="manage-site-table"
                        class="table-scroll"
                        tabindex="0"
                        role="region"
                        aria-label="Net2 report"
                    ></div>
                </section>
                <div id="manage-list" class="review panel" hidden="">
                    <div class="review-head"><h2 id="manage-heading">"People"</h2></div>
                    <div
                        class="table-scroll tall"
                        tabindex="0"
                        role="region"
                        aria-label="People in Net2"
                    >
                        <table>
                            <thead>
                                <tr>
                                    <th scope="col">
                                        <input
                                            id="manage-all"
                                            type="checkbox"
                                            aria-label="Tick everyone shown"
                                        >
                                    </th>
                                    <th scope="col">"Name"</th>
                                    <th scope="col">"User ID"</th>
                                    <th scope="col">"Access ends"</th>
                                    <th scope="col">"Result"</th>
                                </tr>
                            </thead>
                            <tbody id="manage-rows"></tbody>
                        </table>
                    </div>
                    <p class="hint review-foot">
                        "A leaver’s cards work until the end of their last day. Undo a leaver changes or clears the expiry."
                    </p>
                </div>
                <div class="empty-state">
                    people_icon()
                    <p class="empty-title">"No one shown yet"</p>
                    <p class="hint">
                        "Choose a department or All users on the left and press Show people. Tick the people to change, then choose what to do."
                    </p>
                </div>
            </div>
        </section>
    })
}

#[component]
async fn portrait_tool(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section
            id="portrait-tool"
            class="workspace"
            hidden=""
            aria-label="Portrait upload"
        >
            <div class="rail panel">
                <div class="field">
                    <label class="drop">
                        upload_icon()
                        <span class="drop-title">"Choose portraits"</span>
                        <span class="drop-hint">
                            "Name each file with the person’s Net2 user ID, like 12345.jpg, not a personnel or card number. Big photos are shrunk and other formats converted to JPG."
                        </span>
                        <input
                            id="portrait-files"
                            type="file"
                            accept="image/*"
                            multiple=""
                            aria-label="Portraits"
                        >
                    </label>
                </div>
                <div class="field options">
                    <label class="checkbox">
                        <input id="portrait-replace" type="checkbox">
                        <span>"Replace portraits people already have"</span>
                    </label>
                </div>
                <div class="actions stacked">
                    <button id="portrait-review" class="secondary">
                        "Check matches"
                    </button>
                    <button id="portrait-upload" class="primary">
                        "Upload portraits"
                    </button>
                    <button id="portrait-stop" class="secondary" hidden="">
                        "Stop after this one"
                    </button>
                </div>
                <p id="portrait-notice" class="notice" role="status">
                    "Choose portraits to begin. Nothing uploads until you confirm."
                </p>
            </div>
            <div class="work">
                <div id="portrait-list" class="review panel" hidden="">
                    <div
                        class="table-scroll tall"
                        tabindex="0"
                        role="region"
                        aria-label="Portraits"
                    >
                        <table>
                            <thead>
                                <tr>
                                    <th scope="col">"Portrait"</th>
                                    <th scope="col">"User ID"</th>
                                    <th scope="col">"Net2 person"</th>
                                    <th scope="col">"Has portrait"</th>
                                    <th scope="col">"Result"</th>
                                </tr>
                            </thead>
                            <tbody id="portrait-rows"></tbody>
                        </table>
                    </div>
                </div>
                <div class="empty-state">
                    face_icon()
                    <p class="empty-title">"No portraits chosen"</p>
                    <p class="hint">
                        "Pick photos on the left, then Check matches: each one is shown beside the Net2 person it will go to, before anything is uploaded."
                    </p>
                </div>
            </div>
        </section>
    })
}

/// What is inside a MIFARE card, seen through the plastic: a copper coil
/// around the edge and the chip die bonded to its ends. A contactless card has
/// no contact pad on its face; that gold square belongs to bank cards.
#[component]
async fn antenna_art(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            class="antenna"
            viewBox="0 0 856 540"
            preserveAspectRatio="none"
            aria-hidden="true"
        >
            for inset in [34, 46, 58, 70] {
                <rect
                    x=(inset)
                    y=(inset)
                    width=(856 - 2 * inset)
                    height=(540 - 2 * inset)
                    rx="26"
                ></rect>
            }
            <path d="M822 400H744M786 416H744"></path>
            <rect class="die" x="714" y="392" width="30" height="30" rx="3"></rect>
        </svg>
    })
}

#[component]
async fn designer_tool(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <section id="designer-tool" aria-label="Card design" hidden="">
            <fieldset
                id="designer-toolbar"
                class="designer-toolbar panel"
                aria-label="Template"
            >
                <label class="entry">
                    <span>"Template name"</span>
                    <input
                        id="designer-name"
                        type="text"
                        value="Untitled card"
                        maxlength="120"
                    >
                </label>
                <div class="designer-actions">
                    <button
                        id="designer-undo"
                        type="button"
                        class="secondary small"
                        disabled=""
                        title="Undo (Ctrl or Cmd+Z)"
                    >
                        "Undo"
                    </button>
                    <button
                        id="designer-redo"
                        type="button"
                        class="secondary small"
                        disabled=""
                        title="Redo (Ctrl or Cmd+Shift+Z)"
                    >
                        "Redo"
                    </button>
                    <button id="designer-new" type="button" class="secondary small">
                        "New card"
                    </button>
                    <button id="designer-open" type="button" class="secondary small">
                        "Open design"
                    </button>
                    <input
                        id="designer-file"
                        type="file"
                        accept=".tusk,.xml,application/xml,text/xml"
                        hidden=""
                    >
                    <button
                        id="designer-save-project"
                        type="button"
                        class="primary small"
                    >
                        "Save Tusk design"
                    </button>
                    <button id="designer-export" type="button" class="secondary small">
                        "Download Net2 XML"
                    </button>
                    <button
                        id="designer-export-zip"
                        type="button"
                        class="secondary small"
                    >
                        "Download Net2 ZIP"
                    </button>
                    <button
                        id="designer-save-as"
                        type="button"
                        class="secondary small"
                        hidden=""
                    >
                        "Save Net2 XML as…"
                    </button>
                </div>
            </fieldset>
            <p id="designer-notice" class="notice" role="status" hidden=""></p>
            <div class="designer-workspace">
                <fieldset
                    id="designer-tools"
                    class="designer-tools panel"
                    aria-label="Tools"
                >
                    for tool in tusk::designer::tools::TOOLS {
                        <button
                            id=(tool.id)
                            type="button"
                            class="designer-icon"
                            data-tool=(tool.key)
                            title=(tool.title)
                            aria-label=(tool.title)
                            aria-pressed="false"
                        >
                            <svg
                                viewBox="0 0 24 24"
                                aria-hidden="true"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="1.8"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            >
                                <path d=(tool.icon)></path>
                            </svg>
                        </button>
                    }
                </fieldset>
                <div class="designer-preview panel">
                    <fieldset
                        id="designer-options"
                        class="designer-options"
                        aria-label="Layer options"
                    >
                        <div
                            id="designer-alignment"
                            class="designer-group"
                            role="group"
                            aria-label="Align to card"
                        >
                            for (key, id, title, icon) in tusk::designer::tools::ALIGN {
                                <button
                                    id=(id)
                                    type="button"
                                    class="designer-icon"
                                    data-align=(key)
                                    title=(title)
                                    aria-label=(title)
                                >
                                    <svg
                                        viewBox="0 0 24 24"
                                        aria-hidden="true"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="1.8"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                    >
                                        <path d=(icon)></path>
                                    </svg>
                                </button>
                            }
                        </div>
                        <div id="designer-font-options" class="designer-group">
                            <label class="designer-option" title="Font">
                                <span class="designer-sr-only">"Font"</span>
                                <input
                                    id="designer-font"
                                    class="designer-font"
                                    type="text"
                                    maxlength="100"
                                    list="designer-fonts"
                                >
                            </label>
                            <datalist id="designer-fonts">
                                for font in [
                                    "Arial",
                                    "Calibri",
                                    "Segoe UI",
                                    "Tahoma",
                                    "Verdana",
                                    "Georgia",
                                    "Times New Roman",
                                    "Courier New",
                                ] {
                                    <option value=(font)></option>
                                }
                            </datalist>
                            <label class="designer-option" title="Font size in points">
                                <select
                                    id="designer-font-size"
                                    class="designer-font-size"
                                    aria-label="Font size (pt)"
                                >
                                    <option
                                        id="designer-font-size-imported"
                                        value=""
                                        disabled=""
                                        hidden=""
                                    ></option>
                                    for size in tusk::designer::tools::FONT_SIZES {
                                        <option value=(size)>(size)</option>
                                    }
                                </select>
                                <span aria-hidden="true">"pt"</span>
                            </label>
                            <div
                                class="designer-toggles"
                                role="group"
                                aria-label="Font style"
                            >
                                for (id, letter, title) in [
                                    ("designer-bold", "B", "Bold"),
                                    ("designer-italic", "I", "Italic"),
                                    ("designer-underline", "U", "Underline"),
                                ] {
                                    <label class="designer-toggle" title=(title)>
                                        <input id=(id) type="checkbox" aria-label=(title)>
                                        <span aria-hidden="true">(letter)</span>
                                    </label>
                                }
                            </div>
                            <label class="designer-option" title="Text alignment">
                                <span class="designer-sr-only">"Text alignment"</span>
                                <select id="designer-align">
                                    <option value="Left">"Left"</option>
                                    <option value="Centre">"Centre"</option>
                                    <option value="Right">"Right"</option>
                                </select>
                            </label>
                        </div>
                    </fieldset>
                    <div
                        id="designer-stage"
                        class="designer-stage"
                        data-tool="move"
                        tabindex="-1"
                    >
                        <div id="designer-card" aria-label="Card preview">
                            <div id="designer-art"></div>
                            <div id="designer-selection-group" aria-hidden="true"></div>
                            <div
                                id="designer-guide-x"
                                class="designer-guide designer-guide-x"
                                hidden=""
                            ></div>
                            <div
                                id="designer-guide-y"
                                class="designer-guide designer-guide-y"
                                hidden=""
                            ></div>
                            <div
                                id="designer-marquee"
                                class="designer-marquee"
                                hidden=""
                            ></div>
                            <div
                                id="designer-selection"
                                class="designer-selection"
                                aria-hidden="true"
                                hidden=""
                            >
                                for handle in ["nw", "n", "ne", "e", "s", "sw", "w"] {
                                    <span class="designer-handle" data-handle=(handle)></span>
                                }
                                <span
                                    id="designer-handle"
                                    class="designer-handle"
                                    data-handle="se"
                                ></span>
                            </div>
                            <input
                                id="designer-inline"
                                class="designer-inline"
                                type="text"
                                maxlength="500"
                                aria-label="Layer text"
                                hidden=""
                            >
                        </div>
                    </div>
                    <div class="designer-status">
                        <button
                            id="designer-zoom-out"
                            type="button"
                            class="designer-icon"
                            title="Zoom out (Ctrl or Cmd+−)"
                            aria-label="Zoom out"
                        >
                            <svg
                                viewBox="0 0 24 24"
                                aria-hidden="true"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="1.8"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            >
                                <path d=(tusk::designer::tools::ZOOM_OUT)></path>
                            </svg>
                        </button>
                        <select id="designer-zoom" aria-label="Zoom">
                            <option value="fit">"Fit"</option>
                            for (value, label) in [
                                ("0.5", "50%"),
                                ("0.75", "75%"),
                                ("1", "100%"),
                                ("1.5", "150%"),
                                ("2", "200%"),
                                ("3", "300%"),
                                ("4", "400%"),
                                ("6", "600%"),
                                ("8", "800%"),
                            ] {
                                <option value=(value)>(label)</option>
                            }
                        </select>
                        <button
                            id="designer-zoom-in"
                            type="button"
                            class="designer-icon"
                            title="Zoom in (Ctrl or Cmd++)"
                            aria-label="Zoom in"
                        >
                            <svg
                                viewBox="0 0 24 24"
                                aria-hidden="true"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="1.8"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            >
                                <path d=(tusk::designer::tools::ZOOM_IN)></path>
                            </svg>
                        </button>
                        <span id="designer-cursor" class="designer-cursor"></span>
                        <span id="designer-size"></span>
                    </div>
                    <details class="designer-sample">
                        <summary>"Preview data"</summary>
                        <label class="entry designer-source">
                            <span>"Source"</span>
                            <select id="designer-source">
                                <option value="sample">"Sample data"</option>
                                <option value="net2">"Live Net2 data"</option>
                            </select>
                        </label>
                        <fieldset
                            id="designer-sample"
                            class="designer-fields"
                            aria-label="Sample data"
                        >
                            for (id, label, value) in [
                                ("designer-first", "First name", "Avery"),
                                ("designer-last", "Surname", "Morgan"),
                                ("designer-position", "Position", "Teacher"),
                                ("designer-personnel", "Personnel number", "12345"),
                            ] {
                                <label class="entry">
                                    <span>(label)</span>
                                    <input id=(id) type="text" value=(value) maxlength="120">
                                </label>
                            }
                            <div class="designer-actions designer-wide">
                                <button
                                    id="designer-photo"
                                    type="button"
                                    class="secondary small"
                                >
                                    "Choose sample photo"
                                </button>
                                <input
                                    id="designer-photo-file"
                                    type="file"
                                    accept="image/png,image/jpeg"
                                    hidden=""
                                >
                                <button
                                    id="designer-clear-photo"
                                    type="button"
                                    class="secondary small"
                                    disabled=""
                                >
                                    "Clear photo"
                                </button>
                            </div>
                        </fieldset>
                        <div id="designer-live" class="designer-live" hidden="">
                            <button
                                id="designer-live-sign-in"
                                type="button"
                                class="secondary small"
                                popovertarget="net2-panel"
                            >
                                "Sign in to Net2"
                            </button>
                            <div
                                id="designer-live-controls"
                                class="designer-live"
                                hidden=""
                            >
                                <button
                                    id="designer-live-load"
                                    type="button"
                                    class="secondary small"
                                >
                                    "Load people"
                                </button>
                                <label class="entry">
                                    <span>"Person"</span>
                                    <select id="designer-live-person" disabled="">
                                        <option value="">"Choose a person"</option>
                                    </select>
                                </label>
                            </div>
                            <p id="designer-live-status" class="hint" role="status"></p>
                        </div>
                    </details>
                </div>
                <fieldset
                    id="designer-controls"
                    class="designer-side"
                    aria-label="Layers and properties"
                >
                    <section
                        class="designer-panel panel"
                        aria-labelledby="designer-layers-title"
                    >
                        <h2 id="designer-layers-title" class="pane-title">"Layers"</h2>
                        <ol
                            id="designer-layers"
                            class="designer-layers"
                            role="listbox"
                            tabindex="0"
                            aria-labelledby="designer-layers-title"
                            aria-multiselectable="true"
                            title="Ctrl or Cmd-click to toggle layers. Shift-click to select a range."
                        ></ol>
                        <div class="designer-panel-foot">
                            for (id, title, icon) in [
                                (
                                    "designer-add",
                                    "New text layer",
                                    tusk::designer::tools::ADD,
                                ),
                                (
                                    "designer-duplicate",
                                    "Duplicate layer (Ctrl or Cmd+J)",
                                    tusk::designer::tools::DUPLICATE,
                                ),
                                (
                                    "designer-forward",
                                    "Bring forward (Ctrl or Cmd+])",
                                    tusk::designer::tools::FORWARD,
                                ),
                                (
                                    "designer-backward",
                                    "Send backward (Ctrl or Cmd+[)",
                                    tusk::designer::tools::BACKWARD,
                                ),
                                (
                                    "designer-delete",
                                    "Delete layer (Delete)",
                                    tusk::designer::tools::DELETE,
                                ),
                            ] {
                                <button
                                    id=(id)
                                    type="button"
                                    class="designer-icon"
                                    title=(title)
                                    aria-label=(title)
                                >
                                    <svg
                                        viewBox="0 0 24 24"
                                        aria-hidden="true"
                                        fill="none"
                                        stroke="currentColor"
                                        stroke-width="1.8"
                                        stroke-linecap="round"
                                        stroke-linejoin="round"
                                    >
                                        <path d=(icon)></path>
                                    </svg>
                                </button>
                            }
                        </div>
                    </section>
                    <section
                        class="designer-panel panel"
                        aria-labelledby="designer-properties-title"
                    >
                        <div class="designer-panel-head">
                            <h2 id="designer-properties-title" class="pane-title">
                                "Properties"
                            </h2>
                            <span id="designer-selected" class="designer-selected"></span>
                        </div>
                        <div
                            id="designer-properties"
                            class="designer-fields"
                            tabindex="-1"
                            aria-label="Layer properties"
                        >
                            <div
                                id="designer-bounds"
                                class="designer-fields designer-wide"
                            >
                                for (id, label, min, step) in [
                                    ("designer-x", "X (mm)", "-1000", "0.01"),
                                    ("designer-y", "Y (mm)", "-1000", "0.01"),
                                    ("designer-width", "Width (mm)", "0.01", "any"),
                                    ("designer-height", "Height (mm)", "0.01", "any"),
                                ] {
                                    <label class="entry">
                                        <span>(label)</span>
                                        <input
                                            id=(id)
                                            type="number"
                                            step=(step)
                                            min=(min)
                                            max="1000"
                                        >
                                    </label>
                                }
                                <label
                                    class="designer-wide designer-check"
                                    title="Or hold Shift while dragging a handle"
                                >
                                    <input id="designer-aspect" type="checkbox">
                                    "Lock aspect ratio"
                                </label>
                            </div>
                            <label
                                id="designer-text-option"
                                class="entry designer-wide"
                            >
                                <span>"Text"</span>
                                <input id="designer-text" type="text" maxlength="500">
                            </label>
                            <label
                                id="designer-field-option"
                                class="entry designer-wide"
                            >
                                <span>"Live field"</span>
                                <select id="designer-field">
                                    <option value="imported" disabled="">
                                        "Imported field"
                                    </option>
                                    for (name, fields) in [
                                        ("Live content", tusk::designer::fields::CONTENT),
                                        ("Live user fields", tusk::designer::fields::USER_FIELDS),
                                    ] {
                                        <optgroup label=(name)>
                                            for field in fields {
                                                <option value=(field.key)>(field.label)</option>
                                            }
                                        </optgroup>
                                    }
                                </select>
                            </label>
                            <label id="designer-color-option" class="entry">
                                <span id="designer-color-label">"Colour"</span>
                                <input id="designer-color" type="color" value="#000000">
                            </label>
                            <label id="designer-outline-width-option" class="entry">
                                <span>"Outline width (mm)"</span>
                                <input
                                    id="designer-outline-width"
                                    type="number"
                                    min="0"
                                    max="50"
                                    step="any"
                                >
                            </label>
                            <label id="designer-outline-color-option" class="entry">
                                <span>"Outline colour"</span>
                                <input
                                    id="designer-outline-color"
                                    type="color"
                                    value="#000000"
                                >
                            </label>
                            <div
                                id="designer-fractal-option"
                                class="designer-fields designer-wide"
                                hidden=""
                            >
                                <label class="entry designer-wide">
                                    <span>"Recipe"</span>
                                    <select id="designer-fractal-recipe">
                                        <option value="">"Custom"</option>
                                        for (name, _) in tusk::designer::tools::FRACTAL_RECIPES {
                                            <option value=(name)>(name)</option>
                                        }
                                    </select>
                                </label>
                                <label class="entry designer-wide">
                                    <span>"Axiom"</span>
                                    <input
                                        id="designer-fractal-axiom"
                                        type="text"
                                        maxlength="4096"
                                        spellcheck="false"
                                    >
                                </label>
                                <label class="entry designer-wide">
                                    <span>"Rules (one per line)"</span>
                                    <textarea
                                        id="designer-fractal-rules"
                                        rows="3"
                                        maxlength="4096"
                                        spellcheck="false"
                                    ></textarea>
                                </label>
                                <label class="entry">
                                    <span>"Draw symbols"</span>
                                    <input
                                        id="designer-fractal-draw"
                                        type="text"
                                        maxlength="51"
                                        spellcheck="false"
                                    >
                                </label>
                                <label class="entry">
                                    <span>"Turn angle (°)"</span>
                                    <input
                                        id="designer-fractal-angle"
                                        type="number"
                                        min="0"
                                        max="360"
                                        step="any"
                                    >
                                </label>
                                <label class="entry">
                                    <span>"Iterations"</span>
                                    <input
                                        id="designer-fractal-iterations"
                                        type="number"
                                        min="0"
                                        max="12"
                                    >
                                </label>
                                <label class="entry">
                                    <span>"Stroke width (mm)"</span>
                                    <input
                                        id="designer-fractal-stroke"
                                        type="number"
                                        min="0.05"
                                        max="5"
                                        step="any"
                                    >
                                </label>
                                <p class="hint designer-wide">
                                    "Use rules like F=F+F--F+F. + turns left, − turns right, f moves without drawing, [ ] make branches, and | turns back."
                                </p>
                                <button
                                    id="designer-fractal-apply"
                                    type="button"
                                    class="secondary small designer-wide"
                                >
                                    "Apply L-system"
                                </button>
                                <label
                                    id="designer-fractal-fill-option"
                                    class="entry designer-wide"
                                >
                                    <span>"Fill enclosed area"</span>
                                    <select id="designer-fractal-fill">
                                        for (value, label) in tusk::designer::tools::FILL_RULES {
                                            <option value=(value)>(label)</option>
                                        }
                                    </select>
                                </label>
                            </div>
                            <label
                                id="designer-background-option"
                                class="entry"
                                hidden=""
                            >
                                <span>"Background colour"</span>
                                <input
                                    id="designer-background"
                                    type="color"
                                    value="#000000"
                                >
                            </label>
                            <label
                                id="designer-transparent-option"
                                class="designer-wide designer-check"
                                hidden=""
                            >
                                <input
                                    id="designer-transparent"
                                    type="checkbox"
                                    checked=""
                                >
                                "Transparent background"
                            </label>
                            <label id="designer-shape-option" class="entry">
                                <span>"Shape"</span>
                                <select id="designer-shape">
                                    for (value, label) in tusk::designer::tools::SHAPES {
                                        <option value=(value)>(label)</option>
                                    }
                                </select>
                            </label>
                            <label id="designer-rotation-option" class="entry">
                                <span>"Rotation (°)"</span>
                                <input
                                    id="designer-rotation"
                                    type="number"
                                    min="-360"
                                    max="360"
                                    step="any"
                                >
                            </label>
                            <label id="designer-clip-option" class="entry">
                                <span>"Clip to shape"</span>
                                <select id="designer-clip">
                                    <option value="">"None"</option>
                                    for (value, label) in tusk::designer::tools::SHAPES {
                                        <option value=(value)>(label)</option>
                                    }
                                </select>
                            </label>
                            <label id="designer-clip-inset-option" class="entry">
                                <span>"Clip inset (%)"</span>
                                <input
                                    id="designer-clip-inset"
                                    type="number"
                                    min="0"
                                    max="49"
                                    step="any"
                                >
                            </label>
                            <label id="designer-art-fill-option" class="entry">
                                <span>"Fill"</span>
                                <select id="designer-art-fill">
                                    for (value, label) in tusk::designer::tools::ART_FILLS {
                                        <option value=(value)>(label)</option>
                                    }
                                </select>
                            </label>
                            <label id="designer-secondary-color-option" class="entry">
                                <span id="designer-secondary-color-label">
                                    "Second colour"
                                </span>
                                <input
                                    id="designer-secondary-color"
                                    type="color"
                                    value="#2070b0"
                                >
                            </label>
                            <label
                                id="designer-gradient-direction-option"
                                class="entry"
                            >
                                <span>"Gradient angle (°)"</span>
                                <input
                                    id="designer-gradient-direction"
                                    type="number"
                                    min="-360"
                                    max="360"
                                    step="any"
                                >
                            </label>
                            <label id="designer-pattern-size-option" class="entry">
                                <span>"Pattern size (mm)"</span>
                                <input
                                    id="designer-pattern-size"
                                    type="number"
                                    min="0.5"
                                    max="50"
                                    step="any"
                                >
                            </label>
                            <label id="designer-fill-option" class="entry">
                                <span>"Image sizing"</span>
                                <select id="designer-fill">
                                    <option value="Fit">"Fit"</option>
                                    <option value="Stretch">"Stretch"</option>
                                    <option id="designer-cover" value="Cover">"Cover"</option>
                                </select>
                            </label>
                            <div
                                id="designer-image-option"
                                class="designer-actions designer-wide"
                            >
                                <button
                                    id="designer-image"
                                    type="button"
                                    class="secondary small"
                                >
                                    "Choose image"
                                </button>
                                <input
                                    id="designer-image-file"
                                    type="file"
                                    accept="image/png,image/jpeg,image/gif,image/svg+xml,image/webp,image/bmp,.svg,.bmp"
                                    hidden=""
                                >
                                <button
                                    id="designer-clear-image"
                                    type="button"
                                    class="secondary small"
                                >
                                    "Clear image"
                                </button>
                            </div>
                            <details
                                id="designer-repeat-option"
                                class="designer-wide designer-repeat-options"
                            >
                                <summary>"Repeat in a grid"</summary>
                                <div class="designer-fields">
                                    <label class="entry">
                                        <span>"Columns"</span>
                                        <input
                                            id="designer-repeat-columns"
                                            type="number"
                                            min="1"
                                            max="250"
                                            value="3"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Rows"</span>
                                        <input
                                            id="designer-repeat-rows"
                                            type="number"
                                            min="1"
                                            max="250"
                                            value="2"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Horizontal gap (mm)"</span>
                                        <input
                                            id="designer-repeat-x"
                                            type="number"
                                            min="0"
                                            max="1000"
                                            step="any"
                                            value="2"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Vertical gap (mm)"</span>
                                        <input
                                            id="designer-repeat-y"
                                            type="number"
                                            min="0"
                                            max="1000"
                                            step="any"
                                            value="2"
                                        >
                                    </label>
                                    <button
                                        id="designer-repeat"
                                        type="button"
                                        class="secondary small designer-wide"
                                    >
                                        "Create copies"
                                    </button>
                                </div>
                            </details>
                            <details
                                id="designer-radial-option"
                                class="designer-wide designer-repeat-options"
                            >
                                <summary>"Repeat around a point"</summary>
                                <div class="designer-fields">
                                    <label class="entry">
                                        <span>"Instances"</span>
                                        <input
                                            id="designer-radial-count"
                                            type="number"
                                            min="2"
                                            max="250"
                                            value="6"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Sweep (°)"</span>
                                        <input
                                            id="designer-radial-sweep"
                                            type="number"
                                            min="-360"
                                            max="360"
                                            step="any"
                                            value="360"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Centre X (mm)"</span>
                                        <input
                                            id="designer-radial-x"
                                            type="number"
                                            min="-1000"
                                            max="1000"
                                            step="any"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Centre Y (mm)"</span>
                                        <input
                                            id="designer-radial-y"
                                            type="number"
                                            min="-1000"
                                            max="1000"
                                            step="any"
                                        >
                                    </label>
                                    <p class="hint designer-wide">
                                        "Leave the centre blank to use the middle of the card."
                                    </p>
                                    <label class="designer-check designer-wide">
                                        <input
                                            id="designer-radial-rotate"
                                            type="checkbox"
                                            checked=""
                                        >
                                        "Rotate each copy"
                                    </label>
                                    <button
                                        id="designer-radial-repeat"
                                        type="button"
                                        class="secondary small designer-wide"
                                    >
                                        "Create copies"
                                    </button>
                                </div>
                            </details>
                            <div
                                id="designer-corners"
                                class="designer-fields designer-wide"
                                hidden=""
                            >
                                <label class="entry designer-wide">
                                    <span>"Corners"</span>
                                    <select id="designer-corner-style">
                                        <option value="square">"Square"</option>
                                        <option value="rounded">"Rounded"</option>
                                        <option value="chamfered">"Chamfered"</option>
                                    </select>
                                </label>
                                <div
                                    id="designer-corner-detail"
                                    class="designer-fields designer-wide"
                                    hidden=""
                                >
                                    <label class="entry">
                                        <span>"Corner size (mm)"</span>
                                        <input
                                            id="designer-corner-size"
                                            type="number"
                                            value="2.5"
                                            min="0.01"
                                            max="500"
                                            step="0.01"
                                        >
                                    </label>
                                    <label class="entry">
                                        <span>"Corner fill"</span>
                                        <input
                                            id="designer-corner-fill"
                                            type="color"
                                            value="#ffffff"
                                        >
                                    </label>
                                    <p class="hint designer-wide">
                                        "Match the solid colour behind the image. The size is capped at half the shorter side."
                                    </p>
                                </div>
                            </div>
                            <label
                                id="designer-lock-option"
                                class="designer-wide designer-check"
                            >
                                <input id="designer-lock" type="checkbox">
                                "Lock position and size"
                            </label>
                        </div>
                    </section>
                </fieldset>
            </div>
            <div id="designer-context" popover="auto" aria-label="Layer actions">
                <button
                    id="designer-edit-properties"
                    type="button"
                    class="designer-menu-item"
                    autofocus=""
                >
                    "Properties"
                </button>
                for (id, label, keys) in [
                    ("designer-menu-duplicate", "Duplicate", "Ctrl+J"),
                    ("designer-menu-lock", "Lock", ""),
                    ("designer-menu-front", "Bring to front", "Ctrl+Shift+]"),
                    ("designer-menu-forward", "Bring forward", "Ctrl+]"),
                    ("designer-menu-backward", "Send backward", "Ctrl+["),
                    ("designer-menu-back", "Send to back", "Ctrl+Shift+["),
                    ("designer-menu-delete", "Delete", "Del"),
                ] {
                    <button id=(id) type="button" class="designer-menu-item">
                        <span>(label)</span>
                        <kbd>(keys)</kbd>
                    </button>
                }
            </div>
            <div
                id="designer-readout"
                class="designer-readout"
                aria-hidden="true"
                hidden=""
            ></div>
        </section>
    })
}

#[component]
async fn contactless_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            class="contactless"
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
        >
            <path
                d="M8.5 9.5a4 4 0 0 1 0 5M12 7a7.5 7.5 0 0 1 0 10M15.5 4.5a11 11 0 0 1 0 15"
            ></path>
        </svg>
    })
}

#[component]
async fn card_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <rect x="2.5" y="5" width="19" height="14" rx="2.5"></rect>
            <path d="M6.5 15h4"></path>
        </svg>
    })
}

#[component]
async fn stack_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <rect x="6" y="3" width="15" height="10" rx="2"></rect>
            <path d="M3 9v8a2 2 0 0 0 2 2h12"></path>
        </svg>
    })
}

#[component]
async fn face_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <rect x="3" y="3" width="18" height="18" rx="3"></rect>
            <circle cx="12" cy="10" r="3"></circle>
            <path d="M6.5 19a6 6 0 0 1 11 0"></path>
        </svg>
    })
}

#[component]
async fn person_add_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <circle cx="10" cy="8" r="4"></circle>
            <path d="M3 20a7 7 0 0 1 12.5-4.3M19 14v6M16 17h6"></path>
        </svg>
    })
}

#[component]
async fn people_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <circle cx="9" cy="8" r="4"></circle>
            <path d="M2 20a7 7 0 0 1 14 0M16 4a4 4 0 0 1 0 8M22 20a7 7 0 0 0-4-6.3"></path>
        </svg>
    })
}

#[component]
async fn upload_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            class="drop-icon"
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <path
                d="M12 15V4M7.5 8.5 12 4l4.5 4.5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"
            ></path>
        </svg>
    })
}

#[component]
async fn download_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <path
                d="M12 4v11M7.5 10.5 12 15l4.5-4.5M4 15v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3"
            ></path>
        </svg>
    })
}

#[component]
async fn close_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
        >
            <path d="M6 6l12 12M18 6 6 18"></path>
        </svg>
    })
}

#[component]
async fn tusk_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg class="logo" viewBox="0 0 32 32" aria-hidden="true">
            <rect width="32" height="32" rx="9" fill="var(--brand)"></rect>
            <path
                d="M9 6c-1 12 5 19 17 20-8-3-12-10-12-20a2.5 2.5 0 0 0-5 0Z"
                fill="#fff"
            ></path>
        </svg>
    })
}

#[component]
async fn github_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg viewBox="0 0 16 16" aria-hidden="true">
            <path
                fill="currentColor"
                d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8Z"
            ></path>
        </svg>
    })
}

/// Both glyphs are drawn; the stylesheet shows the moon in light mode and the
/// sun in dark mode, so the button needs no state of its own.
#[component]
async fn theme_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <path class="moon" d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8Z"></path>
            <g class="sun">
                <circle cx="12" cy="12" r="4"></circle>
                <path
                    d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"
                ></path>
            </g>
        </svg>
    })
}

#[component]
async fn copy_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <rect x="9" y="9" width="12" height="12" rx="2"></rect>
            <path d="M5 15H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v1"></path>
        </svg>
    })
}

#[component]
async fn check_icon(cx: &Cx) -> topcoat::Result<impl View> {
    Ok(view! {
        <svg
            viewBox="0 0 24 24"
            aria-hidden="true"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            stroke-linecap="round"
            stroke-linejoin="round"
        >
            <path d="M20 6 9 17l-5-5"></path>
        </svg>
    })
}

#[cfg(test)]
mod tests {
    /// `client::element` panics on an id the page does not have, so check
    /// every id the browser code looks up by name. Ids that reach `element`
    /// through a loop are not seen here; tests/static_site.py covers those.
    #[test]
    fn every_element_the_browser_code_looks_up_is_in_the_page() {
        let html = super::render().unwrap();
        let sources = [
            include_str!("client.rs"),
            include_str!("batch/client.rs"),
            include_str!("net2/client.rs"),
            include_str!("net2/portraits.rs"),
            include_str!("people/client.rs"),
            include_str!("manage/client.rs"),
            include_str!("manage/site_client.rs"),
            include_str!("designer/client.rs"),
        ];
        let mut checked = 0;
        for source in sources {
            for call in [
                "element(\"",
                "on_click(\"",
                "input(\"",
                "button(\"",
                "disabled(\"",
            ] {
                for (at, _) in source.match_indices(call) {
                    // create_element("tr") is not a lookup
                    if source[..at].ends_with(|c: char| c == '_' || c.is_alphanumeric()) {
                        continue;
                    }
                    let rest = &source[at + call.len()..];
                    let id = &rest[..rest.find('"').unwrap()];
                    assert!(
                        html.contains(&format!("id=\"{id}\"")),
                        "no #{id} in the page"
                    );
                    checked += 1;
                }
            }
        }
        // A pattern that stopped matching would pass silently otherwise.
        assert!(checked > 50, "only {checked} lookups found");
    }
}
