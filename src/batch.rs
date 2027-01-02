//! Spreadsheet data and the assignment queue. Only Card Number changes on export.
//! A queue loaded from Net2 is direct: each tap is saved to Net2 first, and
//! only counts as assigned once Net2 has accepted it.
use crate::{
    net2::{self, User},
    sheet::Sheet,
    token::Token,
};
use vstd::prelude::*;

verus! {

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Format {
    #[default]
    Decimal,
    Hex,
}

} // verus!

impl Format {
    pub fn value(self, token: &Token) -> String {
        match self {
            Self::Decimal => token.number.to_string(),
            Self::Hex => token.hex.clone(),
        }
    }
}

verus! {

pub struct Row {
    pub fields: Vec<String>,
    pub assigned: Option<Token>,
    pub skipped: bool,
    /// Net2 may or may not have saved this card; left out of the queue.
    pub unsure: bool,
    /// Their Net2 access has ended, so they get no card.
    pub expired: bool,
    eligible: bool,
}

impl Row {
    spec fn waits(self) -> bool {
        self.eligible && self.assigned is None && !self.skipped && !self.unsure
    }
}

/// The first person still waiting for a card. Nobody who has one, was skipped
/// or needs checking in Net2 is ever picked, and nobody waiting is passed over.
fn next_waiting(rows: &[Row]) -> (out: Option<usize>)
    ensures
        match out {
            Some(index) => index < rows.len() && rows@[index as int].waits()
                && forall|i: int| 0 <= i < index ==> !(#[trigger] rows@[i]).waits(),
            None => forall|i: int| 0 <= i < rows.len() ==> !(#[trigger] rows@[i]).waits(),
        },
{
    let mut index = 0;
    while index < rows.len()
        invariant
            index <= rows.len(),
            forall|i: int| 0 <= i < index ==> !(#[trigger] rows@[i]).waits(),
        decreases rows.len() - index,
    {
        let row = &rows[index];
        if row.eligible && row.assigned.is_none() && !row.skipped && !row.unsure {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// What makes two card numbers the same card, however each is written.
#[cfg(verus_only)]
ghost enum Card {
    Number(int),
    Hex(Seq<char>),
}

spec fn trim_start(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0].is_whitespace() { trim_start(text.drop_first()) } else { text }
}

spec fn trimmed(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text.last().is_whitespace() { trimmed(text.drop_last()) }
    else { trim_start(text) }
}

spec fn hex_key(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0] == '0' { hex_key(text.drop_first()) }
    else { text.map_values(|c: char| vstd::std_specs::char::to_ascii_lowercase(c)) }
}

/// The card a spreadsheet's Card Number cell names, if it names one.
spec fn cell_card(text: Seq<char>, format: Format) -> Option<Card> {
    let text = trimmed(text);
    let digits = if text.len() > 0 && text[0] == '+' { text.drop_first() } else { text };
    if format is Hex {
        if text.len() == 0 { None } else { Some(Card::Hex(hex_key(text))) }
    } else if net2::all_digits(digits) && net2::decimal(digits) <= u32::MAX {
        Some(Card::Number(net2::decimal(digits)))
    } else {
        None
    }
}

spec fn token_card(token: Token, format: Format) -> Card {
    if format is Hex { Card::Hex(hex_key(token.hex@)) } else { Card::Number(token.number as int) }
}

impl Row {
    /// The card this person has: the one just assigned, or else the sheet's.
    spec fn card(self, column: int, format: Format) -> Option<Card> {
        match self.assigned {
            Some(token) => Some(token_card(token, format)),
            None => if column < self.fields.len() { cell_card(self.fields[column]@, format) } else { None },
        }
    }

    spec fn holds(self, token: Token, column: int, format: Format) -> bool {
        self.card(column, format) == Some(token_card(token, format))
            || self.assigned is Some && self.assigned->0.hex@ == token.hex@
    }
}

fn chars(text: &str) -> (out: Vec<char>)
    ensures out@ == text@,
{
    let mut all: Vec<char> = Vec::new();
    for c in it: text.chars()
        invariant all@ == it.seq().take(it.index()), it.seq() == text@,
    {
        all.push(c);
        assert(all@ =~= it.seq().take(it.index() + 1));
    }
    assert(all@ =~= text@);
    all
}

fn trim(text: &str) -> (out: Vec<char>)
    ensures out@ == trimmed(text@),
{
    let all = chars(text);
    assert(all@.take(all.len() as int) =~= all@);
    let mut end = all.len();
    while end > 0 && all[end - 1].is_whitespace()
        invariant end <= all.len(), trimmed(all@) == trimmed(all@.take(end as int)),
        decreases end,
    {
        proof { assert(all@.take(end as int).drop_last() =~= all@.take(end - 1)); }
        end -= 1;
    }
    let mut start = 0;
    while start < end && all[start].is_whitespace()
        invariant
            start <= end <= all.len(),
            trimmed(all@) == trim_start(all@.subrange(start as int, end as int)),
        decreases end - start,
    {
        proof {
            assert(all@.subrange(start as int, end as int).drop_first()
                =~= all@.subrange(start + 1, end as int));
        }
        start += 1;
    }
    vstd::slice::slice_to_vec(vstd::slice::slice_subrange(all.as_slice(), start, end))
}

/// A hex number without its leading zeros, in lower case.
fn hex_digits(text: &[char]) -> (out: Vec<char>)
    ensures out@ == hex_key(text@),
{
    let mut i = 0;
    assert(text@.skip(0) =~= text@);
    while i < text.len() && text[i] == '0'
        invariant i <= text.len(), hex_key(text@) == hex_key(text@.skip(i as int)),
        decreases text.len() - i,
    {
        assert(text@.skip(i as int).drop_first() =~= text@.skip(i + 1));
        i += 1;
    }
    let ghost zeros = i as int;
    let mut out = Vec::new();
    while i < text.len()
        invariant
            zeros <= i <= text.len(), hex_key(text@).len() == text.len() - zeros,
            out.len() == i - zeros,
            forall|k: int| 0 <= k < text.len() - zeros ==> #[trigger] hex_key(text@)[k]
                == vstd::std_specs::char::to_ascii_lowercase(text@[zeros + k]),
            forall|k: int| 0 <= k < out.len() ==> #[trigger] out@[k] == hex_key(text@)[k],
        decreases text.len() - i,
    {
        out.push(text[i].to_ascii_lowercase());
        i += 1;
    }
    assert(out@ =~= hex_key(text@));
    out
}

fn same_hex(text: &[char], token: &Token) -> (out: bool)
    ensures out == (hex_key(text@) == hex_key(token.hex@)),
{
    let (left, right) = (hex_digits(text), hex_digits(&chars(&token.hex)));
    let same = left == right;
    assert(same == (left@ =~= right@));
    same
}

fn holds(row: &Row, token: &Token, column: usize, format: Format) -> (out: bool)
    ensures out == row.holds(*token, column as int, format),
{
    if let Some(held) = &row.assigned {
        return held.hex == token.hex || match format {
            Format::Decimal => held.number == token.number,
            Format::Hex => same_hex(&chars(&held.hex), token),
        };
    }
    if column >= row.fields.len() { return false; }
    let text = trim(&row.fields[column]);
    match format {
        Format::Hex => !text.is_empty() && same_hex(&text, token),
        Format::Decimal => {
            let plus = !text.is_empty() && text[0] == '+';
            let digits = vstd::slice::slice_subrange(text.as_slice(), if plus { 1 } else { 0 }, text.len());
            proof {
                assert(digits@ =~= if plus { text@.drop_first() } else { text@ });
            }
            net2::number(digits) == Some(token.number)
        }
    }
}

/// The first other person who already has this card.
fn holder(rows: &[Row], index: usize, token: &Token, column: usize, format: Format) -> (out: Option<usize>)
    ensures
        match out {
            Some(other) => other < rows.len() && other != index
                && rows@[other as int].holds(*token, column as int, format),
            None => forall|i: int| 0 <= i < rows.len() && i != index
                ==> !(#[trigger] rows@[i]).holds(*token, column as int, format),
        },
{
    let mut other = 0;
    while other < rows.len()
        invariant
            other <= rows.len(),
            forall|i: int| 0 <= i < other && i != index
                ==> !(#[trigger] rows@[i]).holds(*token, column as int, format),
        decreases rows.len() - other,
    {
        if other != index && holds(&rows[other], token, column, format) { return Some(other); }
        other += 1;
    }
    None
}

impl Row {
    /// This person given a card, or skipped.
    spec fn taking(self, card: Option<Token>) -> Row {
        Row { assigned: card, skipped: card is None, ..self }
    }

    spec fn returned(self) -> Row {
        Row { assigned: None, skipped: false, ..self }
    }
}

/// Nobody else has a card that was handed out, not even in the spreadsheet.
spec fn one_holder_each(rows: Seq<Row>, column: int, format: Format) -> bool {
    forall|i: int, j: int| 0 <= i < rows.len() && 0 <= j < rows.len() && i != j
        && (#[trigger] rows[i]).assigned is Some
        ==> rows[i].card(column, format) != (#[trigger] rows[j]).card(column, format)
}

/// `one_holder_each` now, and after each undo back to the start. With `replace`
/// an undo brings back a spreadsheet number that may since have been handed out,
/// so the present rows alone are not enough.
spec fn sound(rows: Seq<Row>, history: Seq<usize>, column: int, format: Format) -> bool
    decreases history.len(),
{
    one_holder_each(rows, column, format) && (history.len() > 0 ==> {
        let last = history.last() as int;
        last < rows.len()
            && sound(rows.update(last, rows[last].returned()), history.drop_last(), column, format)
    })
}

/// Give the person a card, or skip them if there is none.
fn record(
    rows: &mut [Row], history: &mut Vec<usize>, index: usize, card: Option<Token>,
)
    ensures
        index < old(rows).len() ==> final(rows)@ == old(rows)@.update(index as int, old(rows)@[index as int].taking(card))
            && final(history)@ == old(history)@.push(index),
        index >= old(rows).len() ==> final(rows)@ == old(rows)@ && final(history)@ == old(history)@,
{
    if index < rows.len() {
        rows[index].skipped = card.is_none();
        rows[index].assigned = card;
        history.push(index);
    }
}

/// The person the last assignment or skip was for, if it can be undone. A card
/// saved to Net2 (`direct`) can only be removed there.
fn last_step(rows: &[Row], history: &[usize], direct: bool) -> (out: Option<usize>)
    ensures
        out == if history.len() > 0 && history@.last() < rows.len()
            && !(direct && rows@[history@.last() as int].assigned is Some)
        { Some(history@.last()) } else { None },
{
    if history.is_empty() { return None; }
    let index = history[history.len() - 1];
    if index < rows.len() && !(direct && rows[index].assigned.is_some()) { Some(index) } else { None }
}

/// Undo the last assignment or skip: who it was for, and whether they had a card.
fn take_back(rows: &mut [Row], history: &mut Vec<usize>, direct: bool) -> (out: Option<(usize, bool)>)
    ensures
        match out {
            Some((index, had_card)) => old(history).len() > 0 && index == old(history)@.last()
                && index < old(rows).len()
                && had_card == (old(rows)@[index as int].assigned is Some)
                && !(direct && had_card)
                && final(rows)@ == old(rows)@.update(index as int, old(rows)@[index as int].returned())
                && final(history)@ == old(history)@.drop_last(),
            None => final(rows)@ == old(rows)@ && final(history)@ == old(history)@
                && (old(history).len() == 0 || old(history)@.last() >= old(rows).len()
                    || direct && old(rows)@[old(history)@.last() as int].assigned is Some),
        },
{
    match last_step(rows, history.as_slice(), direct) {
        None => None,
        Some(index) => {
            history.pop();
            assert(history@ =~= old(history)@.drop_last());
            let had_card = rows[index].assigned.is_some();
            rows[index].assigned = None;
            rows[index].skipped = false;
            Some((index, had_card))
        }
    }
}

/// Undoing what was just recorded restores every row exactly.
proof fn undo_restores_the_rows(rows: Seq<Row>, index: int, card: Option<Token>)
    requires 0 <= index < rows.len(), rows[index].waits(),
    ensures ({
        let after = rows.update(index, rows[index].taking(card));
        after.update(index, after[index].returned()) == rows
    }),
{
    assert(rows.update(index, rows[index].taking(card)).update(index, rows[index]) =~= rows);
}

/// Giving the next person a card `holder` did not find, or skipping them, leaves
/// every handed-out card with one holder, now and after any undos.
proof fn recording_is_sound(
    rows: Seq<Row>, history: Seq<usize>, index: usize, card: Option<Token>, column: int, format: Format,
)
    requires
        sound(rows, history, column, format),
        index < rows.len(),
        rows[index as int].waits(),
        card is Some ==> forall|i: int| 0 <= i < rows.len() && i != index
            ==> !(#[trigger] rows[i]).holds(card->0, column, format),
    ensures
        sound(rows.update(index as int, rows[index as int].taking(card)), history.push(index), column, format),
{
    undo_restores_the_rows(rows, index as int, card);
    assert(history.push(index).drop_last() =~= history);
}

/// Undoing any number of steps does too.
proof fn undoing_is_sound(rows: Seq<Row>, history: Seq<usize>, column: int, format: Format)
    requires sound(rows, history, column, format), history.len() > 0,
    ensures ({
        let last = history.last() as int;
        sound(rows.update(last, rows[last].returned()), history.drop_last(), column, format)
    }),
{
}

/// A queue is sound before its first card, whatever the spreadsheet says and
/// whichever format is then picked.
proof fn no_cards_is_sound(rows: Seq<Row>, history: Seq<usize>, column: int, format: Format)
    requires
        forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).assigned is None,
        forall|i: int| 0 <= i < history.len() ==> (#[trigger] history[i]) < rows.len(),
    ensures sound(rows, history, column, format),
    decreases history.len(),
{
    if history.len() > 0 {
        let last = history.last() as int;
        no_cards_is_sound(rows.update(last, rows[last].returned()), history.drop_last(), column, format);
    }
}

/// Net2 refusing a card changes only flags, which keeps the queue sound.
proof fn a_refusal_is_sound(before: Seq<Row>, after: Seq<Row>, history: Seq<usize>, column: int, format: Format)
    requires
        sound(before, history, column, format),
        before.len() == after.len(),
        forall|i: int| 0 <= i < before.len() ==> (#[trigger] after[i]).fields == before[i].fields
            && after[i].assigned == before[i].assigned,
    ensures sound(after, history, column, format),
    decreases history.len(),
{
    assert forall|i: int, j: int| 0 <= i < after.len() && 0 <= j < after.len() && i != j
        && (#[trigger] after[i]).assigned is Some
        implies after[i].card(column, format) != (#[trigger] after[j]).card(column, format) by {
        assert(before[i].card(column, format) != before[j].card(column, format));
    }
    if history.len() > 0 {
        let last = history.last() as int;
        a_refusal_is_sound(
            before.update(last, before[last].returned()), after.update(last, after[last].returned()),
            history.drop_last(), column, format,
        );
    }
}

} // verus!

pub struct Batch {
    pub headers: Vec<String>,
    pub rows: Vec<Row>,
    pub format: Format,
    pub running: bool,
    pub notice: String,
    pub dirty: bool,
    /// Net2 user IDs, one per row, for a queue loaded from Net2.
    pub net2_ids: Option<Vec<i32>>,
    /// The tap waiting for Net2 to accept it.
    pub sending: Option<(usize, Token)>,
    /// Give a card to people who already have one.
    pub replace: bool,
    card_column: usize,
    first_column: usize,
    surname_column: usize,
    history: Vec<usize>,
    last_seen: Option<String>,
    /// The card on the reader that was just given to someone, for its LED.
    signal: Option<String>,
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
        let mut rows = Vec::new();
        for fields in sheet.rows {
            if fields[first_column].trim().is_empty() && fields[surname_column].trim().is_empty() {
                return Err(format!(
                    "Row {} has no first name or surname.",
                    rows.len() + 2
                ));
            }
            rows.push(Row {
                eligible: replace || fields[card_column].trim().is_empty(),
                fields,
                assigned: None,
                skipped: false,
                unsure: false,
                expired: false,
            });
        }
        if rows.is_empty() {
            return Err("The sheet has headers but no people to assign cards to.".into());
        }
        Ok(Self {
            headers: sheet.headers,
            rows,
            format,
            running: false,
            notice: String::new(),
            dirty: false,
            net2_ids: None,
            sending: None,
            replace,
            card_column,
            first_column,
            surname_column,
            history: Vec::new(),
            last_seen: None,
            signal: None,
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
        let mut batch = Self::new(sheet, [Some(1), Some(2), Some(3)], replace, Format::Decimal)?;
        batch.net2_ids = Some(users.iter().map(|user| user.id).collect());
        for (row, user) in batch.rows.iter_mut().zip(users) {
            row.expired = user.expired(today);
            row.eligible &= !row.expired;
        }
        let expired = batch.rows.iter().filter(|row| row.expired).count();
        if expired > 0 {
            let who = if expired == 1 { "person" } else { "people" };
            batch.notice =
                format!("Left out of the queue: {expired} {who} whose Net2 access has expired.");
        }
        Ok(batch)
    }

    pub fn name(&self, index: usize) -> String {
        [
            self.rows[index].fields[self.first_column].trim(),
            self.rows[index].fields[self.surname_column].trim(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    }

    pub fn current(&self) -> Option<usize> {
        next_waiting(&self.rows)
    }

    pub fn value(&self, index: usize) -> String {
        let row = &self.rows[index];
        row.assigned
            .as_ref()
            .map(|t| self.format.value(t))
            .unwrap_or_else(|| row.fields[self.card_column].clone())
    }

    pub fn row_status(&self, index: usize) -> &'static str {
        let row = &self.rows[index];
        if row.assigned.is_some() && self.net2_ids.is_some() {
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
        self.rows.iter().filter(|r| r.assigned.is_some()).count()
    }

    /// Whether `card` is the one just given to someone.
    pub fn signals(&self, card: Option<&Token>) -> bool {
        card.is_some_and(|card| self.signal.as_ref() == Some(&card.hex))
    }

    /// Like `signals`, but only once per assignment. Net2 sends its
    /// token-found LEDs once and idle on every poll after, even with the card
    /// still held; sent on every poll, the reader stayed lit for minutes.
    pub fn take_signal(&mut self, card: Option<&Token>) -> bool {
        let signals = self.signals(card);
        if signals {
            self.signal = None;
        }
        signals
    }

    pub fn can_undo(&self) -> bool {
        self.sending.is_none()
            && last_step(&self.rows, &self.history, self.net2_ids.is_some()).is_some()
    }

    pub fn resume(&mut self, card: Option<&Token>) {
        self.running = self.current().is_some();
        self.last_seen = card.map(|t| t.hex.clone());
        self.notice = if card.is_some() {
            "Remove the card already on the reader before starting.".into()
        } else {
            String::new()
        };
    }

    /// Observe changes, never repeated polling reports of the same held card.
    pub fn observe(&mut self, card: Option<&Token>) {
        let identity = card.map(|t| t.hex.clone());
        if identity == self.last_seen {
            return;
        }
        self.last_seen = identity;
        self.signal = None;
        if !self.running || self.sending.is_some() {
            return;
        }
        let (Some(token), Some(index)) = (card, self.current()) else {
            return;
        };
        // Hundreds of students: a linear scan also checks existing CSV numbers.
        // ponytail: O(n) per tap; index values if batches grow beyond a few thousand.
        let duplicate = holder(&self.rows, index, token, self.card_column, self.format);
        if let Some(other) = duplicate {
            self.notice = format!(
                "Card already belongs to {} (row {}). Use a different card.",
                self.name(other),
                other + 2
            );
            return;
        }
        if self.net2_ids.is_some() {
            let value = self.format.value(token);
            self.notice = format!("Saving {value} to {} in Net2…", self.name(index));
            self.sending = Some((index, token.clone()));
            return;
        }
        self.assign(index, token.clone());
        self.dirty = true;
    }

    fn assign(&mut self, index: usize, token: Token) {
        let value = self.format.value(&token);
        // Net2 may answer after the card has been lifted.
        self.signal = (self.last_seen.as_ref() == Some(&token.hex)).then(|| token.hex.clone());
        record(&mut self.rows, &mut self.history, index, Some(token));
        self.notice = format!(
            "{} {value} to {}. Remove this card before the next tap.",
            if self.net2_ids.is_some() {
                "Saved"
            } else {
                "Assigned"
            },
            self.name(index)
        );
        if self.current().is_none() {
            self.running = false;
        }
    }

    /// Net2 accepted the staged card.
    pub fn saved(&mut self) {
        if let Some((index, token)) = self.sending.take() {
            self.assign(index, token);
        }
    }

    /// Net2 did not take the staged card. The person stays next unless they
    /// already had a card (`kept`) or the outcome is unknown (`unsure`).
    pub fn refused(&mut self, message: String, kept: bool, unsure: bool, stop: bool) {
        let Some((index, _)) = self.sending.take() else {
            return;
        };
        self.rows[index].eligible &= !kept;
        self.rows[index].unsure = unsure;
        // Only the page knows who to check, so leaving it must warn.
        self.dirty |= unsure;
        self.running &= !stop && self.current().is_some();
        self.notice = message;
    }

    /// The Net2 user the staged card is for.
    pub fn sending_to(&self) -> Option<(i32, String, String)> {
        let (index, token) = self.sending.as_ref()?;
        let id = *self.net2_ids.as_ref()?.get(*index)?;
        Some((id, self.name(*index), self.format.value(token)))
    }

    pub fn skip(&mut self) {
        if self.sending.is_some() {
            return;
        }
        if let Some(index) = self.current() {
            record(&mut self.rows, &mut self.history, index, None);
            // Nothing is lost by leaving a direct queue: Net2 already has it.
            self.dirty |= self.net2_ids.is_none();
            self.notice = format!(
                "Skipped {}. Their original Card Number is unchanged.",
                self.name(index)
            );
            if self.current().is_none() {
                self.running = false;
            }
        }
    }

    pub fn undo(&mut self) {
        if self.sending.is_some() {
            return;
        }
        let direct = self.net2_ids.is_some();
        if let Some((index, had_card)) = take_back(&mut self.rows, &mut self.history, direct) {
            if had_card {
                self.signal = None;
            }
            self.running = false;
            self.dirty |= !direct;
            self.notice = format!(
                "Returned to {}. Press Start / resume when ready.",
                self.name(index)
            );
        }
    }

    /// A direct queue also gets a Result column, so the file says which
    /// people still need checking in Net2.
    pub fn export(&self) -> Result<Vec<u8>, String> {
        let direct = self.net2_ids.is_some();
        let mut headers = self.headers.clone();
        if direct {
            headers.push("Result".into());
        }
        let rows = self.rows.iter().enumerate().map(|(index, row)| {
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
        assert_eq!(batch.name(batch.current().unwrap()), "Jane Dawkins");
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
        assert!(batch.current().is_none());
        let exported = batch.export().unwrap();
        let reread = parse(&exported, false, Format::Decimal).unwrap();
        assert!(exported.starts_with(b"\xef\xbb\xbf"));
        assert_eq!(reread.rows[0].fields[3], "Comma, quote \" and\nnewline");
        assert_eq!(reread.rows[1].fields.len(), 5); // Sample's trailing empty field.
        assert_eq!(reread.value(0), "34935097");
        assert_eq!(reread.value(2), "0034935098");
        batch.undo();
        assert!(!batch.running);
        assert_eq!(batch.value(1), "");
        batch.skip();
        assert_eq!(batch.row_status(1), "Skipped");
        batch.undo();
        batch.format = Format::Hex;
        assert_eq!(batch.value(0), "5B7D4039");
        assert!(
            parse(
                b"Surname,First name,Card Number\nSmith,John,12345678,\n",
                true,
                Format::Decimal
            )
            .unwrap()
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
        assert_eq!(batch.current(), Some(0));
        batch.refused("Jane already has a card.".into(), true, false, false);
        assert_eq!((batch.row_status(0), batch.current()), ("Kept", Some(1)));
        batch.observe(None);
        batch.observe(Some(&card));
        batch.saved();
        assert_eq!(batch.row_status(1), "Saved to Net2");
        assert!(!batch.can_undo() && !batch.dirty);
        card.hex = "5B7D403A".into();
        card.number += 1;
        batch.observe(Some(&card));
        batch.refused("No answer.".into(), false, true, true);
        assert_eq!(batch.row_status(2), "Check in Net2");
        assert!(!batch.running && batch.current().is_none());
        assert!(batch.dirty, "an unknown outcome is unsaved work");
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
        batch.running = false;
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
        assert!(batch.signals(Some(&card(1))));
        assert!(!batch.signals(Some(&card(2))));
        batch.skip();
        batch.undo();
        assert!(
            batch.signals(Some(&card(1))),
            "undoing a skip keeps Jane's card"
        );
        batch.undo();
        assert!(
            !batch.signals(Some(&card(1))),
            "undoing Jane's card clears it"
        );
        batch.resume(None);
        batch.observe(Some(&card(1)));
        batch.observe(None);
        batch.observe(Some(&card(1)));
        assert!(
            !batch.signals(Some(&card(1))),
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
        assert!(!batch.signals(Some(&card(1))), "not until Net2 accepts it");
        batch.saved();
        assert!(batch.take_signal(Some(&card(1))));
        assert!(
            !batch.take_signal(Some(&card(1))),
            "once, however long it is held"
        );
        batch.observe(None);
        batch.observe(Some(&card(2)));
        batch.observe(None);
        batch.saved();
        assert!(
            !batch.signals(Some(&card(2))),
            "lifted before Net2 answered"
        );
    }

    #[test]
    fn skipping_or_undoing_in_a_csv_queue_is_unsaved_work() {
        let mut batch = queue("Doe,Jane,\nRoe,John,\n");
        batch.resume(None);
        batch.skip();
        assert!(batch.dirty && batch.running);
        assert_eq!(batch.current(), Some(1));
        batch.dirty = false;
        batch.undo();
        assert!(batch.dirty && !batch.running);
        assert_eq!(batch.current(), Some(0));
        batch.skip();
        batch.skip();
        assert!(!batch.running, "nobody left to tap for");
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
        assert!(!batch.can_undo());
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
        assert!(!batch.running);
        assert_eq!(batch.current(), Some(0), "not saved, so still next");
        assert_eq!(batch.notice, "Rate limited.");
        batch.resume(None);
        batch.observe(None);
        batch.observe(Some(&card(1)));
        batch.refused("Busy.".into(), false, false, false);
        assert!(batch.running);
        // a refusal with nothing staged changes nothing
        batch.refused("Stray.".into(), true, true, true);
        assert!(batch.running && batch.notice == "Busy.");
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
        assert_eq!(batch.current(), Some(1), "the last day still counts");
        batch.resume(None);
        batch.skip();
        batch.skip();
        assert_eq!(batch.current(), None);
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
    }

    #[test]
    fn a_csv_must_stay_a_manageable_size() {
        let rows = |n: usize| {
            let mut csv = "Surname,First name,Card Number\n".to_string();
            csv.push_str(&"Doe,Jane,\n".repeat(n));
            parse(csv.as_bytes(), false, Format::Decimal)
        };
        assert_eq!(rows(10_000).unwrap().rows.len(), 10_000);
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
                let values: Vec<u32> = (0..batch.rows.len())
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
            for (row, (first, surname, number, notes)) in reread.rows.iter().zip(&rows) {
                prop_assert_eq!(&row.fields, &[first.clone(), surname.clone(), number.clone(), notes.clone()]);
            }
        }

        #[test]
        fn no_file_makes_parsing_panic(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            let _ = parse(&bytes, false, Format::Decimal);
        }
    }
}
