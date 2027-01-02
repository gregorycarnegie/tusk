//! The Net2 Local API without the browser: server URLs, error messages, the
//! JSON records Tusk reads, and the portrait file rules. `client` makes
//! the requests. Net2's nginx answers CORS for any origin, so the page talks
//! to it directly and no Tusk server is needed.

#[cfg(target_arch = "wasm32")]
pub(crate) mod client;
#[cfg(target_arch = "wasm32")]
pub(crate) mod portraits;
pub mod tsql;

use sea_query::{Expr, JoinType, Order, Query};
use serde_json::Value;
use vstd::prelude::*;

/// Net2's token types: the API's name, then the label Net2 shows, in Net2's
/// order. Net2's "Dual credential" has no API name, so it is not offered.
pub const TOKEN_TYPES: [(&str, &str); 9] = [
    ("Unspecified", "Unspecified"),
    ("ProxCard", "Proximity card"),
    ("ProxIsoCard", "Proximity ISO card"),
    (
        "ProxIsoCardWithoutMagstripe",
        "Proximity ISO card no magstripe",
    ),
    ("Keyfob", "Keyfob"),
    ("HandsFreeToken", "Hands free token"),
    ("HandsFreeKeyCard", "Hands free keycard"),
    ("Watchprox", "Watchprox"),
    (
        "FingerprintVerificationCard",
        "Fingerprint verification card",
    ),
];

/// The type preselected until someone picks another.
pub const DEFAULT_TOKEN_TYPE: &str = "ProxIsoCardWithoutMagstripe";

pub const MAX_IMAGE_BYTES: usize = 3 * 1024 * 1024 + 512 * 1024;
pub const MAX_PIXELS: u64 = 40_000_000;
verus! {

/// The longest side of a photo Tusk converts. Plenty for an ID card.
pub const MAX_EDGE: u32 = 1200;

} // verus!

/// A refusal by Net2, or no answer at all.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub message: String,
    /// The write may have landed; do not silently retry.
    pub uncertain: bool,
    /// Stop the run: the session is gone or the server is rate limiting.
    pub halt: bool,
    /// The access token was refused, so the session must be dropped.
    pub expired: bool,
    /// Signing in needs an MFA code: see [`mfa_challenge`].
    pub challenge: Option<(String, String)>,
}

pub fn failure(message: impl Into<String>, uncertain: bool, halt: bool) -> Failure {
    Failure {
        message: message.into(),
        uncertain,
        halt,
        expired: false,
        challenge: None,
    }
}

pub const UNCERTAIN_WRITE: &str =
    "Net2 did not confirm this change. Check it in Net2 before trying again.";

const NOT_SIGNED_IN: &str = "Not signed in to Net2. Connect again.";
const WRONG_OPERATOR: &str = "Net2 didn't accept the operator name or password.";

/// Only a bare https origin, so credentials cannot go in clear text or to a
/// path that is not the API root.
pub fn parse_origin(value: &str) -> Result<String, String> {
    let host = value
        .trim()
        .trim_end_matches('/')
        .strip_prefix("https://")
        .filter(|host| !host.is_empty() && !host.contains(['/', '?', '#', '@', ' ', '\\']));
    host.map(|host| format!("https://{}", host.to_ascii_lowercase()))
        .ok_or_else(|| {
            "Enter the Net2 server as https://name:port, without a path such as /api/v1.".into()
        })
}

pub fn status_failure(status: u16, retry_after: Option<&str>, write: bool, body: &str) -> Failure {
    let mut message = match status {
        400 => "Net2 refused the request.".to_string(),
        401 => NOT_SIGNED_IN.to_string(),
        403 => "Your Net2 operator or integration does not have permission.".to_string(),
        404 => "Not found in Net2.".to_string(),
        413 => "The image is larger than Net2 accepts.".to_string(),
        429 => match retry_after {
            Some(seconds) => format!("Net2 is rate limiting. Try again after {seconds} seconds."),
            None => "Net2 is rate limiting. Wait a minute, then try again.".to_string(),
        },
        other => format!("Net2 returned HTTP {other}."),
    };
    // Only error fields: sign-in responses can also carry tokens.
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        let details = ["error", "error_description", "message", "Message"]
            .into_iter()
            .filter_map(|key| value.get(key).and_then(Value::as_str))
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        if !details.is_empty() {
            message.push_str(&format!(" Net2 says: {}.", details.trim_end_matches('.')));
        }
    }
    if message.contains("invalid_client") {
        message.push_str(" Use the licence's ClientID attribute, not its Id.");
    }
    Failure {
        message: message.chars().take(600).collect(),
        uncertain: write && status >= 500,
        halt: matches!(status, 401 | 403 | 429),
        expired: status == 401,
        challenge: mfa_challenge(body),
    }
}

/// A 401 while signing in means the operator, not an expired session.
pub fn sign_in_failure(mut problem: Failure) -> Failure {
    if problem.expired {
        problem.message = problem.message.replacen(NOT_SIGNED_IN, WRONG_OPERATOR, 1);
    }
    problem
}

/// The sign-in reply's access token. It goes into an Authorization header,
/// where anything but visible ASCII makes the browser throw.
pub fn access_token(reply: &str) -> Option<String> {
    serde_json::from_str::<Value>(reply)
        .ok()?
        .get("access_token")?
        .as_str()
        .filter(|token| !token.is_empty() && token.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_string)
}

/// The challenge token and code type when Net2 answers a password with "MFA
/// required" (`userChallengeToken`, `userChallengeTypes`, read from Net2's
/// MfaRequiredException; the HTTP status is unverified). Email is preferred,
/// as asking Net2 to send the code is the point; otherwise the first offered.
pub fn mfa_challenge(reply: &str) -> Option<(String, String)> {
    let value = serde_json::from_str::<Value>(reply).ok()?;
    let token = text(&value, "userChallengeToken");
    if token.is_empty() {
        return None;
    }
    let offered: Vec<&str> = field(&value, "userChallengeTypes")
        .and_then(Value::as_array)
        .map(|types| types.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let kind = match offered.first() {
        Some(first) if !offered.iter().any(|t| t.eq_ignore_ascii_case("email")) => first,
        _ => "Email",
    };
    Some((token, kind.to_string()))
}

/// The sign-in reply's refresh token, if Net2 granted one. It only ever goes
/// back to Net2 in a form body, so any non-empty text will do.
pub fn refresh_token(reply: &str) -> Option<String> {
    serde_json::from_str::<Value>(reply)
        .ok()?
        .get("refresh_token")?
        .as_str()
        .filter(|token| !token.is_empty())
        .map(str::to_string)
}

/// Net2 documents camelCase but its examples are PascalCase; accept either.
pub(crate) fn field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).or_else(|| {
        let mut chars = key.chars();
        let pascal: String = chars
            .next()
            .map(|c| c.to_ascii_uppercase())
            .into_iter()
            .chain(chars)
            .collect();
        value.get(pascal)
    })
}

pub(crate) fn text(value: &Value, key: &str) -> String {
    field(value, key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct User {
    pub id: i32,
    pub first: String,
    pub middle: String,
    pub last: String,
    pub has_image: bool,
    /// The last day of access, `YYYY-MM-DD` in the server's time.
    pub expires: Option<String>,
}

/// A missing or malformed date, or one before 1900 (a "no date" placeholder
/// like 0001-01-01), means the person has no expiry, never that they expired.
fn expiry(value: &Value) -> Option<String> {
    let date = field(value, "expiryDate")?.as_str()?.get(..10)?;
    let shaped = date.bytes().enumerate().all(|(i, b)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    });
    (shaped && date >= "1900").then(|| date.to_string())
}

impl User {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            id: field(value, "id")?.as_i64()?.try_into().ok()?,
            first: text(value, "firstName"),
            middle: text(value, "middleName"),
            last: text(value, "lastName"),
            has_image: field(value, "hasImage")?.as_bool()?,
            expires: expiry(value),
        })
    }

    /// Access ended before `today` (`YYYY-MM-DD`). The expiry day itself
    /// still counts, as greboid/net2 treats it.
    pub fn expired(&self, today: &str) -> bool {
        self.expires.as_deref().is_some_and(|date| date < today)
    }

    pub fn name(&self) -> String {
        let name = [&self.first, &self.middle, &self.last]
            .into_iter()
            .filter(|part| !part.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");
        if name.is_empty() {
            "(No name)".into()
        } else {
            name
        }
    }
}

const UNEXPECTED: &str = "Net2 sent a reply Tusk does not understand.";

/// The user must be the one asked for, so a proxy or a wrong path cannot pass
/// off another record as theirs.
pub fn read_user(body: &str, expected: i32) -> Result<User, String> {
    serde_json::from_str::<Value>(body)
        .ok()
        .as_ref()
        .and_then(User::from_json)
        .filter(|user| user.id == expected)
        .ok_or_else(|| UNEXPECTED.into())
}

/// Users in Net2's order. A record that cannot be read fails the whole list
/// rather than quietly leaving someone out of the queue.
pub fn read_users(body: &str) -> Result<Vec<User>, String> {
    let list: Vec<Value> = serde_json::from_str(body).map_err(|_| UNEXPECTED.to_string())?;
    list.iter()
        .map(|value| User::from_json(value).ok_or_else(|| UNEXPECTED.to_string()))
        .collect()
}

/// Departments or access levels: Net2 lists both as `{id, name}`. Sorted by
/// name, as a picker shows them.
pub fn read_named(body: &str) -> Vec<(i32, String)> {
    let list: Vec<Value> = serde_json::from_str(body).unwrap_or_default();
    let mut departments: Vec<_> = list
        .iter()
        .filter_map(|value| {
            let id = field(value, "id")?.as_i64()?.try_into().ok()?;
            Some((id, text(value, "name")))
        })
        .collect();
    departments.sort_by_key(|(_, name)| name.to_lowercase());
    departments
}

/// Net2's custom fields, or its defaults when it does not list them.
pub fn read_custom_fields(body: &str) -> Vec<crate::people::Custom> {
    let list: Vec<Value> = serde_json::from_str(body).unwrap_or_default();
    let fields: Vec<_> = list
        .iter()
        .filter_map(|value| {
            Some(crate::people::Custom {
                id: field(value, "id")?.as_i64()?.try_into().ok()?,
                name: Some(text(value, "name")).filter(|name| !name.is_empty())?,
                max: field(value, "maxLength")
                    .and_then(Value::as_u64)
                    .filter(|&max| max > 0)
                    .map(|max| max as usize),
            })
        })
        .collect();
    if fields.is_empty() {
        crate::people::default_custom()
    } else {
        fields
    }
}

/// The new user's ID from Net2's reply to `POST /users`, which must be the
/// person that was sent.
pub fn created_id(body: &str, first: &str, last: &str) -> Result<i32, String> {
    let value: Value = serde_json::from_str(body).map_err(|_| UNEXPECTED.to_string())?;
    let id = field(&value, "id")
        .and_then(Value::as_i64)
        .and_then(|id| i32::try_from(id).ok())
        .filter(|&id| id > 0);
    match id {
        Some(id) if text(&value, "firstName") == first && text(&value, "lastName") == last => {
            Ok(id)
        }
        _ => Err(UNEXPECTED.into()),
    }
}

/// Who holds a card, from Net2's own tables: the REST API cannot search by
/// card. The aliases are lower case because querydb rewrites leading capitals.
pub fn owner_query(card: u32) -> String {
    // Here only: ExprTrait gives every type an `eq` and a `max`.
    use sea_query::ExprTrait;
    let mut query = Query::select();
    for (table, column, alias) in [
        ("c", "LostCard", "lost"),
        ("c", "UserID", "userid"),
        ("u", "FirstName", "firstname"),
        ("u", "MiddleName", "middlename"),
        ("u", "Surname", "surname"),
        ("u", "DepartmentName", "department"),
    ] {
        query.expr_as(Expr::col((table, column)), alias);
    }
    query
        .from_as(("sdk", "Cards"), "c")
        .join_as(
            JoinType::LeftJoin,
            ("sdk", "UsersEx"),
            "u",
            Expr::col(("u", "UserID")).equals(("c", "UserID")),
        )
        .and_where(Expr::col(("c", "CardNumber")).eq(card))
        .order_by(("c", "LostCard"), Order::Asc);
    crate::net2::tsql::sql(&query)
}

/// When and where a person last used a card, from Net2's own tables.
pub fn last_access_query(user: i32) -> String {
    use sea_query::ExprTrait;
    let query = Query::select()
        .expr_as(Expr::col("LastAccessTime"), "lastaccesstime")
        .expr_as(Expr::col("LastKnownLocation"), "lastarea")
        .from(("sdk", "UsersEx"))
        .and_where(Expr::col("UserID").eq(user))
        .to_owned();
    crate::net2::tsql::sql(&query)
}

/// What Net2 knows about a card, in one line.
pub fn describe_owners(body: &str) -> Result<String, String> {
    let rows: Vec<Value> = serde_json::from_str(body).map_err(|_| UNEXPECTED.to_string())?;
    if rows.is_empty() {
        return Ok("Not in Net2".into());
    }
    let holders = rows
        .iter()
        .map(|row| {
            let user = User {
                id: row.get("userid")?.as_i64()?.try_into().ok()?,
                first: text(row, "firstname"),
                middle: text(row, "middlename"),
                last: text(row, "surname"),
                has_image: false,
                expires: None,
            };
            let mut line = format!("{} (user {})", user.name(), user.id);
            match text(row, "department").as_str() {
                "" => {}
                department => line.push_str(&format!(" · {department}")),
            }
            if row.get("lost").and_then(Value::as_bool) == Some(true) {
                line.push_str(" · marked lost");
            }
            Some(line)
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| UNEXPECTED.to_string())?;
    Ok(holders.join("; "))
}

/// The user's tokens that are not marked lost.
fn active_tokens(body: &str) -> Result<Vec<Value>, String> {
    let list: Vec<Value> = serde_json::from_str(body).map_err(|_| UNEXPECTED.to_string())?;
    Ok(list
        .into_iter()
        .filter(|token| {
            !field(token, "isLost")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter(|token| !text(token, "tokenValue").is_empty())
        .collect())
}

/// Card numbers the user holds that are not marked lost.
pub fn read_cards(body: &str) -> Result<Vec<String>, String> {
    Ok(active_tokens(body)?
        .iter()
        .map(|token| text(token, "tokenValue"))
        .collect())
}

/// For each working card except `keep`: its token ID, number, and the body
/// that marks it lost. Built fresh, so a PascalCase reply cannot leave two
/// spellings of `isLost` in it.
pub fn lost_tokens(body: &str, keep: &str) -> Result<Vec<(i64, String, Value)>, String> {
    active_tokens(body)?
        .iter()
        .filter(|token| text(token, "tokenValue") != keep)
        .map(|token| {
            let id = field(token, "id")
                .and_then(Value::as_i64)
                .ok_or_else(|| UNEXPECTED.to_string())?;
            let value = text(token, "tokenValue");
            // Net2 refuses a PUT whose body has no id, or one that is not the
            // token in the path: "Id of the token must match the token you
            // are updating." Found on a real Net2, 2026-10-18.
            let body = serde_json::json!({
                "id": id,
                "tokenType": text(token, "tokenType"),
                "tokenValue": value,
                "isLost": true,
            });
            Ok((id, value, body))
        })
        .collect()
}

const NAME_RULE: &str =
    "Name the file with its Net2 user ID, like 12345.jpg, with no leading zeros.";

verus! {

pub open spec fn all_digits(text: Seq<char>) -> bool {
    text.len() > 0 && forall|i: int| 0 <= i < text.len() ==> '0' <= #[trigger] text[i] <= '9'
}

pub open spec fn decimal(digits: Seq<char>) -> int
    decreases digits.len(),
{
    if digits.len() == 0 { 0 }
    else { decimal(digits.drop_last()) * 10 + (digits.last() as int - '0' as int) }
}

/// The number these ASCII digits write.
pub(crate) fn number(digits: &[char]) -> (out: Option<u32>)
    ensures
        match out {
            Some(n) => all_digits(digits@) && n == decimal(digits@),
            None => !all_digits(digits@) || decimal(digits@) > u32::MAX,
        },
{
    if digits.is_empty() { return None; }
    let mut n = 0u32;
    let mut i = 0;
    while i < digits.len()
        invariant
            i <= digits.len(), digits.len() > 0,
            n == decimal(digits@.take(i as int)),
            forall|j: int| 0 <= j < i ==> '0' <= #[trigger] digits@[j] <= '9',
        decreases digits.len() - i,
    {
        let digit = (digits[i] as u32).wrapping_sub('0' as u32);
        if digit > 9 { return None; }
        proof {
            assert(digits@.take(i + 1).drop_last() =~= digits@.take(i as int));
            if all_digits(digits@) { decimal_grows(digits@, i + 1); }
        }
        let next = n as u64 * 10 + digit as u64;
        if next > u32::MAX as u64 { return None; }
        n = next as u32;
        i += 1;
    }
    proof { assert(digits@.take(digits.len() as int) =~= digits@); }
    Some(n)
}

/// The ID these digits write, if they are the one way to write it.
fn user_id(digits: &[char]) -> (out: Option<i32>)
    ensures
        match out {
            Some(id) => all_digits(digits@) && digits@[0] != '0' && id == decimal(digits@),
            None => !all_digits(digits@) || digits@[0] == '0' || decimal(digits@) > i32::MAX,
        },
{
    if digits.is_empty() || digits[0] == '0' { return None; }
    let n = number(digits)?;
    if n <= i32::MAX as u32 { Some(n as i32) } else { None }
}

/// More digits never make a smaller number, so the loop may stop early.
proof fn decimal_grows(digits: Seq<char>, n: int)
    requires all_digits(digits), 0 <= n <= digits.len(),
    ensures 0 <= decimal(digits.take(n)) <= decimal(digits),
    decreases digits.len() - n,
{
    decimal_nonnegative(digits.take(n));
    if n < digits.len() {
        decimal_grows(digits, n + 1);
        assert(digits.take(n + 1).drop_last() =~= digits.take(n));
    } else {
        assert(digits.take(n) =~= digits);
    }
}

proof fn decimal_nonnegative(digits: Seq<char>)
    requires digits.len() > 0 ==> all_digits(digits),
    ensures decimal(digits) >= 0, digits.len() > 0 && digits[0] != '0' ==> decimal(digits) > 0,
    decreases digits.len(),
{
    if digits.len() > 0 { decimal_nonnegative(digits.drop_last()); }
}

/// Two different names never mean the same person.
proof fn a_user_id_has_one_name(a: Seq<char>, b: Seq<char>)
    requires all_digits(a), all_digits(b), a[0] != '0', b[0] != '0', decimal(a) == decimal(b),
    ensures a == b,
    decreases a.len(),
{
    let (x, y) = (a.drop_last(), b.drop_last());
    decimal_nonnegative(x);
    decimal_nonnegative(y);
    assert(decimal(x) == decimal(y) && a.last() as int == b.last() as int);
    if x.len() > 0 && y.len() > 0 { a_user_id_has_one_name(x, y); }
    assert(x =~= y);
    assert(a =~= x.push(a.last()));
    assert(b =~= y.push(b.last()));
}

} // verus!

/// The filename is the only link between a portrait and a person, so anything
/// ambiguous is rejected rather than guessed at. `00123.jpg` would otherwise
/// silently be the same person as `123.jpg`. Any extension is accepted:
/// whether the browser can decode the contents is found out when reading it.
pub fn portrait_user_id(filename: &str) -> Result<i32, String> {
    let (stem, _) = filename.rsplit_once('.').ok_or(NAME_RULE)?;
    let digits: Vec<char> = stem.chars().collect();
    user_id(&digits).ok_or_else(|| NAME_RULE.into())
}

/// Whether the file can go to Net2 exactly as it is; anything else is
/// converted. Only a JPG: Net2 stores a PNG but shows no picture for it.
/// `header` need only be the first few kilobytes; `size` is the whole file.
pub fn check_portrait(filename: &str, header: &[u8], size: usize) -> Result<(), String> {
    if size == 0 || size > MAX_IMAGE_BYTES {
        return Err("Images must be no larger than 3.5 MB.".into());
    }
    let lower = filename.to_ascii_lowercase();
    let jpeg = header.starts_with(&[0xFF, 0xD8, 0xFF]);
    if !(jpeg && (lower.ends_with(".jpg") || lower.ends_with(".jpeg"))) {
        return Err("The file is not the JPG its name says.".into());
    }
    match imagesize::blob_size(header) {
        Ok(size) if size.width as u64 * size.height as u64 > MAX_PIXELS => {
            Err("Images must be no larger than 40 megapixels.".into())
        }
        Ok(_) => Ok(()),
        Err(_) => Err("The image size could not be read.".into()),
    }
}

verus! {

/// `side` scaled by `MAX_EDGE / longest`, rounded, and never down to nothing.
fn scale(side: u32, longest: u32) -> (out: u32)
    requires side <= longest, longest > MAX_EDGE,
    ensures
        1 <= out <= MAX_EDGE,
        side == longest ==> out == MAX_EDGE,
        out <= side || side == 0,
        out == 1 || -longest <= 2 * (out * longest - side * MAX_EDGE) <= longest,
{
    let (s, l) = (side as u64, longest as u64);
    assert(s * 1200 + l / 2 <= 1201 * 0xFFFF_FFFF) by (nonlinear_arith)
        requires s <= 0xFFFF_FFFF, l <= 0xFFFF_FFFF;
    let n = s * MAX_EDGE as u64 + l / 2;
    let out = n / l;
    proof {
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(n as int, l as int);
        assert(out <= 1200) by (nonlinear_arith)
            requires n == l * out + n % l, 0 <= n % l, n <= l * 1200 + l / 2, l > 1200;
        assert(s == l ==> out == 1200) by (nonlinear_arith)
            requires n == l * out + n % l, 0 <= n % l < l, n == s * 1200 + l / 2, l > 1200;
        assert(s > 0 ==> out <= s) by (nonlinear_arith)
            requires n == l * out + n % l, 0 <= n % l, n == s * 1200 + l / 2, l > 1200;
        assert(-l <= 2 * (out * l - s * 1200) <= l) by (nonlinear_arith)
            requires n == l * out + n % l, 0 <= n % l < l, n == s * 1200 + l / 2, l > 1200;
    }
    if out == 0 { 1 } else { out as u32 }
}

/// The size to redraw a photo at: its own, or scaled down so the longest side
/// is `MAX_EDGE`. Never enlarged.
pub fn fit(width: u32, height: u32) -> (out: (u32, u32))
    ensures
        out.0 <= MAX_EDGE && out.1 <= MAX_EDGE,
        out.0 <= width || width == 0,
        out.1 <= height || height == 0,
        width <= MAX_EDGE && height <= MAX_EDGE ==> out == (width, height),
        width > MAX_EDGE || height > MAX_EDGE ==> out.0 == MAX_EDGE || out.1 == MAX_EDGE,
{
    let longest = if width > height { width } else { height };
    if longest <= MAX_EDGE {
        return (width, height);
    }
    (scale(width, longest), scale(height, longest))
}

/// True for every copy of an ID that appears more than once.
pub fn duplicate_flags(ids: &[Option<i32>]) -> (out: Vec<bool>)
    ensures
        out.len() == ids.len(),
        forall|i: int| 0 <= i < ids.len() ==> #[trigger] out@[i] == repeated(ids@, i, ids.len() as int),
{
    let mut out = Vec::new();
    let mut i = 0;
    while i < ids.len()
        invariant
            i <= ids.len(), out.len() == i,
            forall|k: int| 0 <= k < i ==> #[trigger] out@[k] == repeated(ids@, k, ids.len() as int),
        decreases ids.len() - i,
    {
        let mut found = false;
        if let Some(id) = ids[i] {
            let mut j = 0;
            while j < ids.len()
                invariant
                    i < ids.len(), j <= ids.len(), ids@[i as int] == Some(id),
                    found == repeated(ids@, i as int, j as int),
                decreases ids.len() - j,
            {
                let same = match ids[j] { Some(other) => other == id, None => false };
                if same && j != i { found = true; }
                j += 1;
            }
        }
        out.push(found);
        i += 1;
    }
    out
}

/// Whether one of the first `n` other entries holds the same ID as entry `i`.
pub open spec fn repeated(ids: Seq<Option<i32>>, i: int, n: int) -> bool {
    ids[i] is Some && exists|j: int| 0 <= j < n && j != i && #[trigger] ids[j] == ids[i]
}

} // verus!

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use googletest::prelude::{
        anything, assert_that, contains_substring, err, expect_that, gtest, not, starts_with,
    };
    use rstest::rstest;

    /// Smallest header `imagesize` can read: a 1x1 PNG.
    fn tiny_png() -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        bytes
    }

    /// A JPEG start and frame header, which is all `imagesize` reads.
    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8];
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&[1, 1, 0x11, 0]);
        bytes
    }

    fn tiny_jpeg() -> Vec<u8> {
        jpeg(1, 1)
    }

    #[rstest]
    #[case::bare_https(" https://Net2:8443/ ", Some("https://net2:8443"))]
    #[case::http("http://net2:8443", None)]
    #[case::path("https://net2:8443/api/v1", None)]
    #[case::credentials("https://user@net2", None)]
    #[case::no_host("https://", None)]
    #[case::no_scheme("net2:8443", None)]
    fn origins_are_bare_https(#[case] input: &str, #[case] expected: Option<&str>) {
        assert_eq!(parse_origin(input).ok().as_deref(), expected);
    }

    // expect_that! keeps going, so one run shows every message that is wrong.
    #[gtest]
    fn errors_keep_details_but_not_tokens() {
        let rejected = status_failure(
            400,
            None,
            false,
            r#"{"message":"invalid_client","access_token":"private"}"#,
        );
        expect_that!(rejected.message, contains_substring("invalid_client"));
        expect_that!(rejected.message, contains_substring("ClientID"));
        expect_that!(rejected.message, not(contains_substring("private")));
        assert!(!rejected.halt && !rejected.uncertain);
        let expired = status_failure(401, None, false, "");
        assert!(expired.halt && expired.expired);
        let operator = sign_in_failure(status_failure(401, None, false, r#"{"error":"nope"}"#));
        expect_that!(operator.message, starts_with(WRONG_OPERATOR));
        expect_that!(operator.message, contains_substring("nope"));
        assert_eq!(sign_in_failure(rejected.clone()), rejected);
        let mfa = status_failure(
            401,
            None,
            false,
            r#"{"error":"mfa_required","userChallengeToken":"C1","userChallengeTypes":["App","Email"]}"#,
        );
        assert_eq!(mfa.challenge, Some(("C1".into(), "Email".into())));
        assert_eq!(expired.challenge, None);
        let limited = status_failure(429, Some("60"), false, "<html>proxy</html>");
        expect_that!(limited.message, contains_substring("60 seconds"));
        expect_that!(limited.message, not(contains_substring("html")));
        assert!(status_failure(502, None, true, "").uncertain);
        assert!(!status_failure(502, None, false, "").uncertain);
    }

    #[rstest]
    #[case::app_only(
        r#"{"userChallengeToken":"C","userChallengeTypes":["App"]}"#,
        Some("App")
    )]
    #[case::pascal_case(
        r#"{"UserChallengeToken":"C","UserChallengeTypes":["email"]}"#,
        Some("Email")
    )]
    #[case::types_unreadable(
        r#"{"userChallengeToken":"C","userChallengeTypes":[1]}"#,
        Some("Email")
    )]
    #[case::no_mfa(r#"{"access_token":"T","userChallengeToken":""}"#, None)]
    #[case::not_json("<html>", None)]
    fn an_mfa_challenge_picks_how_the_code_comes(#[case] reply: &str, #[case] kind: Option<&str>) {
        let challenge = mfa_challenge(reply);
        assert_eq!(challenge.as_ref().map(|(_, kind)| kind.as_str()), kind);
        assert!(challenge.is_none_or(|(token, _)| token == "C"));
    }

    #[test]
    fn records_read_in_either_case() {
        let user = read_user(
            r#"{"id":7,"firstName":"Ada","middleName":" ","lastName":"Lovelace","hasImage":false}"#,
            7,
        )
        .unwrap();
        assert_eq!(user.name(), "Ada Lovelace");
        assert!(
            read_user(r#"{"Id":7,"FirstName":"Ada","HasImage":true}"#, 7)
                .unwrap()
                .has_image
        );
        assert_that!(
            read_user(r#"{"id":8,"hasImage":false}"#, 7),
            err(anything())
        );
        assert_that!(
            read_users(r#"[{"id":1,"hasImage":false},{"name":"?"}]"#),
            err(anything())
        );
        assert_eq!(read_users("[]"), Ok(vec![]));
        assert_eq!(
            read_named(r#"[{"id":2,"name":"year 8"},{"id":1,"name":"Year 7"}]"#),
            vec![(1, "Year 7".into()), (2, "year 8".into())]
        );
        assert_eq!(
            read_cards(
                r#"[{"tokenValue":"111","isLost":true},{"tokenValue":"222","isLost":false}]"#
            ),
            Ok(vec!["222".into()])
        );
    }

    #[test]
    fn only_a_real_past_expiry_date_counts_as_expired() {
        let expires = |json: &str| read_user(json, 1).unwrap().expires;
        let user = r#"{"id":1,"hasImage":false,"expiryDate":"#;
        assert_eq!(
            expires(&format!(r#"{user}"2026-10-01T23:59:00+01:00"}}"#)).as_deref(),
            Some("2026-10-01")
        );
        assert_eq!(
            read_user(
                r#"{"Id":1,"HasImage":false,"ExpiryDate":"2026-10-01T00:00:00"}"#,
                1
            )
            .unwrap()
            .expires
            .as_deref(),
            Some("2026-10-01")
        );
        assert_eq!(expires(r#"{"id":1,"hasImage":false}"#), None);
        let on = |date: &str| User {
            expires: Some(date.into()),
            ..read_user(r#"{"id":1,"hasImage":false}"#, 1).unwrap()
        };
        assert!(on("2026-10-01").expired("2026-10-02"));
        assert!(
            !on("2026-10-02").expired("2026-10-02"),
            "the last day still counts"
        );
        assert!(!on("2027-01-01").expired("2026-10-02"));
    }

    #[rstest]
    #[case::null("null")]
    #[case::sentinel("\"0001-01-01T00:00:00\"")]
    #[case::non_iso("\"01/10/2026\"")]
    #[case::incomplete("\"2026\"")]
    #[case::number("7")]
    fn an_unusable_expiry_date_does_not_expire_the_user(#[case] date: &str) {
        let user = read_user(
            &format!(r#"{{"id":1,"hasImage":false,"expiryDate":{date}}}"#),
            1,
        )
        .unwrap();
        assert_eq!(user.expires, None);
        assert!(!user.expired("2026-10-02"));
    }

    #[test]
    fn marking_old_cards_lost_spares_the_new_one_and_lost_ones() {
        let reply = r#"[
            {"id":4,"tokenType":"ProxCard","tokenValue":"111","isLost":false},
            {"Id":5,"TokenType":"Keyfob","TokenValue":"222","IsLost":false},
            {"id":6,"tokenType":"ProxCard","tokenValue":"333","isLost":true},
            {"id":7,"tokenType":"ProxCard","tokenValue":"999","isLost":false}
        ]"#;
        let lost = lost_tokens(reply, "999").unwrap();
        assert_eq!(
            lost,
            vec![
                (
                    4,
                    "111".into(),
                    serde_json::json!({"id":4,"tokenType":"ProxCard","tokenValue":"111","isLost":true})
                ),
                (
                    5,
                    "222".into(),
                    serde_json::json!({"id":5,"tokenType":"Keyfob","tokenValue":"222","isLost":true})
                ),
            ]
        );
        // A working card Tusk cannot name is not quietly left working.
        assert_that!(
            lost_tokens(r#"[{"tokenValue":"111","isLost":false}]"#, "999"),
            err(anything())
        );
        assert_eq!(lost_tokens("[]", "999"), Ok(vec![]));
        assert_that!(lost_tokens("{}", "999"), err(anything()));
    }

    #[test]
    fn last_access_reads_the_columns_net2_has() {
        assert_eq!(
            last_access_query(43),
            "SELECT [LastAccessTime] AS [lastaccesstime], [LastKnownLocation] AS [lastarea] \
             FROM [sdk].[UsersEx] WHERE [UserID] = 43"
        );
    }

    #[test]
    fn a_card_lookup_says_who_holds_it_and_whether_it_is_lost() {
        assert_eq!(
            owner_query(34935097),
            "SELECT [c].[LostCard] AS [lost], [c].[UserID] AS [userid], \
             [u].[FirstName] AS [firstname], [u].[MiddleName] AS [middlename], \
             [u].[Surname] AS [surname], [u].[DepartmentName] AS [department] \
             FROM [sdk].[Cards] AS [c] \
             LEFT JOIN [sdk].[UsersEx] AS [u] ON [u].[UserID] = [c].[UserID] \
             WHERE [c].[CardNumber] = 34935097 ORDER BY [c].[LostCard] ASC"
        );
        // Net2's own reply to this query, for card 54447157, on 2026-10-02.
        let reply = r#"[{"lost":false,"userid":2,"firstname":"Amara","middlename":"","surname":"Okafor","department":"Year 7"}]"#;
        assert_eq!(
            describe_owners(reply).as_deref(),
            Ok("Amara Okafor (user 2) · Year 7")
        );
        // The shape Net2 sent for sdk.Cards on 2026-10-02, with Tusk's aliases.
        let reply = r#"[
            {"lost":false,"userid":8,"firstname":"Jane","middlename":null,"surname":"Doe","department":"Year 7"},
            {"lost":true,"userid":9,"firstname":"Old","middlename":"","surname":"Leaver","department":null}
        ]"#;
        assert_eq!(
            describe_owners(reply).as_deref(),
            Ok("Jane Doe (user 8) · Year 7; Old Leaver (user 9) · marked lost")
        );
        // A card whose user row is missing still names the user ID.
        assert_eq!(
            describe_owners(r#"[{"lost":false,"userid":5,"firstname":null}]"#).as_deref(),
            Ok("(No name) (user 5)")
        );
        assert_eq!(describe_owners("[]").as_deref(), Ok("Not in Net2"));
        assert_that!(describe_owners(r#"[{"lost":false}]"#), err(anything()));
        assert_that!(describe_owners(r#"{"message":"no"}"#), err(anything()));
    }

    #[test]
    fn a_new_user_is_known_by_the_id_net2_gave_the_person_sent() {
        let reply = r#"{"Id":41,"FirstName":"Riya","LastName":"Patel","HasImage":false}"#;
        assert_eq!(created_id(reply, "Riya", "Patel"), Ok(41));
        assert_that!(created_id(reply, "Ada", "Patel"), err(anything()));
        assert_that!(
            created_id(
                r#"{"id":0,"firstName":"Riya","lastName":"Patel"}"#,
                "Riya",
                "Patel"
            ),
            err(anything())
        );
        assert_that!(created_id("", "Riya", "Patel"), err(anything()));
        let named = read_custom_fields(
            r#"[{"id":14,"name":"Admission no","maxLength":20},{"id":13,"name":"Notes","maxLength":0},{"id":2}]"#,
        );
        assert_eq!(
            named,
            [
                crate::people::Custom {
                    id: 14,
                    name: "Admission no".into(),
                    max: Some(20)
                },
                crate::people::Custom {
                    id: 13,
                    name: "Notes".into(),
                    max: None
                },
            ]
        );
        assert_eq!(read_custom_fields("nope").len(), 14);
        assert_eq!(read_custom_fields("[]")[13].name, "Personnel number");
    }

    #[rstest]
    #[case::granted(r#"{"access_token":"a","refresh_token":"r 1"}"#, Some("r 1"))]
    #[case::missing(r#"{"access_token":"a"}"#, None)]
    #[case::empty(r#"{"refresh_token":""}"#, None)]
    #[case::null(r#"{"refresh_token":null}"#, None)]
    #[case::invalid_json("nope", None)]
    fn a_refresh_token_is_kept_only_when_net2_grants_one(
        #[case] reply: &str,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(refresh_token(reply).as_deref(), expected);
    }

    #[rstest]
    #[case::jpg("12345.JPG", Some(12345))]
    #[case::jpeg("7.jpeg", Some(7))]
    #[case::webp("8.webp", Some(8))]
    #[case::leading_zeros("00123.jpg", None)]
    #[case::zero("0.jpg", None)]
    #[case::overflow("2147483648.jpg", None)]
    #[case::name("person.jpg", None)]
    #[case::no_extension("12345", None)]
    #[case::space("12 345.jpg", None)]
    #[case::negative("-1.jpg", None)]
    fn portraits_need_an_unambiguous_id(#[case] name: &str, #[case] expected: Option<i32>) {
        assert_eq!(portrait_user_id(name).ok(), expected);
    }

    #[test]
    fn portraits_need_honest_contents() {
        let jpeg = tiny_jpeg();
        assert_eq!(check_portrait("1.jpg", &jpeg, jpeg.len()), Ok(()));
        assert_eq!(check_portrait("1.JPEG", &jpeg, jpeg.len()), Ok(()));
        // Net2 takes a PNG but shows nothing, so a PNG is always converted.
        let png = tiny_png();
        assert!(check_portrait("1.png", &png, png.len()).is_err());
        assert!(check_portrait("1.jpg", &png, png.len()).is_err());
        assert!(check_portrait("1.png", &jpeg, jpeg.len()).is_err());
        assert!(check_portrait("1.jpg", &jpeg, 0).is_err());
        assert!(check_portrait("1.jpg", &jpeg, MAX_IMAGE_BYTES + 1).is_err());
        assert_eq!(
            duplicate_flags(&[Some(1), Some(2), Some(1), None, None]),
            [true, false, true, false, false]
        );
    }

    #[rstest]
    #[case::already_fits(1024, 1024, (1024, 1024))]
    #[case::landscape(4000, 3000, (1200, 900))]
    #[case::portrait(3000, 4001, (900, 1200))]
    #[case::thin(20000, 5, (1200, 1))]
    fn photos_fit_net2_without_enlargement(
        #[case] width: u32,
        #[case] height: u32,
        #[case] expected: (u32, u32),
    ) {
        assert_eq!(fit(width, height), expected);
    }

    #[test]
    fn the_size_limits_are_net2s_to_the_byte_and_pixel() {
        let small = tiny_jpeg();
        assert_eq!(check_portrait("1.jpg", &small, 3_670_016), Ok(()));
        assert!(check_portrait("1.jpg", &small, 3_670_017).is_err());
        // 40 megapixels exactly is allowed; one row more is not
        let forty = jpeg(8000, 5000);
        assert_eq!(check_portrait("1.jpg", &forty, forty.len()), Ok(()));
        let over = jpeg(8000, 5001);
        assert!(check_portrait("1.jpg", &over, over.len()).is_err());
        // a JPEG start with no readable frame header
        assert!(check_portrait("1.jpg", &[0xFF, 0xD8, 0xFF], 3).is_err());
    }

    #[rstest]
    #[case::bad_request(400, "refused", false)]
    #[case::forbidden(403, "permission", true)]
    #[case::not_found(404, "Not found", false)]
    #[case::too_large(413, "larger", false)]
    #[case::rate_limited(429, "Wait a minute", true)]
    #[case::server_error(500, "HTTP 500", false)]
    fn each_refusal_says_what_net2_meant(
        #[case] status: u16,
        #[case] words: &str,
        #[case] halt: bool,
    ) {
        let problem = status_failure(status, None, false, "");
        assert!(problem.message.contains(words), "{}", problem.message);
        assert_eq!(problem.halt, halt);
        assert!(!problem.expired);
    }

    #[test]
    fn answered_writes_are_certain_and_error_details_are_bounded() {
        // A 4xx on a write was answered, so it did not half-happen.
        assert!(!status_failure(404, None, true, "").uncertain);
        let long = format!(r#"{{"message":"{}"}}"#, "x".repeat(2000));
        assert_eq!(
            status_failure(400, None, false, &long)
                .message
                .chars()
                .count(),
            600
        );
    }

    #[rstest]
    #[case::usable(
        r#"{"access_token":"abc.DEF-123_=","expires_in":3600}"#,
        Some("abc.DEF-123_=")
    )]
    #[case::empty(r#"{"access_token":""}"#, None)]
    #[case::space(r#"{"access_token":"two words"}"#, None)]
    #[case::newline(r#"{"access_token":"line\nbreak"}"#, None)]
    #[case::non_ascii(r#"{"access_token":"café"}"#, None)]
    #[case::number(r#"{"access_token":42}"#, None)]
    #[case::missing(r#"{"token":"abc"}"#, None)]
    #[case::html("<html>sign in</html>", None)]
    fn only_a_usable_access_token_signs_in(#[case] reply: &str, #[case] expected: Option<&str>) {
        assert_eq!(access_token(reply).as_deref(), expected);
    }

    #[test]
    fn a_middle_name_is_part_of_the_name_and_no_name_is_said_so() {
        let user = |first: &str, middle: &str, last: &str| User {
            id: 1,
            first: first.into(),
            middle: middle.into(),
            last: last.into(),
            has_image: false,
            expires: None,
        };
        assert_eq!(user("Ada", "King", "Lovelace").name(), "Ada King Lovelace");
        assert_eq!(user("", "", "Lovelace").name(), "Lovelace");
        assert_eq!(user("", "", "").name(), "(No name)");
        assert_eq!(read_named("not json"), vec![]);
        assert_that!(read_cards("{}"), err(anything()));
    }

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn a_fitted_photo_is_never_enlarged_or_distorted(width in 1u32..100_000, height in 1u32..100_000) {
            let (w, h) = fit(width, height);
            prop_assert!(w >= 1 && h >= 1 && w <= width && h <= height);
            let longest = width.max(height);
            prop_assert_eq!(w.max(h), longest.min(MAX_EDGE));
            // each side is its share of MAX_EDGE, rounded, or 1 at the least
            let scale = f64::from(w.max(h)) / f64::from(longest);
            prop_assert!((f64::from(w) - f64::from(width) * scale).abs() <= 1.0);
            prop_assert!((f64::from(h) - f64::from(height) * scale).abs() <= 1.0);
        }

        #[test]
        fn any_positive_id_names_its_own_file(id in 1..=i32::MAX, ext in "(jpg|JPG|jpeg|png|webp)") {
            prop_assert_eq!(portrait_user_id(&format!("{id}.{ext}")), Ok(id));
            let padded = format!("0{id}.{ext}");
            prop_assert!(portrait_user_id(&padded).is_err());
        }

        /// Whatever is typed, the result is a bare https origin, and cleaning
        /// it again changes nothing.
        #[test]
        fn an_accepted_origin_is_already_clean(typed in r"\s?(https?://)?[A-Za-z0-9.:@/?#\-]{0,20}\s?") {
            if let Ok(origin) = parse_origin(&typed) {
                let host = origin.strip_prefix("https://").unwrap();
                prop_assert!(!host.is_empty() && !host.contains(['/', '@', '?', '#']));
                prop_assert_eq!(host, host.to_ascii_lowercase());
                prop_assert_eq!(parse_origin(&origin), Ok(origin.clone()));
            }
        }

        #[test]
        fn a_refusal_never_repeats_the_access_token(
            status in 400u16..600,
            token in "[A-Z0-9]{12,40}",
            detail in "[a-z ]{0,20}",
        ) {
            let body = format!(r#"{{"access_token":"{token}","refresh_token":"{token}","error":"{detail}"}}"#);
            let problem = status_failure(status, None, true, &body);
            prop_assert!(!problem.message.contains(&token));
        }

        /// Replies come from a server Tusk does not control.
        #[test]
        fn no_reply_or_file_header_makes_it_panic(text in ".{0,200}", bytes in prop::collection::vec(any::<u8>(), 0..200)) {
            let _ = (read_user(&text, 1), read_users(&text), read_cards(&text), read_named(&text));
            let _ = (lost_tokens(&text, &text), refresh_token(&text), describe_owners(&text));
            let _ = (read_custom_fields(&text), created_id(&text, &text, &text));
            let _ = (access_token(&text), status_failure(500, Some(&text), true, &text));
            let _ = check_portrait("1.jpg", &bytes, bytes.len());
            let mut jpeg = vec![0xFF, 0xD8, 0xFF];
            jpeg.extend(&bytes);
            let _ = check_portrait("1.jpg", &jpeg, jpeg.len());
        }
    }
}
