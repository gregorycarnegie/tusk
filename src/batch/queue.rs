//! The assignment queue itself: who is next, which cards are taken, and every
//! step that changes that. All of it is proved. The fields are private, so the
//! rest of the app can only change a queue through these methods; each needs
//! nothing but `ok`, which `new` starts with and every method keeps.
// Verus cannot see through a closure.
#![allow(clippy::manual_map)]
use crate::{net2, reader::token::Token};
use vstd::prelude::*;

verus! {

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Format {
    #[default]
    Decimal,
    Hex,
}

pub struct Row {
    pub fields: Vec<String>,
    pub assigned: Option<Token>,
    pub skipped: bool,
    /// Net2 may or may not have saved this card; left out of the queue.
    pub unsure: bool,
    /// Their Net2 access has ended, so they get no card.
    pub expired: bool,
    pub eligible: bool,
}

impl Row {
    pub open spec fn waits(self) -> bool {
        self.eligible && self.assigned is None && !self.skipped && !self.unsure
    }

    /// How everyone starts: nobody expired is queued, nor, without `replace`,
    /// anyone who already has a number.
    pub open spec fn starts(self, person: (Vec<String>, bool), column: int, replace: bool) -> bool {
        let (fields, expired) = person;
        let numbered = column < fields.len() && trimmed(fields[column]@).len() > 0;
        self == Row {
            fields, assigned: None, skipped: false, unsure: false, expired,
            eligible: !expired && (replace || !numbered),
        }
    }
}

/// `next` is the first person still waiting for a card, if anyone is.
pub open spec fn is_next(rows: Seq<Row>, next: Option<usize>) -> bool {
    match next {
        Some(index) => index < rows.len() && rows[index as int].waits()
            && forall|i: int| 0 <= i < index ==> !(#[trigger] rows[i]).waits(),
        None => forall|i: int| 0 <= i < rows.len() ==> !(#[trigger] rows[i]).waits(),
    }
}

/// Nobody who has a card, was skipped or needs checking in Net2 is ever
/// picked, and nobody waiting is passed over.
fn next_waiting(rows: &[Row]) -> (out: Option<usize>)
    ensures is_next(rows@, out),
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
pub ghost enum Card {
    Number(int),
    Hex(Seq<char>),
}

pub open spec fn trim_start(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0].is_whitespace() { trim_start(text.drop_first()) } else { text }
}

pub open spec fn trimmed(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text.last().is_whitespace() { trimmed(text.drop_last()) }
    else { trim_start(text) }
}

pub open spec fn hex_key(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0] == '0' { hex_key(text.drop_first()) }
    else { text.map_values(|c: char| vstd::std_specs::char::to_ascii_lowercase(c)) }
}

/// The card a spreadsheet's Card Number cell names, if it names one.
pub open spec fn cell_card(text: Seq<char>, format: Format) -> Option<Card> {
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

pub open spec fn token_card(token: Token, format: Format) -> Card {
    if format is Hex { Card::Hex(hex_key(token.hex@)) } else { Card::Number(token.number as int) }
}

impl Row {
    /// The card this person has: the one just assigned, or else the sheet's.
    pub open spec fn card(self, column: int, format: Format) -> Option<Card> {
        match self.assigned {
            Some(token) => Some(token_card(token, format)),
            None => if column < self.fields.len() { cell_card(self.fields[column]@, format) } else { None },
        }
    }

    pub open spec fn holds(self, token: Token, column: int, format: Format) -> bool {
        self.card(column, format) == Some(token_card(token, format))
            || self.assigned is Some && self.assigned->0.hex@ == token.hex@
    }
}

pub(crate) fn chars(text: &str) -> (out: Vec<char>)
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
    pub open spec fn taking(self, card: Option<Token>) -> Row {
        Row { assigned: card, skipped: card is None, ..self }
    }

    pub open spec fn returned(self) -> Row {
        Row { assigned: None, skipped: false, ..self }
    }
}

/// Nobody else has a card that was handed out, not even in the spreadsheet.
pub open spec fn one_holder_each(rows: Seq<Row>, column: int, format: Format) -> bool {
    forall|i: int, j: int| 0 <= i < rows.len() && 0 <= j < rows.len() && i != j
        && (#[trigger] rows[i]).assigned is Some
        ==> rows[i].card(column, format) != (#[trigger] rows[j]).card(column, format)
}

/// `one_holder_each` now, and after each undo back to the start. With `replace`
/// an undo brings back a spreadsheet number that may since have been handed out,
/// so the present rows alone are not enough.
pub open spec fn sound(rows: Seq<Row>, history: Seq<usize>, column: int, format: Format) -> bool
    decreases history.len(),
{
    one_holder_each(rows, column, format) && (history.len() > 0 ==> {
        let last = history.last() as int;
        last < rows.len()
            && sound(rows.update(last, rows[last].returned()), history.drop_last(), column, format)
    })
}

/// Giving the next person a card `holder` did not find, or skipping them, keeps
/// the queue sound: undoing it restores every row exactly.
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
    let at = index as int;
    assert(rows.update(at, rows[at].taking(card)).update(at, rows[at]) =~= rows);
    assert(history.push(index).drop_last() =~= history);
}

/// Before the first card any format is sound, whatever the spreadsheet says.
proof fn no_cards_is_sound(rows: Seq<Row>, history: Seq<usize>, column: int, before: Format, format: Format)
    requires
        sound(rows, history, column, before),
        forall|i: int| 0 <= i < rows.len() ==> (#[trigger] rows[i]).assigned is None,
    ensures sound(rows, history, column, format),
    decreases history.len(),
{
    if history.len() > 0 {
        let last = history.last() as int;
        no_cards_is_sound(
            rows.update(last, rows[last].returned()), history.drop_last(), column, before, format,
        );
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

pub struct Queue {
    rows: Vec<Row>,
    /// Who each assignment or skip was for, oldest first.
    history: Vec<usize>,
    /// The tap waiting for Net2 to accept it.
    sending: Option<(usize, Token)>,
    /// Net2 user IDs, one per row, for a queue loaded from Net2.
    net2_ids: Option<Vec<i32>>,
    column: usize,
    format: Format,
    running: bool,
    /// There is work a download would save.
    dirty: bool,
    last_seen: Option<String>,
    /// The card on the reader that was just given to someone, for its LED.
    signal: Option<String>,
}

/// What a report from the reader led to.
pub enum Seen {
    Nothing,
    /// This person already has the card.
    Taken(usize),
    /// Net2 is being asked to save it for this person.
    Sending(usize),
    Given(usize),
}

#[cfg(verus_only)]
pub ghost struct QueueView {
    pub rows: Seq<Row>,
    pub history: Seq<usize>,
    pub sending: Option<(usize, Token)>,
    pub direct: bool,
    pub column: int,
    pub format: Format,
    pub running: bool,
    pub dirty: bool,
    pub last_seen: Option<Seq<char>>,
    pub signal: Option<Seq<char>>,
}

pub open spec fn text(value: Option<String>) -> Option<Seq<char>> {
    match value { Some(value) => Some(value@), None => None }
}

pub open spec fn hex_of(card: Option<Token>) -> Option<Seq<char>> {
    match card { Some(card) => Some(card.hex@), None => None }
}

#[cfg(verus_only)]
impl View for Queue {
    type V = QueueView;

    closed spec fn view(&self) -> QueueView {
        QueueView {
            rows: self.rows@,
            history: self.history@,
            sending: self.sending,
            direct: self.net2_ids is Some,
            column: self.column as int,
            format: self.format,
            running: self.running,
            dirty: self.dirty,
            last_seen: text(self.last_seen),
            signal: text(self.signal),
        }
    }
}

#[cfg(verus_only)]
impl QueueView {
    /// What is always true of a queue. While Net2 answers, the card it was
    /// asked about is still free and its person still waiting; and the reader
    /// only signals a card that somebody was given.
    pub open spec fn ok(self) -> bool {
        &&& sound(self.rows, self.history, self.column, self.format)
        &&& (self.sending matches Some((index, token)) ==> self.direct && self.free(index, token))
        &&& self.signal is Some ==> exists|i: int| 0 <= i < self.rows.len()
            && hex_of((#[trigger] self.rows[i]).assigned) == self.signal
    }

    /// This person is waiting and nobody else has the card.
    pub open spec fn free(self, index: usize, token: Token) -> bool {
        &&& index < self.rows.len()
        &&& self.rows[index as int].waits()
        &&& forall|i: int| 0 <= i < self.rows.len() && i != index
            ==> !(#[trigger] self.rows[i]).holds(token, self.column, self.format)
    }

    pub open spec fn recorded(self, index: usize, card: Option<Token>) -> QueueView {
        QueueView {
            rows: self.rows.update(index as int, self.rows[index as int].taking(card)),
            history: self.history.push(index),
            ..self
        }
    }

    /// A card saved to Net2 can only be removed in Net2.
    pub open spec fn can_undo(self) -> bool {
        self.sending is None && self.history.len() > 0
            && !(self.direct && self.rows[self.history.last() as int].assigned is Some)
    }
}

fn same_card(seen: &Option<String>, card: &Option<Token>) -> (out: bool)
    ensures out == (text(*seen) == hex_of(*card)),
{
    match (seen, card) {
        (Some(seen), Some(card)) => *seen == card.hex,
        (None, None) => true,
        _ => false,
    }
}

fn hex(card: &Option<Token>) -> (out: Option<String>)
    ensures text(out) == hex_of(*card),
{
    match card { Some(card) => Some(card.hex.clone()), None => None }
}

impl Queue {
    /// A queue of people, each with whether their Net2 access has expired.
    pub fn new(
        people: Vec<(Vec<String>, bool)>, column: usize, replace: bool, format: Format,
        net2_ids: Option<Vec<i32>>,
    ) -> (out: Queue)
        ensures
            out@.ok(),
            out@.rows.len() == people.len(),
            forall|i: int| 0 <= i < people.len()
                ==> (#[trigger] out@.rows[i]).starts(people@[i], column as int, replace),
            out@ == (QueueView {
                rows: out@.rows, history: Seq::empty(), sending: None, direct: net2_ids is Some,
                column: column as int, format, running: false, dirty: false, last_seen: None, signal: None,
            }),
    {
        let mut rows: Vec<Row> = Vec::new();
        for person in it: people
            invariant
                it.seq() == people@,
                rows.len() == it.index(),
                forall|i: int| 0 <= i < rows.len()
                    ==> (#[trigger] rows@[i]).starts(people@[i], column as int, replace),
        {
            let (fields, expired) = person;
            let numbered = column < fields.len() && !trim(&fields[column]).is_empty();
            rows.push(Row {
                fields, assigned: None, skipped: false, unsure: false, expired,
                eligible: !expired && (replace || !numbered),
            });
        }
        let out = Queue {
            rows, history: Vec::new(), sending: None, net2_ids, column, format,
            running: false, dirty: false, last_seen: None, signal: None,
        };
        assert(out@.history =~= Seq::empty());
        out
    }

    pub fn rows(&self) -> (out: &[Row])
        ensures out@ == self@.rows,
    { self.rows.as_slice() }

    pub fn net2_ids(&self) -> (out: Option<&Vec<i32>>)
        ensures (out is Some) == self@.direct,
    { self.net2_ids.as_ref() }

    pub fn sending(&self) -> (out: Option<&(usize, Token)>)
        ensures
            (out is Some) == (self@.sending is Some),
            out is Some ==> *out->0 == self@.sending->0,
    { self.sending.as_ref() }

    pub fn format(&self) -> (out: Format)
        ensures out == self@.format,
    { self.format }

    pub fn running(&self) -> (out: bool)
        ensures out == self@.running,
    { self.running }

    pub fn dirty(&self) -> (out: bool)
        ensures out == self@.dirty,
    { self.dirty }

    pub fn current(&self) -> (out: Option<usize>)
        ensures is_next(self@.rows, out),
    { next_waiting(self.rows.as_slice()) }

    pub fn pause(&mut self)
        requires old(self)@.ok(),
        ensures final(self)@.ok(), final(self)@ == (QueueView { running: false, ..old(self)@ }),
    { self.running = false; }

    /// The work so far has been downloaded.
    pub fn downloaded(&mut self)
        requires old(self)@.ok(),
        ensures final(self)@.ok(), final(self)@ == (QueueView { dirty: false, ..old(self)@ }),
    { self.dirty = false; }

    /// Change the format, unless a card has been handed out or is being saved.
    pub fn set_format(&mut self, format: Format)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            final(self)@ == old(self)@ || final(self)@ == (QueueView { format, ..old(self)@ }),
            old(self)@.sending is None
                && (forall|i: int| 0 <= i < old(self)@.rows.len() ==> (#[trigger] old(self)@.rows[i]).assigned is None)
                ==> final(self)@.format == format,
    {
        if self.sending.is_some() { return; }
        let mut i = 0;
        while i < self.rows.len()
            invariant
                i <= self.rows.len(), *self == *old(self), self@.ok(),
                forall|k: int| 0 <= k < i ==> (#[trigger] self@.rows[k]).assigned is None,
            decreases self.rows.len() - i,
        {
            if self.rows[i].assigned.is_some() {
                assert(self@.rows[i as int].assigned is Some);
                return;
            }
            i += 1;
        }
        proof { no_cards_is_sound(self@.rows, self@.history, self@.column, self@.format, format); }
        self.format = format;
    }

    /// Start, ignoring the card already on the reader.
    pub fn resume(&mut self, card: Option<&Token>)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            final(self)@ == (QueueView {
                running: !is_next(old(self)@.rows, None),
                last_seen: match card { Some(card) => Some(card.hex@), None => None },
                ..old(self)@
            }),
    {
        self.running = self.current().is_some();
        self.last_seen = match card { Some(card) => Some(card.hex.clone()), None => None };
    }

    /// Whether `card` is the one just given to someone.
    pub fn signals(&self, card: Option<&Token>) -> (out: bool)
        ensures out == (card is Some && self@.signal == Some(card->0.hex@)),
    {
        match (card, &self.signal) {
            (Some(card), Some(signal)) => *signal == card.hex,
            _ => false,
        }
    }

    /// Like `signals`, but only once per assignment. Net2 sends its
    /// token-found LEDs once and idle on every poll after, even with the card
    /// still held; sent on every poll, the reader stayed lit for minutes.
    pub fn take_signal(&mut self, card: Option<&Token>) -> (out: bool)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            out == (card is Some && old(self)@.signal == Some(card->0.hex@)),
            final(self)@ == if out { QueueView { signal: None, ..old(self)@ } } else { old(self)@ },
    {
        let signals = self.signals(card);
        if signals { self.signal = None; }
        signals
    }

    /// Record an assignment, or a skip if there is no card. The run ends with
    /// the last person waiting.
    fn record(&mut self, index: usize, card: Option<Token>)
        requires
            old(self)@.ok(),
            old(self)@.sending is None,
            index < old(self)@.rows.len(),
            old(self)@.rows[index as int].waits(),
            card is Some ==> old(self)@.free(index, card->0),
        ensures
            final(self)@.ok(),
            final(self)@ == (QueueView {
                running: old(self)@.running && !is_next(final(self)@.rows, None),
                ..old(self)@.recorded(index, card)
            }),
    {
        proof {
            recording_is_sound(self@.rows, self@.history, index, card, self@.column, self@.format);
        }
        self.rows[index].skipped = card.is_none();
        self.rows[index].assigned = card;
        self.history.push(index);
        assert(self@.rows =~= old(self)@.recorded(index, card).rows);
        if self.current().is_none() { self.running = false; }
        proof { self.still_signals(old(self)@, index as int); }
    }

    /// Changing someone who had no card leaves the signalled card's holder alone.
    proof fn still_signals(&self, before: QueueView, index: int)
        requires
            before.ok(),
            self@.signal == before.signal,
            self@.rows.len() == before.rows.len(),
            0 <= index < before.rows.len(),
            before.rows[index].assigned is None,
            forall|i: int| 0 <= i < before.rows.len() && i != index ==> #[trigger] self@.rows[i] == before.rows[i],
        ensures
            self@.signal is Some ==> exists|i: int| 0 <= i < self@.rows.len()
                && hex_of((#[trigger] self@.rows[i]).assigned) == self@.signal,
    {
        if self@.signal is Some {
            let i = choose|i: int| 0 <= i < before.rows.len()
                && hex_of((#[trigger] before.rows[i]).assigned) == before.signal;
            assert(self@.rows[i] == before.rows[i]);
        }
    }

    fn give(&mut self, index: usize, token: Token)
        requires
            old(self)@.ok(),
            old(self)@.sending is None,
            old(self)@.free(index, token),
        ensures
            final(self)@.ok(),
            final(self)@ == (QueueView {
                running: old(self)@.running && !is_next(final(self)@.rows, None),
                signal: if old(self)@.last_seen == Some(token.hex@) { Some(token.hex@) } else { None },
                ..old(self)@.recorded(index, Some(token))
            }),
    {
        let hex = token.hex.clone();
        let card = Some(token);
        // Net2 may answer after the card has been lifted.
        let held = same_card(&self.last_seen, &card);
        self.record(index, card);
        self.signal = if held { Some(hex) } else { None };
        assert(hex_of(self@.rows[index as int].assigned) == Some(token.hex@));
    }

    /// A report from the reader. Repeats of the same held card do nothing.
    pub fn observe(&mut self, card: Option<Token>) -> (out: Seen)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            hex_of(card) == old(self)@.last_seen ==> out is Nothing && final(self)@ == old(self)@,
            hex_of(card) != old(self)@.last_seen ==> {
                let before = QueueView { last_seen: hex_of(card), signal: None, ..old(self)@ };
                let idle = card is None || !before.running || before.sending is Some
                    || is_next(before.rows, None);
                match out {
                    Seen::Nothing => idle && final(self)@ == before,
                    Seen::Taken(other) => !idle && final(self)@ == before && other < before.rows.len()
                        && before.rows[other as int].holds(card->0, before.column, before.format),
                    Seen::Sending(index) => !idle && before.direct
                        && is_next(before.rows, Some(index)) && before.free(index, card->0)
                        && final(self)@ == (QueueView { sending: Some((index, card->0)), ..before }),
                    Seen::Given(index) => !idle && !before.direct
                        && is_next(before.rows, Some(index)) && before.free(index, card->0)
                        && final(self)@ == (QueueView {
                            running: !is_next(final(self)@.rows, None), dirty: true, signal: hex_of(card),
                            ..before.recorded(index, card)
                        }),
                }
            },
    {
        if same_card(&self.last_seen, &card) { return Seen::Nothing; }
        self.last_seen = hex(&card);
        self.signal = None;
        if !self.running || self.sending.is_some() { return Seen::Nothing; }
        let (token, index) = match (card, self.current()) {
            (Some(token), Some(index)) => (token, index),
            _ => return Seen::Nothing,
        };
        // Hundreds of students: a linear scan also checks existing CSV numbers.
        // ponytail: O(n) per tap; index values if batches grow beyond a few thousand.
        if let Some(other) = holder(self.rows.as_slice(), index, &token, self.column, self.format) {
            return Seen::Taken(other);
        }
        if self.net2_ids.is_some() {
            self.sending = Some((index, token));
            return Seen::Sending(index);
        }
        self.give(index, token);
        self.dirty = true;
        Seen::Given(index)
    }

    /// Net2 accepted the staged card: who it was for.
    pub fn saved(&mut self) -> (out: Option<usize>)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            match old(self)@.sending {
                None => out is None && final(self)@ == old(self)@,
                Some((index, token)) => out == Some(index) && final(self)@ == (QueueView {
                    sending: None,
                    running: old(self)@.running && !is_next(final(self)@.rows, None),
                    signal: if old(self)@.last_seen == Some(token.hex@) { Some(token.hex@) } else { None },
                    ..old(self)@.recorded(index, Some(token))
                }),
            },
    {
        match self.sending.take() {
            None => None,
            Some((index, token)) => {
                self.give(index, token);
                Some(index)
            }
        }
    }

    /// Net2 did not take the staged card. The person stays next unless they
    /// already had a card (`kept`) or the outcome is unknown (`unsure`).
    pub fn refused(&mut self, kept: bool, unsure: bool, stop: bool) -> (out: bool)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            match old(self)@.sending {
                None => !out && final(self)@ == old(self)@,
                Some((index, _)) => out && final(self)@ == (QueueView {
                    sending: None,
                    rows: old(self)@.rows.update(index as int, Row {
                        eligible: !kept, unsure, ..old(self)@.rows[index as int]
                    }),
                    running: old(self)@.running && !stop && !is_next(final(self)@.rows, None),
                    dirty: old(self)@.dirty || unsure,
                    ..old(self)@
                }),
            },
            !kept && !unsure ==> final(self)@.rows == old(self)@.rows,
    {
        let index = match self.sending.take() {
            None => return false,
            Some((index, _)) => index,
        };
        self.rows[index].eligible = !kept;
        self.rows[index].unsure = unsure;
        proof {
            assert(self@.rows =~= old(self)@.rows.update(index as int, Row {
                eligible: !kept, unsure, ..old(self)@.rows[index as int]
            }));
            a_refusal_is_sound(old(self)@.rows, self@.rows, self@.history, self@.column, self@.format);
            self.still_signals(old(self)@, index as int);
            if !kept && !unsure { assert(self@.rows =~= old(self)@.rows); }
        }
        // Only the page knows who to check, so leaving it must warn.
        if unsure { self.dirty = true; }
        if stop || self.current().is_none() { self.running = false; }
        true
    }

    /// Skip the next person: who it was.
    pub fn skip(&mut self) -> (out: Option<usize>)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            match out {
                None => final(self)@ == old(self)@
                    && (old(self)@.sending is Some || is_next(old(self)@.rows, None)),
                Some(index) => old(self)@.sending is None && is_next(old(self)@.rows, out)
                    && final(self)@ == (QueueView {
                        running: old(self)@.running && !is_next(final(self)@.rows, None),
                        // Nothing is lost by leaving a direct queue: Net2 already has it.
                        dirty: old(self)@.dirty || !old(self)@.direct,
                        ..old(self)@.recorded(index, None)
                    }),
            },
    {
        if self.sending.is_some() { return None; }
        let next = self.current();
        if let Some(index) = next {
            self.record(index, None);
            if self.net2_ids.is_none() { self.dirty = true; }
        }
        next
    }

    pub fn can_undo(&self) -> (out: bool)
        requires self@.ok(),
        ensures out == self@.can_undo(),
    {
        let steps = self.history.len();
        if self.sending.is_some() || steps == 0 { return false; }
        assert(self@.history.last() == self.history[steps - 1]);
        self.net2_ids.is_none() || self.rows[self.history[steps - 1]].assigned.is_none()
    }

    /// Undo the last assignment or skip: who it was for.
    pub fn undo(&mut self) -> (out: Option<usize>)
        requires old(self)@.ok(),
        ensures
            final(self)@.ok(),
            match out {
                None => !old(self)@.can_undo() && final(self)@ == old(self)@,
                Some(index) => old(self)@.can_undo() && index == old(self)@.history.last() && {
                    let row = old(self)@.rows[index as int];
                    final(self)@ == (QueueView {
                        rows: old(self)@.rows.update(index as int, row.returned()),
                        history: old(self)@.history.drop_last(),
                        running: false,
                        dirty: old(self)@.dirty || !old(self)@.direct,
                        signal: if row.assigned is Some { None } else { old(self)@.signal },
                        ..old(self)@
                    })
                },
            },
    {
        if !self.can_undo() { return None; }
        let last = self.history.pop();
        assert(self@.history =~= old(self)@.history.drop_last());
        if let Some(index) = last {
            let had_card = self.rows[index].assigned.is_some();
            self.rows[index].assigned = None;
            self.rows[index].skipped = false;
            assert(self@.rows =~= old(self)@.rows.update(index as int, old(self)@.rows[index as int].returned()));
            self.running = false;
            if self.net2_ids.is_none() { self.dirty = true; }
            if had_card { self.signal = None; } else {
                proof { self.still_signals(old(self)@, index as int); }
            }
        }
        last
    }
}

} // verus!
