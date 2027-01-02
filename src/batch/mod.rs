//! Spreadsheet data around the assignment queue (`crate::batch::queue`), and what the
//! operator is told. Only Card Number changes on export.
//! A queue loaded from Net2 is direct: each tap is saved to Net2 first, and
//! only counts as assigned once Net2 has accepted it.

#[cfg(target_arch = "wasm32")]
pub(crate) mod client;
pub mod queue;

pub use crate::batch::queue::Format;
use crate::{
    batch::queue::{Queue, Seen},
    net2::User,
    reader::token::Token,
    sheet::Sheet,
};

impl Format {
    pub fn value(self, token: &Token) -> String {
        match self {
            Self::Decimal => token.number.to_string(),
            Self::Hex => token.hex.clone(),
        }
    }
}

pub struct Batch {
    pub headers: Vec<String>,
    pub queue: Queue,
    pub notice: String,
    /// Give a card to people who already have one.
    pub replace: bool,
    card_column: usize,
    first_column: usize,
    surname_column: usize,
    bom: bool,
}

/// The columns a queue needs, in the order `Batch::new` takes them: what each
/// is called on screen, then other headings that mean the same.
pub const COLUMNS: [&[&str]; 3] = [
    &["First name", "Forename", "Given name"],
    &["Surname", "Last name", "Family name"],
    &["Card Number", "Card", "Card no"],
];

impl Batch {
    /// `columns` are the sheet's First name, Surname and Card Number columns.
    pub fn new(
        sheet: Sheet,
        columns: [Option<usize>; 3],
        replace: bool,
        format: Format,
    ) -> Result<Self, String> {
        let expired = vec![false; sheet.rows.len()];
        Self::build(sheet, columns, replace, format, expired, None)
    }

    /// `expired` has one entry per row, as does `net2_ids` for a direct queue.
    fn build(
        sheet: Sheet,
        columns: [Option<usize>; 3],
        replace: bool,
        format: Format,
        expired: Vec<bool>,
        net2_ids: Option<Vec<i32>>,
    ) -> Result<Self, String> {
        let mut picked = [0; 3];
        for ((index, column), names) in picked.iter_mut().zip(columns).zip(COLUMNS) {
            *index = column.ok_or_else(|| format!("Pick the {} column.", names[0]))?;
        }
        let [first_column, surname_column, card_column] = picked;
        if first_column == surname_column
            || surname_column == card_column
            || first_column == card_column
        {
            return Err(
                "Pick a different column for each of First name, Surname and Card Number.".into(),
            );
        }
        for (index, fields) in sheet.rows.iter().enumerate() {
            if fields[first_column].trim().is_empty() && fields[surname_column].trim().is_empty() {
                return Err(format!("Row {} has no first name or surname.", index + 2));
            }
        }
        if sheet.rows.is_empty() {
            return Err("The sheet has headers but no people to assign cards to.".into());
        }
        Ok(Self {
            headers: sheet.headers,
            queue: Queue::new(
                sheet.rows.into_iter().zip(expired).collect(),
                card_column,
                replace,
                format,
                net2_ids,
            ),
            notice: String::new(),
            replace,
            card_column,
            first_column,
            surname_column,
            bom: sheet.bom,
        })
    }

    /// A direct queue for Net2 users, in Net2 decimal. Its CSV download keeps
    /// the user IDs, so it is also a record of what was saved. People whose
    /// access ended before `today` (`YYYY-MM-DD`) are listed but not queued.
    pub fn from_users(users: &[User], replace: bool, today: &str) -> Result<Self, String> {
        if users.is_empty() {
            return Err("Net2 has no users there.".into());
        }
        let rows = users
            .iter()
            .map(|user| {
                let first = match [user.first.as_str(), &user.middle].join(" ").trim() {
                    "" if user.last.is_empty() => "(No name)".to_string(),
                    first => first.to_string(),
                };
                vec![user.id.to_string(), first, user.last.clone(), String::new()]
            })
            .collect();
        let sheet = Sheet {
            headers: ["User ID", "First name", "Surname", "Card Number"]
                .map(String::from)
                .to_vec(),
            rows,
            bom: false,
        };
        let expired: Vec<bool> = users.iter().map(|user| user.expired(today)).collect();
        let ids = users.iter().map(|user| user.id).collect();
        let count = expired.iter().filter(|&&expired| expired).count();
        let columns = [Some(1), Some(2), Some(3)];
        let mut batch = Self::build(sheet, columns, replace, Format::Decimal, expired, Some(ids))?;
        if count > 0 {
            let who = if count == 1 { "person" } else { "people" };
            batch.notice =
                format!("Left out of the queue: {count} {who} whose Net2 access has expired.");
        }
        Ok(batch)
    }

    pub fn name(&self, index: usize) -> String {
        [
            self.queue.rows()[index].fields[self.first_column].trim(),
            self.queue.rows()[index].fields[self.surname_column].trim(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    }

    pub fn value(&self, index: usize) -> String {
        let row = &self.queue.rows()[index];
        row.assigned
            .as_ref()
            .map(|t| self.queue.format().value(t))
            .unwrap_or_else(|| row.fields[self.card_column].clone())
    }

    pub fn row_status(&self, index: usize) -> &'static str {
        let row = &self.queue.rows()[index];
        if row.assigned.is_some() && self.direct() {
            "Saved to Net2"
        } else if row.assigned.is_some() {
            "Assigned"
        } else if row.unsure {
            "Check in Net2"
        } else if row.skipped {
            "Skipped"
        } else if row.expired {
            "Expired"
        } else if !row.eligible {
            "Kept"
        } else {
            "Waiting"
        }
    }

    pub fn assigned_count(&self) -> usize {
        self.queue
            .rows()
            .iter()
            .filter(|r| r.assigned.is_some())
            .count()
    }

    /// Whether each tap is saved to Net2, rather than kept for the CSV.
    pub fn direct(&self) -> bool {
        self.queue.net2_ids().is_some()
    }

    pub fn resume(&mut self, card: Option<&Token>) {
        self.queue.resume(card);
        self.notice = if card.is_some() {
            "Remove the card already on the reader before starting.".into()
        } else {
            String::new()
        };
    }

    /// Observe changes, never repeated polling reports of the same held card.
    pub fn observe(&mut self, card: Option<&Token>) {
        self.notice = match self.queue.observe(card.cloned()) {
            Seen::Nothing => return,
            Seen::Taken(other) => format!(
                "Card already belongs to {} (row {}). Use a different card.",
                self.name(other),
                other + 2
            ),
            Seen::Sending(index) => {
                let value = self.sending_to().map(|(.., value)| value);
                let value = value.unwrap_or_default();
                format!("Saving {value} to {} in Net2…", self.name(index))
            }
            Seen::Given(index) => self.given(index),
        };
    }

    fn given(&self, index: usize) -> String {
        format!(
            "{} {} to {}. Remove this card before the next tap.",
            if self.direct() { "Saved" } else { "Assigned" },
            self.value(index),
            self.name(index)
        )
    }

    /// Net2 accepted the staged card.
    pub fn saved(&mut self) {
        if let Some(index) = self.queue.saved() {
            self.notice = self.given(index);
        }
    }

    /// Net2 did not take the staged card; see `Queue::refused`.
    pub fn refused(&mut self, message: String, kept: bool, unsure: bool, stop: bool) {
        if self.queue.refused(kept, unsure, stop) {
            self.notice = message;
        }
    }

    /// The Net2 user the staged card is for.
    pub fn sending_to(&self) -> Option<(i32, String, String)> {
        let (index, token) = self.queue.sending()?;
        let id = *self.queue.net2_ids()?.get(*index)?;
        Some((id, self.name(*index), self.queue.format().value(token)))
    }

    pub fn skip(&mut self) {
        if let Some(index) = self.queue.skip() {
            self.notice = format!(
                "Skipped {}. Their original Card Number is unchanged.",
                self.name(index)
            );
        }
    }

    pub fn undo(&mut self) {
        if let Some(index) = self.queue.undo() {
            self.notice = format!(
                "Returned to {}. Press Start / resume when ready.",
                self.name(index)
            );
        }
    }

    /// A direct queue also gets a Result column, so the file says which
    /// people still need checking in Net2.
    pub fn export(&self) -> Result<Vec<u8>, String> {
        let direct = self.direct();
        let mut headers = self.headers.clone();
        if direct {
            headers.push("Result".into());
        }
        let rows = self.queue.rows().iter().enumerate().map(|(index, row)| {
            let mut fields = row.fields.clone();
            fields[self.card_column] = self.value(index);
            if direct {
                fields.push(self.row_status(index).into());
            }
            fields
        });
        crate::sheet::write_csv(&headers, rows, self.bom)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use googletest::prelude::{assert_that, contains_substring};
    use rstest::rstest;

    /// A queue from a file, its columns found by their headings.
    fn parse(bytes: &[u8], replace: bool, format: Format) -> Result<Batch, String> {
        let sheet = crate::sheet::read("people.csv", bytes)?;
        let columns = COLUMNS.map(|names| crate::sheet::guess(&sheet.headers, names));
        Batch::new(sheet, columns, replace, format)
    }

    #[test]
    fn guided_assignment_preserves_csv_and_requires_new_cards() {
        let input = "\u{feff}Surname,First name,Card Number,Notes\r\nDoe,John,,\"Comma, quote \"\" and\nnewline\"\r\nDawkins,Jane,,,\r\nKept,Student,0034935098,unchanged\r\n";
        let mut batch = parse(input.as_bytes(), false, Format::Decimal).unwrap();
        let card = Token {
            hex: "5B7D4039".into(),
            number: 34935097,
        };
        batch.resume(Some(&card));
        batch.observe(Some(&card)); // A card present before Start is not assigned.
        assert_eq!(batch.assigned_count(), 0);
        batch.observe(None);
        batch.observe(Some(&card));
        for _ in 0..20 {
            batch.observe(Some(&card));
        }
        assert_eq!(batch.assigned_count(), 1);
        assert_eq!(batch.name(batch.queue.current().unwrap()), "Jane Dawkins");
        batch.observe(None);
        batch.observe(Some(&card)); // A duplicate after lifting it is still refused.
        assert_eq!(batch.assigned_count(), 1);
        assert_that!(
            batch.notice,
            contains_substring("already belongs to John Doe")
        );
        let mut next = card.clone();
        next.hex = "5B7D403A".into();
        next.number += 1;
        batch.observe(Some(&next)); // Decimal collision with a preserved CSV number.
        assert_that!(
            batch.notice,
            contains_substring("already belongs to Student Kept")
        );
        next.hex = "5B7D403B".into();
        next.number += 1;
        batch.observe(Some(&next));
        assert!(batch.queue.current().is_none());
        let exported = batch.export().unwrap();
        let reread = parse(&exported, false, Format::Decimal).unwrap();
        assert!(exported.starts_with(b"\xef\xbb\xbf"));
        assert_eq!(
            reread.queue.rows()[0].fields[3],
            "Comma, quote \" and\nnewline"
        );
        assert_eq!(reread.queue.rows()[1].fields.len(), 5); // Sample's trailing empty field.
        assert_eq!(reread.value(0), "34935097");
        assert_eq!(reread.value(2), "0034935098");
        batch.undo();
        assert!(!batch.queue.running());
        assert_eq!(batch.value(1), "");
        batch.skip();
        assert_eq!(batch.row_status(1), "Skipped");
        batch.undo();
        batch.queue.set_format(Format::Hex);
        assert_eq!(batch.value(0), "34935097", "too late to change format");
        assert!(
            parse(
                b"Surname,First name,Card Number\nSmith,John,12345678,\n",
                true,
                Format::Decimal
            )
            .unwrap()
            .queue
            .current()
            .is_some()
        );
    }

    #[rstest]
    #[case::missing_surname(b"First name,Card Number\nJohn,1")]
    #[case::short_row(b"Surname,First name,Card Number\nDoe,John")]
    #[case::extra_field(b"Surname,First name,Card Number\nDoe,John,1,extra")]
    #[case::no_name(b"Surname,First name,Card Number\n,,")]
    #[case::no_people(b"Surname,First name,Card Number")]
    #[case::invalid_utf8(&[0xff])]
    #[case::duplicate_column(b"Surname,First name,Card Number,card number\nDoe,Jane,,\n")]
    fn invalid_csv_is_refused(#[case] input: &[u8]) {
        assert!(parse(input, false, Format::Decimal).is_err());
    }

    #[test]
    fn direct_queue_counts_a_card_only_once_net2_accepts_it() {
        let user = |id, first: &str, last: &str| User {
            id,
            first: first.into(),
            middle: String::new(),
            last: last.into(),
            has_image: false,
            expires: None,
        };
        let users = [
            user(8, "Jane", "Doe"),
            user(9, "", ""),
            user(12, "John", "Roe"),
        ];
        let mut batch = Batch::from_users(&users, false, TODAY).unwrap();
        assert_eq!(batch.name(1), "(No name)");
        let mut card = Token {
            hex: "5B7D4039".into(),
            number: 34935097,
        };
        batch.resume(None);
        batch.observe(Some(&card));
        assert_eq!(
            batch.sending_to(),
            Some((8, "Jane Doe".into(), "34935097".into()))
        );
        assert_eq!(batch.assigned_count(), 0);
        batch.skip(); // Nothing moves while Net2 is answering.
        assert_eq!(batch.queue.current(), Some(0));
        batch.refused("Jane already has a card.".into(), true, false, false);
        assert_eq!(
            (batch.row_status(0), batch.queue.current()),
            ("Kept", Some(1))
        );
        batch.observe(None);
        batch.observe(Some(&card));
        batch.saved();
        assert_eq!(batch.row_status(1), "Saved to Net2");
        assert!(!batch.queue.can_undo() && !batch.queue.dirty());
        card.hex = "5B7D403A".into();
        card.number += 1;
        batch.observe(Some(&card));
        batch.refused("No answer.".into(), false, true, true);
        assert_eq!(batch.row_status(2), "Check in Net2");
        assert!(!batch.queue.running() && batch.queue.current().is_none());
        assert!(batch.queue.dirty(), "an unknown outcome is unsaved work");
        let exported = String::from_utf8(batch.export().unwrap()).unwrap();
        assert_eq!(
            exported,
            "User ID,First name,Surname,Card Number,Result\r\n\
             8,Jane,Doe,,Kept\r\n\
             9,(No name),,34935097,Saved to Net2\r\n\
             12,John,Roe,,Check in Net2\r\n"
        );
    }

    fn card(n: u32) -> Token {
        Token {
            hex: format!("{n:08X}"),
            number: n,
        }
    }

    fn queue(rows: &str) -> Batch {
        let csv = format!("Surname,First name,Card Number\n{rows}");
        parse(csv.as_bytes(), false, Format::Decimal).unwrap()
    }

    #[test]
    fn a_paused_queue_ignores_taps() {
        let mut batch = queue("Doe,Jane,\nRoe,John,\n");
        batch.observe(Some(&card(1)));
        assert_eq!(batch.assigned_count(), 0);
        batch.resume(None);
        batch.queue.pause();
        batch.observe(None);
        batch.observe(Some(&card(1)));
        assert_eq!(batch.assigned_count(), 0);
    }

    #[test]
    fn only_the_card_just_assigned_and_still_held_signals() {
        let mut batch = queue(
            "Doe,Jane,
Roe,John,
Poe,Jim,
",
        );
        batch.resume(None);
        batch.observe(Some(&card(1)));
        assert!(batch.queue.signals(Some(&card(1))));
        assert!(!batch.queue.signals(Some(&card(2))));
        batch.skip();
        batch.undo();
        assert!(
            batch.queue.signals(Some(&card(1))),
            "undoing a skip keeps Jane's card"
        );
        batch.undo();
        assert!(
            !batch.queue.signals(Some(&card(1))),
            "undoing Jane's card clears it"
        );
        batch.resume(None);
        batch.observe(Some(&card(1)));
        batch.observe(None);
        batch.observe(Some(&card(1)));
        assert!(
            !batch.queue.signals(Some(&card(1))),
            "a re-tap is a duplicate, not a new card"
        );

        let user = |id| User {
            id,
            first: "A".into(),
            middle: String::new(),
            last: id.to_string(),
            has_image: false,
            expires: None,
        };
        let mut batch = Batch::from_users(&[user(1), user(2)], false, TODAY).unwrap();
        batch.resume(None);
        batch.observe(Some(&card(1)));
        assert!(
            !batch.queue.signals(Some(&card(1))),
            "not until Net2 accepts it"
        );
        batch.saved();
        assert!(batch.queue.take_signal(Some(&card(1))));
        assert!(
            !batch.queue.take_signal(Some(&card(1))),
            "once, however long it is held"
        );
        batch.observe(None);
        batch.observe(Some(&card(2)));
        batch.observe(None);
        batch.saved();
        assert!(
            !batch.queue.signals(Some(&card(2))),
            "lifted before Net2 answered"
        );
    }

    #[test]
    fn skipping_or_undoing_in_a_csv_queue_is_unsaved_work() {
        let mut batch = queue("Doe,Jane,\nRoe,John,\n");
        batch.resume(None);
        batch.skip();
        assert!(batch.queue.dirty() && batch.queue.running());
        assert_eq!(batch.queue.current(), Some(1));
        batch.queue.downloaded();
        batch.undo();
        assert!(batch.queue.dirty() && !batch.queue.running());
        assert_eq!(batch.queue.current(), Some(0));
        batch.skip();
        batch.skip();
        assert!(!batch.queue.running(), "nobody left to tap for");
    }

    #[test]
    fn undo_gives_back_a_replaced_number_only_after_its_new_holder_loses_it() {
        let csv = b"Surname,First name,Card Number\nDoe,Jane,1\nRoe,John,2\n";
        let mut batch = parse(csv, true, Format::Decimal).unwrap();
        batch.resume(None);
        batch.observe(Some(&card(5)));
        batch.observe(Some(&card(1))); // Jane's old card, now John's.
        assert_eq!((batch.value(0), batch.value(1)), ("5".into(), "1".into()));
        batch.undo();
        assert_eq!((batch.value(0), batch.value(1)), ("5".into(), "2".into()));
        batch.undo();
        assert_eq!((batch.value(0), batch.value(1)), ("1".into(), "2".into()));
        assert!(!batch.queue.can_undo());
    }

    #[test]
    fn a_refusal_that_stops_the_run_pauses_even_with_people_left() {
        let users: Vec<User> = (1..=3)
            .map(|id| User {
                id,
                first: "A".into(),
                middle: String::new(),
                last: id.to_string(),
                has_image: false,
                expires: None,
            })
            .collect();
        let mut batch = Batch::from_users(&users, false, TODAY).unwrap();
        batch.resume(None);
        batch.observe(Some(&card(1)));
        batch.refused("Rate limited.".into(), false, false, true);
        assert!(!batch.queue.running());
        assert_eq!(batch.queue.current(), Some(0), "not saved, so still next");
        assert_eq!(batch.notice, "Rate limited.");
        batch.resume(None);
        batch.observe(None);
        batch.observe(Some(&card(1)));
        batch.refused("Busy.".into(), false, false, false);
        assert!(batch.queue.running());
        // a refusal with nothing staged changes nothing
        batch.refused("Stray.".into(), true, true, true);
        assert!(batch.queue.running() && batch.notice == "Busy.");
    }

    const TODAY: &str = "2026-10-02";

    #[test]
    fn people_whose_access_expired_are_listed_but_never_queued() {
        let user = |id, expires: Option<&str>| User {
            id,
            first: "A".into(),
            middle: String::new(),
            last: id.to_string(),
            has_image: false,
            expires: expires.map(str::to_string),
        };
        let users = [
            user(1, Some("2026-10-01")),
            user(2, Some(TODAY)),
            user(3, None),
        ];
        // Not even when new cards were asked for.
        let mut batch = Batch::from_users(&users, true, TODAY).unwrap();
        assert_eq!(batch.row_status(0), "Expired");
        assert_that!(batch.notice, contains_substring(": 1 person whose"));
        assert_eq!(batch.queue.current(), Some(1), "the last day still counts");
        batch.resume(None);
        batch.skip();
        batch.skip();
        assert_eq!(batch.queue.current(), None);
        assert_eq!(batch.row_status(0), "Expired");
        let fresh = Batch::from_users(&users[1..], false, TODAY).unwrap();
        assert!(fresh.notice.is_empty());
    }

    #[test]
    fn a_net2_user_with_only_a_surname_keeps_it() {
        let only_surname = User {
            id: 5,
            first: String::new(),
            middle: String::new(),
            last: "Roe".into(),
            has_image: false,
            expires: None,
        };
        let batch = Batch::from_users(&[only_surname], false, TODAY).unwrap();
        assert_eq!(batch.name(0), "Roe");
        assert!(Batch::from_users(&[], false, TODAY).is_err());
    }

    #[test]
    fn hex_numbers_match_whatever_their_case_or_leading_zeros() {
        let mut batch = parse(
            b"Surname,First name,Card Number\nDoe,Jane,\nKept,Old,005b7d4039\n",
            false,
            Format::Hex,
        )
        .unwrap();
        batch.resume(None);
        batch.observe(Some(&card(0x5B7D4039)));
        assert_eq!(batch.assigned_count(), 0);
        assert_that!(batch.notice, contains_substring("Old Kept"));
        batch.observe(Some(&card(0x5B7D403A)));
        assert_eq!(batch.value(0), "5B7D403A");
    }

    #[test]
    fn a_csv_must_stay_a_manageable_size() {
        let rows = |n: usize| {
            let mut csv = "Surname,First name,Card Number\n".to_string();
            csv.push_str(&"Doe,Jane,\n".repeat(n));
            parse(csv.as_bytes(), false, Format::Decimal)
        };
        assert_eq!(rows(10_000).unwrap().queue.rows().len(), 10_000);
        assert!(rows(10_001).is_err());
    }

    use proptest::prelude::*;

    #[derive(Clone, Debug)]
    enum Op {
        Start,
        Tap(u32),
        Lift,
        Skip,
        Undo,
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            Just(Op::Start),
            (0u32..6).prop_map(Op::Tap),
            Just(Op::Lift),
            Just(Op::Skip),
            Just(Op::Undo),
        ]
    }

    proptest! {
        /// Whatever the operator does, and in whatever order, a card never
        /// ends up with two people, including the numbers already in the CSV.
        #[test]
        fn a_card_never_belongs_to_two_people(ops in prop::collection::vec(op(), 0..60)) {
            let mut batch = queue("A,A,\nB,B,\nC,C,00000003\nD,D,\nE,E,\n");
            let mut on_reader = None;
            for op in ops {
                match op {
                    Op::Start => batch.resume(on_reader.as_ref()),
                    Op::Tap(n) => on_reader = Some(card(n)),
                    Op::Lift => on_reader = None,
                    Op::Skip => batch.skip(),
                    Op::Undo => batch.undo(),
                }
                batch.observe(on_reader.as_ref());
                let values: Vec<u32> = (0..batch.queue.rows().len())
                    .filter_map(|i| batch.value(i).parse().ok())
                    .collect();
                for (i, value) in values.iter().enumerate() {
                    prop_assert!(!values[i + 1..].contains(value), "{value} twice: {values:?}");
                }
                prop_assert_eq!(batch.value(2), "00000003");
            }
        }

        /// Names, notes and card numbers survive a trip through the tool
        /// untouched, whatever commas, quotes or line breaks they hold.
        #[test]
        fn a_downloaded_csv_reads_back_as_it_was_loaded(
            rows in prop::collection::vec(
                ("[A-Za-z]{1,8}", r#"(\PC|[,"\r\n]){0,12}"#, "[0-9]{0,8}", r#"(\PC|[,"\r\n]){0,12}"#),
                1..20,
            ),
            bom: bool,
        ) {
            let mut writer = csv::Writer::from_writer(Vec::new());
            writer.write_record(["First name", "Surname", "Card Number", "Notes"]).unwrap();
            for (first, surname, number, notes) in &rows {
                writer.write_record([first, surname, number, notes]).unwrap();
            }
            let mut input = if bom { b"\xef\xbb\xbf".to_vec() } else { vec![] };
            input.extend(writer.into_inner().unwrap());
            let batch = parse(&input, false, Format::Decimal).unwrap();
            let exported = batch.export().unwrap();
            prop_assert_eq!(exported.starts_with(b"\xef\xbb\xbf"), bom);
            let reread = parse(&exported, false, Format::Decimal).unwrap();
            for (row, (first, surname, number, notes)) in reread.queue.rows().iter().zip(&rows) {
                prop_assert_eq!(&row.fields, &[first.clone(), surname.clone(), number.clone(), notes.clone()]);
            }
        }

        #[test]
        fn no_file_makes_parsing_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            let _ = parse(&bytes, false, Format::Decimal);
        }
    }
}
