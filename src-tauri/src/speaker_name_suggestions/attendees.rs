//! Which side of a meeting each calendar attendee is on, for speaker
//! suggestions only. Built from one prepared event's attendee display names
//! and email domains (never full addresses), held in memory for that session,
//! and never sent to any provider. A side or a name is only ever offered:
//! nothing here assigns a speaker.
use serde::Serialize;

/// Attendees kept at most from one event.
pub const MAX_ATTENDEES: usize = 100;
/// The longest display name kept, the speaker-name limit.
pub const MAX_NAME_CHARS: usize = 80;
const MAX_DOMAIN_BYTES: usize = 253;

/// Public mail domains. A shared one says nothing about who works together,
/// so an attendee there is on neither side, and an account there has no side.
const PERSONAL_DOMAINS: [&str; 34] = [
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "hotmail.co.uk",
    "live.com",
    "msn.com",
    "yahoo.com",
    "yahoo.co.uk",
    "ymail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "aol.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "web.de",
    "mail.com",
    "zoho.com",
    "yandex.com",
    "yandex.ru",
    "fastmail.com",
    "hey.com",
    "qq.com",
    "163.com",
    "naver.com",
    "mail.ru",
    "tutanota.com",
    // Calendar-generated addresses for groups and rooms, not people.
    "group.calendar.google.com",
    "resource.calendar.google.com",
];

/// One attendee as read from the calendar: what is kept, nothing more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attendee {
    pub name: Option<String>,
    /// Lower-cased email domain; the part before `@` is never kept.
    pub domain: Option<String>,
    /// The signed-in account itself.
    pub is_self: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    /// Same domain as the signed-in account: a colleague.
    Ours,
    /// Another, non-public domain.
    Theirs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Person {
    name: Option<String>,
    side: Option<Side>,
}

/// The other attendees of one prepared event (the account itself left out),
/// each with a side or none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    people: Vec<Person>,
}

/// What the rename control may offer. A name only where one side has exactly
/// one attendee, that attendee has a name, and no attendee's side is unknown
/// (an unknown attendee could be on either side).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hints {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ours_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theirs_name: Option<String>,
    pub ours: usize,
    pub theirs: usize,
    pub unknown: usize,
}

/// A spoken or shown name that matches exactly one attendee.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttendeeMatch {
    /// The attendee's calendar display name.
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<Side>,
}

/// A display name fit to offer as a speaker name, or none.
pub fn clean_name(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars = name.chars().count();
    // An address shown as a name would carry its local part.
    (chars > 0 && chars <= MAX_NAME_CHARS && !name.contains('@')).then_some(name)
}

/// The lower-cased domain of an email address, or none. The local part is
/// dropped here and never returned.
pub fn email_domain(email: &str) -> Option<String> {
    let (_, domain) = email.rsplit_once('@')?;
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let valid = !domain.is_empty()
        && domain.len() <= MAX_DOMAIN_BYTES
        && domain.contains('.')
        && domain
            .split('.')
            .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    valid.then_some(domain)
}

pub fn is_personal(domain: &str) -> bool {
    PERSONAL_DOMAINS.contains(&domain)
}

fn words(name: &str) -> Vec<String> {
    name.split_whitespace().map(str::to_lowercase).collect()
}

impl Roster {
    /// Sides from the account's own domain: the same domain is ours, any
    /// other non-public domain theirs. With no organisational account domain
    /// (none, or a public mail domain) no side is known for anyone.
    pub fn classify(own_domain: Option<&str>, attendees: Vec<Attendee>) -> Self {
        let own = own_domain
            .map(str::to_ascii_lowercase)
            .filter(|d| !is_personal(d));
        let people = attendees
            .into_iter()
            .filter(|a| !a.is_self)
            .take(MAX_ATTENDEES)
            .map(|a| {
                let side = match (&own, &a.domain) {
                    (Some(own), Some(domain)) if !is_personal(domain) => Some(if domain == own {
                        Side::Ours
                    } else {
                        Side::Theirs
                    }),
                    _ => None,
                };
                Person { name: a.name, side }
            })
            .collect();
        Self { people }
    }

    pub fn is_empty(&self) -> bool {
        self.people.is_empty()
    }

    pub fn hints(&self) -> Hints {
        let count = |side| self.people.iter().filter(|p| p.side == side).count();
        let unknown = count(None);
        let single = |side: Side| {
            let mut on_side = self.people.iter().filter(|p| p.side == Some(side));
            match (on_side.next(), on_side.next()) {
                (Some(person), None) if unknown == 0 => person.name.clone(),
                _ => None,
            }
        };
        Hints {
            ours_name: single(Side::Ours),
            theirs_name: single(Side::Theirs),
            ours: count(Some(Side::Ours)),
            theirs: count(Some(Side::Theirs)),
            unknown,
        }
    }

    /// The one attendee a spoken or shown name refers to: an exact full-name
    /// match, else a single word equal to exactly one attendee's first name.
    /// Two or more candidates match none.
    pub fn matching(&self, spoken: &str) -> Option<AttendeeMatch> {
        let said = words(spoken);
        if said.is_empty() {
            return None;
        }
        let named = || {
            self.people
                .iter()
                .filter_map(|p| p.name.as_ref().map(|name| (name, p.side)))
        };
        let only = |mut found: Vec<(&String, Option<Side>)>| {
            found.dedup_by(|a, b| a.0.to_lowercase() == b.0.to_lowercase() && a.1 == b.1);
            (found.len() == 1).then(|| AttendeeMatch {
                name: found[0].0.clone(),
                side: found[0].1,
            })
        };
        let exact: Vec<_> = named().filter(|(name, _)| words(name) == said).collect();
        if !exact.is_empty() {
            return only(exact);
        }
        if said.len() != 1 {
            return None;
        }
        only(
            named()
                .filter(|(name, _)| words(name).first() == said.first())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: Option<&str>, email: &str) -> Attendee {
        Attendee {
            name: name.and_then(clean_name),
            domain: email_domain(email),
            is_self: false,
        }
    }
    fn me(email: &str) -> Attendee {
        Attendee {
            is_self: true,
            ..at(Some("Fictional Self"), email)
        }
    }

    #[test]
    fn domains_drop_the_local_part_and_refuse_odd_values() {
        assert_eq!(
            email_domain("ada.park@Example.COM").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            email_domain("x@sub.example.org.").as_deref(),
            Some("sub.example.org")
        );
        for bad in [
            "no-at-sign",
            "x@",
            "x@localhost",
            "x@exa mple.com",
            "x@-a.example.com",
            "x@a..com",
        ] {
            assert!(email_domain(bad).is_none(), "{bad}");
        }
        assert_eq!(clean_name("  Ada   Park ").as_deref(), Some("Ada Park"));
        assert!(clean_name("ada@example.com").is_none());
        assert!(clean_name("Ada\nPark").is_none());
        assert!(clean_name(&"a".repeat(81)).is_none());
    }

    #[test]
    fn same_domain_attendees_are_colleagues_and_others_external() {
        let roster = Roster::classify(
            Some("example.com"),
            vec![
                me("self@example.com"),
                at(Some("Ben Ortiz"), "ben@example.com"),
                at(Some("Cleo Ruiz"), "cleo@example.org"),
            ],
        );
        assert_eq!(
            roster.hints(),
            Hints {
                ours_name: Some("Ben Ortiz".into()),
                theirs_name: Some("Cleo Ruiz".into()),
                ours: 1,
                theirs: 1,
                unknown: 0,
            }
        );
        assert_eq!(
            roster.matching("Cleo"),
            Some(AttendeeMatch {
                name: "Cleo Ruiz".into(),
                side: Some(Side::Theirs)
            })
        );
        assert_eq!(roster.matching("ben ortiz").unwrap().side, Some(Side::Ours));
    }

    #[test]
    fn several_external_guests_offer_no_single_name() {
        let roster = Roster::classify(
            Some("example.com"),
            vec![
                me("self@example.com"),
                at(Some("Cleo Ruiz"), "cleo@example.org"),
                at(Some("Cleo Vance"), "cv@example.net"),
                at(Some("Dev Rao"), "dev@example.org"),
            ],
        );
        let hints = roster.hints();
        assert_eq!((hints.theirs, hints.ours, hints.unknown), (3, 0, 0));
        assert!(hints.theirs_name.is_none() && hints.ours_name.is_none());
        // Two attendees share the first name: no match.
        assert!(roster.matching("Cleo").is_none());
        assert_eq!(roster.matching("Dev").unwrap().name, "Dev Rao");
        assert_eq!(roster.matching("Cleo Vance").unwrap().name, "Cleo Vance");
        assert!(roster.matching("Erin").is_none());
        assert!(roster.matching("Dev Smith").is_none());
    }

    #[test]
    fn personal_domain_attendees_and_accounts_have_no_side() {
        let roster = Roster::classify(
            Some("example.com"),
            vec![
                at(Some("Ben Ortiz"), "ben@example.com"),
                at(Some("Fay Lin"), "fay.lin@gmail.com"),
            ],
        );
        let hints = roster.hints();
        assert_eq!((hints.ours, hints.theirs, hints.unknown), (1, 0, 1));
        // An unknown attendee could be a colleague: no single name offered.
        assert!(hints.ours_name.is_none());
        assert_eq!(roster.matching("Fay").unwrap().side, None);

        // An account on a public mail domain knows no sides at all.
        let personal = Roster::classify(
            Some("gmail.com"),
            vec![
                me("someone@gmail.com"),
                at(Some("Ben Ortiz"), "ben@gmail.com"),
                at(Some("Cleo Ruiz"), "cleo@example.org"),
            ],
        );
        let hints = personal.hints();
        assert_eq!((hints.ours, hints.theirs, hints.unknown), (0, 0, 2));
        assert!(hints.ours_name.is_none() && hints.theirs_name.is_none());
    }

    #[test]
    fn no_attendees_offer_nothing() {
        let roster = Roster::classify(Some("example.com"), Vec::new());
        assert!(roster.is_empty());
        assert_eq!(roster.hints(), Hints::default());
        assert!(roster.matching("Ada").is_none());
        let only_self = Roster::classify(Some("example.com"), vec![me("self@example.com")]);
        assert!(only_self.is_empty());
        let unnamed = Roster::classify(Some("example.com"), vec![at(None, "x@example.org")]);
        assert_eq!(unnamed.hints().theirs, 1);
        assert!(unnamed.hints().theirs_name.is_none());
    }

    #[test]
    fn attendees_are_capped() {
        let many = (0..MAX_ATTENDEES + 20)
            .map(|n| at(Some(&format!("Guest {n}")), "g@example.org"))
            .collect();
        let roster = Roster::classify(Some("example.com"), many);
        assert_eq!(roster.hints().theirs, MAX_ATTENDEES);
    }
}
