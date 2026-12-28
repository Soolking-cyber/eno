//! `src/lib/visa/schema.ts`; unit `shared:lib/visa#5`, note `shared-lib_visa-5.md`.
//!
//! The applicant's payload as zod 4.6.7 reads it. The order of the fields is the order of the JSON that is encrypted and
//! hashed: never reorder. The issues are on the wire, so their keys and texts are zod's.

use std::sync::LazyLock;

use js_compat::{date, text, value::to_number};
use serde::{Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value};

use crate::visa_checkpoints::DEFAULT_EVISA_ENTRY_GATE;

pub const VISA_PAYLOAD_VERSION: &str = "2026-07-16";
pub const VISA_DECLARATION_VERSION: &str = "evisa-applicant-declaration-2026-07-24";
pub const VISA_AUTHORIZATION_VERSION: &str = "eno-hosted-prefill-authorization-2026-07-24";
pub const MAX_EVISA_VALIDITY_DAYS: i64 = 90;

/// `visaStatuses`.
pub const VISA_STATUSES: [&str; 12] = [
    "draft",
    "ready_for_review",
    "under_review",
    "needs_changes",
    "applicant_approval",
    "ready_to_submit",
    "submitted",
    "payment_required",
    "processing",
    "approved",
    "rejected",
    "cancelled",
];

const DAY_MS: f64 = 86_400_000.0;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;
const SHORT: usize = 160;
const LONG: usize = 1200;
const DATE_PATTERN: &str = r"/^$|^\d{4}-\d{2}-\d{2}$/";
const SAFE_NOTE: &str = "Integers must be within the safe integer range.";
/// zod 4.6.7 `core/regexes.js`, `email`.
const EMAIL_PATTERN: &str = r"^(?:[A-Za-z0-9_'+\-]+\.)*[A-Za-z0-9_'+\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\-]*\.)+[A-Za-z]{2,}$";

static EMAIL: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regress::Regex::new(EMAIL_PATTERN).ok());

/// What `visaDateDefaultsForStart` returns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DateDefaults {
    pub visa_valid_from: String,
    pub visa_valid_to: String,
    pub intended_entry_date: String,
    pub stay_length_days: i64,
}

macro_rules! payload {
    ($($field:ident: $type:ty = $key:literal,)*) => {
        /// Serialises in the order of `visaPayloadSchema`; write it with `js_compat::json::stringify`.
        #[derive(Clone, PartialEq, Serialize)]
        #[cfg_attr(test, derive(serde::Deserialize))]
        pub struct VisaPayload {
            $(#[serde(rename = $key)] pub $field: $type,)*
        }

        impl VisaPayload {
            /// `Object.keys(visaPayloadSchema.shape)`.
            pub const FIELDS: &'static [&'static str] = &[$($key),*];
        }
    };
}

payload! {
    schema_version: String = "schemaVersion",
    ai_document_processing_consent: bool = "aiDocumentProcessingConsent",
    surname: String = "surname",
    given_names: String = "givenNames",
    date_of_birth: String = "dateOfBirth",
    sex: String = "sex",
    nationality: String = "nationality",
    identity_number: String = "identityNumber",
    email: String = "email",
    religion: String = "religion",
    place_of_birth: String = "placeOfBirth",
    used_other_passports_for_vietnam: String = "usedOtherPassportsForVietnam",
    used_other_passport_details: String = "usedOtherPassportDetails",
    has_other_nationalities: String = "hasOtherNationalities",
    other_nationalities: String = "otherNationalities",
    has_vietnam_law_violation: String = "hasVietnamLawViolation",
    vietnam_law_violation_details: String = "vietnamLawViolationDetails",
    passport_number: String = "passportNumber",
    passport_type: String = "passportType",
    passport_issuing_authority: String = "passportIssuingAuthority",
    passport_issue_date: String = "passportIssueDate",
    passport_expiry_date: String = "passportExpiryDate",
    has_other_passports: String = "hasOtherPassports",
    other_passport_details: String = "otherPassportDetails",
    entry_type: String = "entryType",
    visa_valid_from: String = "visaValidFrom",
    visa_valid_to: String = "visaValidTo",
    permanent_address: String = "permanentAddress",
    phone: String = "phone",
    emergency_name: String = "emergencyName",
    emergency_relationship: String = "emergencyRelationship",
    emergency_address: String = "emergencyAddress",
    emergency_phone: String = "emergencyPhone",
    occupation: String = "occupation",
    employer_name: String = "employerName",
    employer_address: String = "employerAddress",
    employer_phone: String = "employerPhone",
    purpose_of_entry: String = "purposeOfEntry",
    intended_entry_date: String = "intendedEntryDate",
    stay_length_days: i64 = "stayLengthDays",
    currently_outside_vietnam: String = "currentlyOutsideVietnam",
    temporary_address: String = "temporaryAddress",
    temporary_province: String = "temporaryProvince",
    temporary_ward: String = "temporaryWard",
    entry_gate: String = "entryGate",
    exit_gate: String = "exitGate",
    local_contact_name: String = "localContactName",
    local_contact_address: String = "localContactAddress",
    local_contact_phone: String = "localContactPhone",
    visited_vietnam_last_year: String = "visitedVietnamLastYear",
    previous_visit_details: String = "previousVisitDetails",
    has_relatives_in_vietnam: String = "hasRelativesInVietnam",
    relatives_in_vietnam_details: String = "relativesInVietnamDetails",
    estimated_expenses: f64 = "estimatedExpenses",
    expenses_currency: String = "expensesCurrency",
    expenses_payer: String = "expensesPayer",
    payment_method: String = "paymentMethod",
    payer_name: String = "payerName",
    payer_address: String = "payerAddress",
    payer_phone: String = "payerPhone",
    payer_details: String = "payerDetails",
    has_travel_insurance: String = "hasTravelInsurance",
    insurance_details: String = "insuranceDetails",
    has_children_on_passport: String = "hasChildrenOnPassport",
    children_on_passport_details: String = "childrenOnPassportDetails",
    applicant_notes: String = "applicantNotes",
    admin_message: String = "adminMessage",
    government_registration_code: String = "governmentRegistrationCode",
    government_application_status: String = "governmentApplicationStatus",
}

/// The applicant's passport and addresses: prints no value.
impl std::fmt::Debug for VisaPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VisaPayload")
    }
}

/// One zod issue. It serialises with zod's keys in zod's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZodIssue {
    /// Empty for the payload itself. A route that wraps the schema puts `payload` in front.
    pub path: Vec<String>,
    kind: IssueKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum IssueKind {
    Type {
        expected: &'static str,
        received: &'static str,
    },
    TooLong {
        origin: &'static str,
        maximum: usize,
    },
    Date,
    Enum(&'static [&'static str]),
    Literal,
    NotWhole,
    BelowSafe,
    AboveSafe,
    Negative,
    Above(i64),
}

impl ZodIssue {
    #[must_use]
    pub fn message(&self) -> String {
        match &self.kind {
            IssueKind::Type { expected, received } => {
                format!("Invalid input: expected {expected}, received {received}")
            }
            IssueKind::TooLong { origin, maximum } => match *origin {
                "string" => {
                    format!("Too big: expected string to have <={maximum} characters")
                }
                "array" => format!("Too big: expected array to have <={maximum} items"),
                other => format!("Too big: expected {other} to be <={maximum}"),
            },
            IssueKind::Date => format!("Invalid string: must match pattern {DATE_PATTERN}"),
            IssueKind::Enum(values) => {
                let quoted: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
                format!("Invalid option: expected one of {}", quoted.join("|"))
            }
            IssueKind::Literal => {
                format!("Invalid input: expected \"{VISA_PAYLOAD_VERSION}\"")
            }
            IssueKind::NotWhole => "Invalid input: expected int, received number".to_owned(),
            IssueKind::BelowSafe => {
                format!("Too small: expected int to be >=-{MAX_SAFE_INTEGER}")
            }
            IssueKind::AboveSafe => format!("Too big: expected int to be <={MAX_SAFE_INTEGER}"),
            IssueKind::Negative => "Too small: expected number to be >=0".to_owned(),
            IssueKind::Above(maximum) => {
                format!("Too big: expected number to be <={maximum}")
            }
        }
    }
}

impl Serialize for ZodIssue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(None)?;
        let path = &self.path;
        match &self.kind {
            IssueKind::Type { expected, .. } => {
                map.serialize_entry("expected", expected)?;
                map.serialize_entry("code", "invalid_type")?;
            }
            IssueKind::TooLong { origin, maximum } => {
                map.serialize_entry("origin", origin)?;
                map.serialize_entry("code", "too_big")?;
                map.serialize_entry("maximum", maximum)?;
                map.serialize_entry("inclusive", &true)?;
            }
            IssueKind::Date => {
                map.serialize_entry("origin", "string")?;
                map.serialize_entry("code", "invalid_format")?;
                map.serialize_entry("format", "regex")?;
                map.serialize_entry("pattern", DATE_PATTERN)?;
            }
            IssueKind::Enum(values) => {
                map.serialize_entry("code", "invalid_value")?;
                map.serialize_entry("values", values)?;
            }
            IssueKind::Literal => {
                map.serialize_entry("code", "invalid_value")?;
                map.serialize_entry("values", &[VISA_PAYLOAD_VERSION])?;
            }
            IssueKind::NotWhole => {
                map.serialize_entry("expected", "int")?;
                map.serialize_entry("format", "safeint")?;
                map.serialize_entry("code", "invalid_type")?;
            }
            IssueKind::BelowSafe => {
                map.serialize_entry("code", "too_small")?;
                map.serialize_entry("minimum", &-MAX_SAFE_INTEGER)?;
                map.serialize_entry("note", SAFE_NOTE)?;
                map.serialize_entry("origin", "int")?;
                map.serialize_entry("inclusive", &true)?;
            }
            IssueKind::AboveSafe => {
                map.serialize_entry("code", "too_big")?;
                map.serialize_entry("maximum", &MAX_SAFE_INTEGER)?;
                map.serialize_entry("note", SAFE_NOTE)?;
                map.serialize_entry("origin", "int")?;
                map.serialize_entry("inclusive", &true)?;
            }
            IssueKind::Negative => {
                map.serialize_entry("origin", "number")?;
                map.serialize_entry("code", "too_small")?;
                map.serialize_entry("minimum", &0)?;
                map.serialize_entry("inclusive", &true)?;
            }
            IssueKind::Above(maximum) => {
                map.serialize_entry("origin", "number")?;
                map.serialize_entry("code", "too_big")?;
                map.serialize_entry("maximum", maximum)?;
                map.serialize_entry("inclusive", &true)?;
            }
        }
        map.serialize_entry("path", path)?;
        map.serialize_entry("message", &self.message())?;
        map.end()
    }
}

/// zod's name for the type of what arrived.
fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

/// Reads one object field by field and keeps every issue. A field with an issue gets a stand-in value that is never returned.
struct Reader<'a> {
    input: &'a Map<String, Value>,
    issues: Vec<ZodIssue>,
}

impl<'a> Reader<'a> {
    fn issue(&mut self, key: &str, kind: IssueKind) {
        self.issues.push(ZodIssue {
            path: vec![key.to_owned()],
            kind,
        });
    }

    fn wrong_type(&mut self, key: &str, expected: &'static str, value: &Value) {
        self.issue(
            key,
            IssueKind::Type {
                expected,
                received: received(Some(value)),
            },
        );
    }

    /// `z.string().trim()`, with `.max(n)` when `maximum` is given. `None` when the key is absent or an issue was added.
    fn text(&mut self, key: &str, maximum: Option<usize>) -> Option<&'a str> {
        let value = self.input.get(key)?;
        let Value::String(raw) = value else {
            self.wrong_type(key, "string", value);
            // zod still runs the length check on anything that has a `length`.
            if let Some(maximum) = maximum {
                self.length_of_other(key, value, maximum);
            }
            return None;
        };
        let trimmed = text::trim(raw);
        if let Some(maximum) = maximum
            && trimmed.chars().count() > maximum
        {
            self.issue(
                key,
                IssueKind::TooLong {
                    origin: "string",
                    maximum,
                },
            );
            return None;
        }
        Some(trimmed)
    }

    fn length_of_other(&mut self, key: &str, value: &Value, maximum: usize) {
        let limit = maximum as f64;
        let (origin, fits) = match value {
            Value::Array(items) => ("array", items.len() <= maximum),
            Value::Object(map) => match map.get("length") {
                Some(length) => ("unknown", to_number(Some(length)) <= limit),
                None => return,
            },
            _ => return,
        };
        if !fits {
            self.issue(key, IssueKind::TooLong { origin, maximum });
        }
    }

    /// A text field with a length limit and a default.
    fn string(&mut self, key: &str, maximum: usize, default: &str) -> String {
        self.text(key, Some(maximum)).unwrap_or(default).to_owned()
    }

    fn short(&mut self, key: &str) -> String {
        self.string(key, SHORT, "")
    }

    fn long(&mut self, key: &str) -> String {
        self.string(key, LONG, "")
    }

    fn date(&mut self, key: &str) -> String {
        let Some(value) = self.text(key, None) else {
            return String::new();
        };
        if !value.is_empty() && !is_date_shape(value) {
            self.issue(key, IssueKind::Date);
        }
        value.to_owned()
    }

    fn one_of(&mut self, key: &str, values: &'static [&'static str], default: &str) -> String {
        match self.input.get(key) {
            None => default.to_owned(),
            Some(Value::String(s)) if values.contains(&s.as_str()) => s.clone(),
            Some(_) => {
                self.issue(key, IssueKind::Enum(values));
                default.to_owned()
            }
        }
    }

    /// `commonNo`: only `yes` stays yes.
    fn common_no(&mut self, key: &str) -> String {
        let answer = self.one_of(key, &["", "yes", "no"], "no");
        if answer == "yes" {
            answer
        } else {
            "no".to_owned()
        }
    }

    fn boolean(&mut self, key: &str) -> bool {
        match self.input.get(key) {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(other) => {
                self.wrong_type(key, "boolean", other);
                false
            }
        }
    }

    fn number(&mut self, key: &str) -> Option<f64> {
        let value = self.input.get(key)?;
        let number = value.as_f64();
        if number.is_none() {
            self.wrong_type(key, "number", value);
        }
        number
    }

    /// `z.number().int().min(0).max(90)`.
    fn stay_length(&mut self, key: &str) -> i64 {
        let Some(n) = self.number(key) else {
            return MAX_EVISA_VALIDITY_DAYS;
        };
        if n.fract() != 0.0 {
            self.issue(key, IssueKind::NotWhole);
            return 0;
        }
        if n > MAX_SAFE_INTEGER as f64 {
            self.issue(key, IssueKind::AboveSafe);
        } else if n < -(MAX_SAFE_INTEGER as f64) {
            self.issue(key, IssueKind::BelowSafe);
        }
        if n < 0.0 {
            self.issue(key, IssueKind::Negative);
        }
        if n > MAX_EVISA_VALIDITY_DAYS as f64 {
            self.issue(key, IssueKind::Above(MAX_EVISA_VALIDITY_DAYS));
        }
        n as i64
    }

    /// `z.number().min(0).max(1_000_000_000)`.
    fn expenses(&mut self, key: &str) -> f64 {
        const MAXIMUM: i64 = 1_000_000_000;
        let Some(n) = self.number(key) else {
            return 1000.0;
        };
        if n < 0.0 {
            self.issue(key, IssueKind::Negative);
        }
        if n > MAXIMUM as f64 {
            self.issue(key, IssueKind::Above(MAXIMUM));
        }
        n
    }
}

/// `^\d{4}-\d{2}-\d{2}$`, ASCII digits.
fn is_date_shape(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

impl VisaPayload {
    /// `visaPayloadSchema.safeParse(v)`. Unknown keys are dropped; a default applies only to an absent key.
    ///
    /// # Errors
    /// Every issue, in the order of the fields.
    pub fn parse(v: &Value) -> Result<Self, Vec<ZodIssue>> {
        Self::parse_optional(Some(v))
    }

    /// As [`Self::parse`], where `None` is JavaScript's `undefined`: a body without its `payload`.
    ///
    /// # Errors
    /// As [`Self::parse`].
    pub fn parse_optional(v: Option<&Value>) -> Result<Self, Vec<ZodIssue>> {
        let Some(Value::Object(input)) = v else {
            return Err(vec![ZodIssue {
                path: Vec::new(),
                kind: IssueKind::Type {
                    expected: "object",
                    received: received(v),
                },
            }]);
        };
        let mut r = Reader {
            input,
            issues: Vec::new(),
        };
        // The fields are read in the order written here, which is the order of the issues.
        let payload = Self {
            schema_version: {
                if input
                    .get("schemaVersion")
                    .is_some_and(|v| v.as_str() != Some(VISA_PAYLOAD_VERSION))
                {
                    r.issue("schemaVersion", IssueKind::Literal);
                }
                VISA_PAYLOAD_VERSION.to_owned()
            },
            ai_document_processing_consent: r.boolean("aiDocumentProcessingConsent"),
            surname: r.short("surname"),
            given_names: r.short("givenNames"),
            date_of_birth: r.date("dateOfBirth"),
            sex: r.one_of("sex", &["", "male", "female"], ""),
            nationality: r.short("nationality"),
            identity_number: r.short("identityNumber"),
            email: r.string("email", 254, ""),
            religion: match r.text("religion", Some(SHORT)) {
                Some(s) if !s.is_empty() => s.to_owned(),
                _ => "None".to_owned(),
            },
            place_of_birth: r.short("placeOfBirth"),
            used_other_passports_for_vietnam: r.common_no("usedOtherPassportsForVietnam"),
            used_other_passport_details: r.long("usedOtherPassportDetails"),
            has_other_nationalities: r.common_no("hasOtherNationalities"),
            other_nationalities: r.short("otherNationalities"),
            has_vietnam_law_violation: r.common_no("hasVietnamLawViolation"),
            vietnam_law_violation_details: r.long("vietnamLawViolationDetails"),
            passport_number: r.short("passportNumber"),
            passport_type: r.one_of(
                "passportType",
                &["ordinary", "official", "diplomatic", "other"],
                "ordinary",
            ),
            passport_issuing_authority: r.short("passportIssuingAuthority"),
            passport_issue_date: r.date("passportIssueDate"),
            passport_expiry_date: r.date("passportExpiryDate"),
            has_other_passports: r.common_no("hasOtherPassports"),
            other_passport_details: r.long("otherPassportDetails"),
            entry_type: r.one_of("entryType", &["single", "multiple"], "single"),
            visa_valid_from: r.date("visaValidFrom"),
            visa_valid_to: r.date("visaValidTo"),
            permanent_address: r.long("permanentAddress"),
            phone: r.short("phone"),
            emergency_name: r.short("emergencyName"),
            emergency_relationship: r.short("emergencyRelationship"),
            emergency_address: r.long("emergencyAddress"),
            emergency_phone: r.short("emergencyPhone"),
            occupation: r.short("occupation"),
            employer_name: r.short("employerName"),
            employer_address: r.long("employerAddress"),
            employer_phone: r.short("employerPhone"),
            purpose_of_entry: r.string("purposeOfEntry", SHORT, "Tourism"),
            intended_entry_date: r.date("intendedEntryDate"),
            stay_length_days: r.stay_length("stayLengthDays"),
            currently_outside_vietnam: {
                let answer = r.one_of("currentlyOutsideVietnam", &["", "yes", "no"], "yes");
                if answer == "no" {
                    answer
                } else {
                    "yes".to_owned()
                }
            },
            temporary_address: r.long("temporaryAddress"),
            temporary_province: r.short("temporaryProvince"),
            temporary_ward: r.short("temporaryWard"),
            entry_gate: r.string("entryGate", SHORT, DEFAULT_EVISA_ENTRY_GATE),
            exit_gate: r.string("exitGate", SHORT, DEFAULT_EVISA_ENTRY_GATE),
            local_contact_name: r.short("localContactName"),
            local_contact_address: r.long("localContactAddress"),
            local_contact_phone: r.short("localContactPhone"),
            visited_vietnam_last_year: r.common_no("visitedVietnamLastYear"),
            previous_visit_details: r.long("previousVisitDetails"),
            has_relatives_in_vietnam: r.common_no("hasRelativesInVietnam"),
            relatives_in_vietnam_details: r.long("relativesInVietnamDetails"),
            estimated_expenses: r.expenses("estimatedExpenses"),
            expenses_currency: r.string("expensesCurrency", 3, "USD"),
            expenses_payer: r.one_of("expensesPayer", &["self", "organization", "other"], "self"),
            payment_method: r.one_of(
                "paymentMethod",
                &["cash", "credit_card", "travellers_cheques"],
                "credit_card",
            ),
            payer_name: r.short("payerName"),
            payer_address: r.long("payerAddress"),
            payer_phone: r.short("payerPhone"),
            payer_details: r.long("payerDetails"),
            has_travel_insurance: r.common_no("hasTravelInsurance"),
            insurance_details: r.long("insuranceDetails"),
            has_children_on_passport: r.common_no("hasChildrenOnPassport"),
            children_on_passport_details: r.long("childrenOnPassportDetails"),
            applicant_notes: r.long("applicantNotes"),
            admin_message: r.long("adminMessage"),
            government_registration_code: r.short("governmentRegistrationCode"),
            government_application_status: r.short("governmentApplicationStatus"),
        };
        if r.issues.is_empty() {
            Ok(payload)
        } else {
            Err(r.issues)
        }
    }

    /// `emptyVisaPayload(email)`.
    ///
    /// # Errors
    /// When the trimmed email is over 254 characters.
    pub fn empty(email: &str) -> Result<Self, Vec<ZodIssue>> {
        let mut input = Map::new();
        input.insert("email".to_owned(), Value::from(email));
        Self::parse(&Value::Object(input))
    }
}

/// `visaEndDateFor90DayWindow`: the last day of the window that starts on `start`, or empty when `start` is no calendar day.
#[must_use]
pub fn end_date_for_90_day_window(start: &str) -> String {
    window_end(start).unwrap_or_default()
}

fn window_end(start: &str) -> Option<String> {
    if !is_date_shape(start) {
        return None;
    }
    let ms = date::parse(&format!("{start}T00:00:00.000Z")).ok()?;
    if !date::to_iso_string(ms)?.starts_with(start) {
        return None;
    }
    let end = date::to_iso_string(ms + (MAX_EVISA_VALIDITY_DAYS - 1) as f64 * DAY_MS)?;
    Some(text::utf16_slice(&end, 0, Some(10)))
}

#[must_use]
pub fn date_defaults_for_start(start: &str) -> DateDefaults {
    DateDefaults {
        visa_valid_from: start.to_owned(),
        visa_valid_to: end_date_for_90_day_window(start),
        intended_entry_date: start.to_owned(),
        stay_length_days: MAX_EVISA_VALIDITY_DAYS,
    }
}

/// A document of the case. A bare kind of the TypeScript is `status: Some("passed")`.
#[derive(Clone, Debug)]
pub struct DocState<'a> {
    pub kind: &'a str,
    /// `validation_status`.
    pub status: Option<&'a str>,
}

/// `validateVisaForReview`: the codes in the order of the TypeScript, each once.
#[must_use]
pub fn validate_for_review(p: &VisaPayload, docs: &[DocState<'_>]) -> Vec<&'static str> {
    let required: [(&str, &'static str); 34] = [
        (&p.surname, "surname_required"),
        (&p.given_names, "given_names_required"),
        (&p.date_of_birth, "date_of_birth_required"),
        (&p.sex, "sex_required"),
        (&p.nationality, "nationality_required"),
        (&p.email, "email_required"),
        (&p.place_of_birth, "place_of_birth_required"),
        (
            &p.used_other_passports_for_vietnam,
            "previous_passport_answer_required",
        ),
        (
            &p.has_other_nationalities,
            "other_nationalities_answer_required",
        ),
        (
            &p.has_vietnam_law_violation,
            "law_violation_answer_required",
        ),
        (&p.passport_number, "passport_number_required"),
        (&p.passport_issuing_authority, "passport_authority_required"),
        (&p.passport_issue_date, "passport_issue_date_required"),
        (&p.passport_expiry_date, "passport_expiry_date_required"),
        (&p.has_other_passports, "other_passports_answer_required"),
        (&p.visa_valid_from, "visa_start_required"),
        (&p.visa_valid_to, "visa_end_required"),
        (&p.permanent_address, "permanent_address_required"),
        (&p.phone, "phone_required"),
        (&p.emergency_name, "emergency_contact_required"),
        (&p.emergency_relationship, "emergency_relationship_required"),
        (&p.emergency_phone, "emergency_phone_required"),
        (&p.occupation, "occupation_required"),
        (&p.purpose_of_entry, "purpose_required"),
        (&p.intended_entry_date, "entry_date_required"),
        (&p.temporary_address, "vietnam_address_required"),
        (
            &p.currently_outside_vietnam,
            "outside_vietnam_answer_required",
        ),
        (&p.temporary_province, "vietnam_province_required"),
        (&p.entry_gate, "entry_gate_required"),
        (&p.exit_gate, "exit_gate_required"),
        (
            &p.visited_vietnam_last_year,
            "previous_visits_answer_required",
        ),
        (&p.has_relatives_in_vietnam, "relatives_answer_required"),
        (&p.has_travel_insurance, "insurance_answer_required"),
        (
            &p.has_children_on_passport,
            "children_on_passport_answer_required",
        ),
    ];
    let mut issues: Vec<&'static str> = required
        .iter()
        .filter(|(value, _)| value.is_empty())
        .map(|(_, code)| *code)
        .collect();
    // No code below is in the table above or pushed twice, so the list needs no de-duplication.
    let mut add = |when: bool, code: &'static str| {
        if when {
            issues.push(code);
        }
    };
    let email_ok = EMAIL.as_ref().is_some_and(|re| re.find(&p.email).is_some());
    add(!email_ok, "email_invalid");
    add(
        p.stay_length_days < 1 || p.stay_length_days > MAX_EVISA_VALIDITY_DAYS,
        "stay_length_invalid",
    );
    let both = |a: &str, b: &str| !a.is_empty() && !b.is_empty();
    // JavaScript compares texts by UTF-16 units.
    let after = |a: &str, b: &str| a.encode_utf16().gt(b.encode_utf16());
    let (from, to) = (p.visa_valid_from.as_str(), p.visa_valid_to.as_str());
    add(both(from, to) && after(from, to), "visa_dates_invalid");
    let (issued, expires) = (
        p.passport_issue_date.as_str(),
        p.passport_expiry_date.as_str(),
    );
    add(
        both(issued, expires) && (issued == expires || after(issued, expires)),
        "passport_dates_invalid",
    );
    let lacks = |answer: &str, details: &str| answer == "yes" && details.is_empty();
    add(
        lacks(&p.has_other_passports, &p.other_passport_details),
        "other_passport_details_required",
    );
    add(
        lacks(
            &p.used_other_passports_for_vietnam,
            &p.used_other_passport_details,
        ),
        "previous_passport_details_required",
    );
    add(
        lacks(&p.has_other_nationalities, &p.other_nationalities),
        "other_nationalities_details_required",
    );
    add(
        lacks(
            &p.has_vietnam_law_violation,
            &p.vietnam_law_violation_details,
        ),
        "law_violation_details_required",
    );
    add(
        lacks(&p.visited_vietnam_last_year, &p.previous_visit_details),
        "previous_visit_details_required",
    );
    add(
        lacks(&p.has_relatives_in_vietnam, &p.relatives_in_vietnam_details),
        "relatives_details_required",
    );
    add(
        lacks(&p.has_travel_insurance, &p.insurance_details),
        "insurance_details_required",
    );
    let other_pays = p.expenses_payer != "self";
    add(other_pays && p.payer_name.is_empty(), "payer_name_required");
    add(
        other_pays && p.payer_address.is_empty(),
        "payer_address_required",
    );
    add(
        other_pays && p.payer_phone.is_empty(),
        "payer_phone_required",
    );
    let contact = [
        &p.local_contact_name,
        &p.local_contact_address,
        &p.local_contact_phone,
    ]
    .iter()
    .any(|field| !field.is_empty());
    add(
        contact && p.local_contact_name.is_empty(),
        "local_contact_name_required",
    );
    add(
        contact && p.local_contact_address.is_empty(),
        "local_contact_address_required",
    );
    add(
        contact && p.local_contact_phone.is_empty(),
        "local_contact_phone_required",
    );
    add(
        lacks(&p.has_children_on_passport, &p.children_on_passport_details),
        "children_details_required",
    );
    add(
        p.currently_outside_vietnam == "no",
        "applicant_must_be_outside_vietnam",
    );
    if both(from, to) {
        // A date that does not parse is NaN there, which is never above the limit.
        let midnight = |d: &str| date::parse(&format!("{d}T00:00:00Z")).unwrap_or(f64::NAN);
        let days = ((midnight(to) - midnight(from)) / DAY_MS).floor() + 1.0;
        add(
            days > MAX_EVISA_VALIDITY_DAYS as f64,
            "visa_period_exceeds_90_days",
        );
    }
    for (kind, missing, unverified) in [
        (
            "portrait",
            "portrait_required",
            "portrait_image_not_verified",
        ),
        (
            "passport",
            "passport_image_required",
            "passport_image_not_verified",
        ),
    ] {
        match docs.iter().find(|doc| doc.kind == kind) {
            None => add(true, missing),
            // `unavailable` is our outage, not their photo: it must not block.
            Some(doc) => add(
                !matches!(doc.status, Some("passed" | "unavailable")),
                unverified,
            ),
        }
    }
    issues
}

/// The three steps of the wizard (`0 | 1 | 2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisaStep {
    Documents,
    Applicant,
    Trip,
}

impl VisaStep {
    fn codes(self) -> &'static [&'static str] {
        match self {
            Self::Documents => &[
                "portrait_required",
                "portrait_image_not_verified",
                "passport_image_required",
                "passport_image_not_verified",
            ],
            Self::Applicant => &[
                "surname_required",
                "given_names_required",
                "date_of_birth_required",
                "sex_required",
                "nationality_required",
                "email_required",
                "email_invalid",
                "place_of_birth_required",
                "other_nationalities_answer_required",
                "previous_passport_answer_required",
                "previous_passport_details_required",
                "other_nationalities_details_required",
                "law_violation_answer_required",
                "law_violation_details_required",
                "passport_number_required",
                "passport_authority_required",
                "passport_issue_date_required",
                "passport_expiry_date_required",
                "passport_dates_invalid",
                "other_passports_answer_required",
                "other_passport_details_required",
                "permanent_address_required",
                "phone_required",
                "emergency_contact_required",
                "emergency_relationship_required",
                "emergency_phone_required",
                "occupation_required",
            ],
            Self::Trip => &[
                "visa_start_required",
                "visa_end_required",
                "visa_dates_invalid",
                "visa_period_exceeds_90_days",
                "purpose_required",
                "entry_date_required",
                "stay_length_invalid",
                "outside_vietnam_answer_required",
                "applicant_must_be_outside_vietnam",
                "vietnam_address_required",
                "vietnam_province_required",
                "entry_gate_required",
                "exit_gate_required",
                "previous_visits_answer_required",
                "previous_visit_details_required",
                "relatives_answer_required",
                "relatives_details_required",
                "insurance_answer_required",
                "insurance_details_required",
                "payer_name_required",
                "payer_address_required",
                "payer_phone_required",
                "local_contact_name_required",
                "local_contact_address_required",
                "local_contact_phone_required",
                "children_on_passport_answer_required",
                "children_details_required",
            ],
        }
    }
}

/// `validateVisaStep`.
#[must_use]
pub fn validate_step(p: &VisaPayload, docs: &[DocState<'_>], step: VisaStep) -> Vec<&'static str> {
    let owned = step.codes();
    let mut issues = validate_for_review(p, docs);
    issues.retain(|code| owned.contains(code));
    issues
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use js_compat::json;

    use super::*;
    use crate::visa_reference::{
        format_visa_reference, normalize_visa_reference, parse_visa_reference,
    };

    /// What `w/shared-lib_visa-5/oracle/x.ts` got from the TypeScript (`visa/schema.ts` and `visa/reference.ts`).
    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_visa-5.json")).unwrap()
    }

    fn cases<'a>(all: &'a Value, name: &str) -> &'a [Value] {
        let list = all[name].as_array().unwrap();
        assert!(!list.is_empty(), "{name}");
        list
    }

    fn text(v: &Value) -> &str {
        v.as_str().unwrap()
    }

    /// The defaults with the fields of `changes` written over them, in place.
    fn over(all: &Value, changes: &Value) -> Value {
        let mut full: Value = serde_json::from_str(text(&all["defaults"])).unwrap();
        for (key, value) in changes.as_object().unwrap() {
            full[key] = value.clone();
        }
        full
    }

    fn payload_text(p: &VisaPayload) -> String {
        json::stringify(p).unwrap()
    }

    #[test]
    fn the_schema_answers_as_zod_does() {
        let all = fixture();
        for case in cases(&all, "parse") {
            let input = &case["input"];
            match VisaPayload::parse(input) {
                Ok(p) => {
                    assert_eq!(case["ok"], true, "{input}");
                    let changes: Value = serde_json::from_str(text(&case["out"])).unwrap();
                    let expected = json::stringify(&over(&all, &changes)).unwrap();
                    assert_eq!(payload_text(&p), expected, "{input}");
                }
                Err(issues) => {
                    assert_eq!(case["ok"], false, "{input}");
                    assert_eq!(
                        json::stringify(&issues).unwrap(),
                        text(&case["out"]),
                        "{input}"
                    );
                }
            }
        }
        for case in cases(&all, "empty") {
            let email = text(&case["email"]);
            let got = match VisaPayload::empty(email) {
                Ok(p) => payload_text(&p),
                Err(issues) => json::stringify(&issues).unwrap(),
            };
            assert_eq!(got, text(&case["out"]), "{email}");
        }
        let missing = VisaPayload::parse_optional(None).unwrap_err();
        assert_eq!(
            missing[0].message(),
            "Invalid input: expected object, received undefined"
        );
    }

    #[test]
    fn a_payload_prints_none_of_its_values() {
        let all = fixture();
        let changes = serde_json::json!({ "passportNumber": "P-TEST-1", "email": "x@example.com" });
        let p: VisaPayload = serde_json::from_value(over(&all, &changes)).unwrap();
        assert_eq!(format!("{p:?}"), "VisaPayload");
    }

    #[test]
    fn constants_match() {
        let all = fixture();
        let consts = &all["consts"];
        assert_eq!(consts["keys"], Value::from(VisaPayload::FIELDS.to_vec()));
        assert_eq!(consts["visaStatuses"], Value::from(VISA_STATUSES.to_vec()));
        let versions = [
            VISA_PAYLOAD_VERSION,
            VISA_DECLARATION_VERSION,
            VISA_AUTHORIZATION_VERSION,
        ];
        assert_eq!(consts["v"], Value::from(versions.to_vec()));
    }

    #[test]
    fn the_validator_gives_the_same_codes() {
        let all = fixture();
        for case in cases(&all, "validate") {
            let p: VisaPayload = serde_json::from_value(over(&all, &case["payload"])).unwrap();
            let docs: Vec<DocState<'_>> = case["docs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| match d.as_str() {
                    Some(kind) => DocState {
                        kind,
                        status: Some("passed"),
                    },
                    None => DocState {
                        kind: text(&d["kind"]),
                        status: d["validation_status"].as_str(),
                    },
                })
                .collect();
            let review = validate_for_review(&p, &docs);
            assert_eq!(case["review"], Value::from(review), "{case}");
            let steps = [VisaStep::Documents, VisaStep::Applicant, VisaStep::Trip];
            for (i, step) in steps.into_iter().enumerate() {
                let got = validate_step(&p, &docs, step);
                assert_eq!(case["steps"][i], Value::from(got), "{case}");
            }
        }
    }

    #[test]
    fn dates_match() {
        let all = fixture();
        for case in cases(&all, "ends") {
            let day = text(&case["d"]);
            assert_eq!(
                end_date_for_90_day_window(day),
                text(&case["end"]),
                "{day:?}"
            );
            let defaults = json::stringify(&date_defaults_for_start(day)).unwrap();
            assert_eq!(defaults, text(&case["defaults"]), "{day:?}");
        }
    }

    #[test]
    fn references_match() {
        let all = fixture();
        for case in cases(&all, "refs") {
            let t = text(&case["t"]);
            assert_eq!(parse_visa_reference(t), case["parse"].as_u64(), "{t:?}");
            let norm = normalize_visa_reference(Some(t));
            assert_eq!(norm.as_deref(), case["norm"].as_str(), "{t:?}");
        }
        assert_eq!(normalize_visa_reference(None), None);
        for case in cases(&all, "formats") {
            let seq = case["seq"].as_u64().unwrap();
            let got = format_visa_reference(seq).ok();
            assert_eq!(got.as_deref(), case["out"].as_str(), "{seq}");
        }
    }
}
