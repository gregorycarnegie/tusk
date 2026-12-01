//! Net2's stock Card Designer toolbox bindings, from the installed Net2.sql.
#[derive(Clone, Copy)]
pub enum Source {
    Initials,
    FullName,
    First,
    Last,
    LastFirst,
    MiddleInitial,
    Profile(&'static str),
    Date(&'static str),
    Flag(&'static str, &'static str, &'static str),
    Custom(i64),
    AccessLevel,
    Department,
}

use Source::*;

pub struct CardField {
    pub key: &'static str,
    pub label: &'static str,
    pub binding: &'static str,
    pub format: &'static str,
    pub label_id: &'static str,
    pub source: Source,
    pub sample: &'static str,
}

const NAME: &str = "FirstInitial, SecondInitial, FirstName, MiddleName, Surname";

impl CardField {
    const fn new(
        key: &'static str,
        label: &'static str,
        binding: &'static str,
        format: &'static str,
        label_id: &'static str,
        source: Source,
        sample: &'static str,
    ) -> Self {
        Self {
            key,
            label,
            binding,
            format,
            label_id,
            source,
            sample,
        }
    }

    const fn custom(
        key: &'static str,
        label: &'static str,
        binding: &'static str,
        label_id: &'static str,
        id: i64,
        sample: &'static str,
    ) -> Self {
        Self::new(key, label, binding, "", label_id, Custom(id), sample)
    }
}

pub const CONTENT: &[CardField] = &[
    CardField::new("full", "Full name", NAME, "300012", "1307", FullName, ""),
    CardField::new("first", "First name", NAME, "300013", "1307", First, ""),
    CardField::new("last", "Surname", NAME, "300014", "1307", Last, ""),
    CardField::new(
        "initials",
        "Initials and surname",
        NAME,
        "300011",
        "1307",
        Initials,
        "",
    ),
    CardField::new(
        "last-first",
        "Surname, first name",
        NAME,
        "300015",
        "1307",
        LastFirst,
        "",
    ),
    CardField::new(
        "middle-initial",
        "Name with middle initial",
        NAME,
        "300016",
        "1307",
        MiddleInitial,
        "",
    ),
    CardField::new(
        "valid-from",
        "Valid from",
        "ActivateDate",
        "300008",
        "2953",
        Date("activateDate"),
        "01/09/2026",
    ),
    CardField::new(
        "expires-end",
        "Expires end",
        "ExpiryDate",
        "300008",
        "2954",
        Date("expiryDate"),
        "31/08/2027",
    ),
    CardField::new(
        "access-level",
        "Access level",
        "AccessLevelName",
        "",
        "4256",
        AccessLevel,
        "Staff",
    ),
    CardField::new(
        "department",
        "Department",
        "DepartmentName",
        "",
        "2950",
        Department,
        "Science",
    ),
    CardField::new(
        "telephone",
        "Telephone",
        "Telephone",
        "",
        "2951",
        Profile("telephone"),
        "020 7946 0123",
    ),
    CardField::new(
        "extension",
        "Extension",
        "Extension",
        "",
        "2958",
        Profile("extension"),
        "204",
    ),
    CardField::new(
        "fax",
        "Fax",
        "Fax",
        "",
        "2957",
        Profile("fax"),
        "020 7946 0124",
    ),
    CardField::new(
        "alarm",
        "Alarm user",
        "AlarmUser",
        "300018",
        "300003",
        Flag("isAlarmUser", "Alarm User", "Not Alarm User"),
        "Alarm User",
    ),
    CardField::new(
        "anti-passback",
        "Anti-passback user",
        "AntiPassbackUser",
        "300017",
        "300002",
        Flag(
            "isAntiPassbackUser",
            "Anti-passback User",
            "Not Anti-passback User",
        ),
        "Anti-passback User",
    ),
];

pub const USER_FIELDS: &[CardField] = &[
    CardField::custom(
        "address-1",
        "Address 1",
        "Field1_100",
        "2961",
        1,
        "10 Example Road",
    ),
    CardField::custom("address-2", "Address 2", "Field2_100", "2962", 2, "Flat 2"),
    CardField::custom("town", "Town", "Field3_50", "2963", 3, "London"),
    CardField::custom("county", "County", "Field4_50", "2964", 4, "Greater London"),
    CardField::custom("postcode", "Post code", "Field5_50", "2965", 5, "SW1A 1AA"),
    CardField::custom(
        "home-telephone",
        "Home telephone",
        "Field6_50",
        "2966",
        6,
        "020 7946 0125",
    ),
    CardField::custom(
        "home-fax",
        "Home fax",
        "Field7_50",
        "2967",
        7,
        "020 7946 0126",
    ),
    CardField::custom("mobile", "Mobile", "Field8_50", "2968", 8, "07700 900123"),
    CardField::custom(
        "email",
        "Email",
        "Field9_50",
        "2969",
        9,
        "avery@example.com",
    ),
    CardField::custom("position", "Position", "Field10_50", "2970", 10, "Teacher"),
    CardField::custom(
        "start-date",
        "Start date",
        "Field11_50",
        "2971",
        11,
        "01/09/2026",
    ),
    CardField::custom(
        "car-registration",
        "Car registration",
        "Field12_50",
        "2972",
        12,
        "AB12 CDE",
    ),
    CardField::custom(
        "personnel",
        "Personnel number",
        "Field14_50",
        "2974",
        14,
        "12345",
    ),
];

pub fn all() -> impl Iterator<Item = &'static CardField> {
    CONTENT.iter().chain(USER_FIELDS)
}

impl CardField {
    pub fn name_value(&self, first: &str, middle: &str, last: &str) -> Option<String> {
        let initial = |name: &str| {
            name.chars()
                .next()
                .map(|c| format!("{c}."))
                .unwrap_or_default()
        };
        let join = |parts: &[&str]| {
            parts
                .iter()
                .copied()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        };
        Some(match self.source {
            Initials => format!("{}{}{last}", initial(first), initial(middle)),
            FullName => join(&[first, last]),
            First => first.into(),
            Last => last.into(),
            LastFirst if !first.is_empty() && !last.is_empty() => format!("{last}, {first}"),
            LastFirst => join(&[last, first]),
            MiddleInitial => join(&[first, &initial(middle), last]),
            _ => return None,
        })
    }
}
