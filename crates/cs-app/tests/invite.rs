//! `cs-invite v1` (ADR-0019 §3.2): link round trip, strict validation, short code.

use cs_app::invite::{Invite, InviteCode, MAX_LINK_CHARS};
use cs_domain::id::{BandId, MemberId};
use cs_host::{HostAddress, RepoRef};

const BAND: &str = "0193c3f0-0000-7000-8000-000000000001";
const MEMBER: &str = "0193c3f0-0000-7000-8000-000000000002";

fn invite() -> Invite {
    Invite {
        host: HostAddress::parse("https://git.example.org").expect("host"),
        repo: RepoRef::new("alice", "centerstage-the-band").expect("repo"),
        band_id: BAND.parse().expect("band"),
        member_id: MEMBER.parse().expect("member"),
        login: "bob".into(),
        band_name: "The Band & Friends / Ünïcode".into(),
        from: "Alice".into(),
        client_id: None,
        issued: None,
        user_id: None,
    }
}

#[test]
fn link_round_trip() {
    let i = invite();
    let link = i.to_link();
    assert_eq!(
        link,
        format!(
            "centerstage:join?v=1&host=https%3A%2F%2Fgit.example.org&repo=alice%2Fcenterstage-the-band\
             &band={BAND}&member={MEMBER}&login=bob\
             &name=The%20Band%20%26%20Friends%20%2F%20%C3%9Cn%C3%AFcode&from=Alice"
        )
    );
    assert_eq!(Invite::parse(&link).expect("parse"), i);
    let with_client = Invite {
        client_id: Some("abc-123".into()),
        host: HostAddress::parse("music.example.test:8443/gitea").expect("host"),
        ..i
    };
    assert_eq!(
        Invite::parse(&with_client.to_link()).expect("parse"),
        with_client
    );
    // In a pasted message, followed by more text.
    let msg = format!(
        "Hi Bob!\nJoin us: {}\nCode: {}",
        with_client.to_link(),
        with_client.code()
    );
    assert_eq!(Invite::find_in(&msg).expect("find"), with_client);
    // Unknown parameters from a newer app are ignored.
    let newer = format!("{}&future=1", with_client.to_link());
    assert_eq!(Invite::parse(&newer).expect("parse"), with_client);
}

#[test]
fn invalid_links_are_refused_with_the_field() {
    let good = invite().to_link();
    let cases: Vec<(String, &str)> = vec![
        (good.replace("v=1", "v=2"), "v"),
        (good.replace("v=1&", ""), "v"),
        (good.replace("https%3A%2F%2F", "http%3A%2F%2F"), "host"),
        (
            good.replace("git.example.org", "git.example.org%2F"),
            "host",
        ),
        (good.replace("alice%2F", "alice"), "repo"),
        (good.replace("alice%2F", "..%2F"), "repo"),
        (good.replace(BAND, "not-a-uuid"), "band"),
        (good.replace(MEMBER, "x"), "member"),
        (good.replace("login=bob", "login=b%20ob"), "login"),
        (good.replace("from=Alice", "from=%20"), "from"),
        (good.replace("from=Alice", "from=A%0Alice"), "from"),
        (good.replace("&name=", "&nam="), "name"),
        (format!("{good}&login=eve"), "link"),
        (good.replace("v=1", "v=%zz"), "link"),
        (
            good.replace("centerstage:join?", "centerstage:leave?"),
            "link",
        ),
        (format!("{good}&x={}", "a".repeat(MAX_LINK_CHARS)), "link"),
        (format!("{good}&client_id="), "client_id"),
    ];
    for (link, field) in cases {
        let err = Invite::parse(&link).expect_err(&link);
        assert_eq!(err.field, field, "{link}: {err}");
    }
    assert_eq!(
        Invite::find_in("no link here").expect_err("none").field,
        "link"
    );
}

#[test]
fn short_code() {
    let band: BandId = BAND.parse().expect("band");
    let code = InviteCode::for_band(band);
    let text = code.to_string();
    assert_eq!(text.len(), 11);
    assert_eq!(text.as_bytes()[5], b'-');
    assert!(
        text.chars()
            .filter(|c| *c != '-')
            .all(|c| "0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(c))
    );
    assert_eq!(InviteCode::parse(&text).expect("parse"), code);
    assert!(code.matches(band));
    assert!(!code.matches(MemberId::new_v7().to_string().parse().expect("other band")));
    // Typed leniently: lowercase, spaces, I/L/O for 1/1/0.
    let typed = text
        .to_lowercase()
        .replace('-', " ")
        .replace('1', "l")
        .replace('0', "o");
    assert_eq!(InviteCode::parse(&typed).expect("lenient"), code);
    assert_eq!(invite().code(), code);
    // Deterministic: the same band always gives the same code.
    assert_eq!(InviteCode::for_band(band).to_string(), text);
    for bad in ["", "ABCDE-FGHJ", "ABCDE-FGHJKM", "ABCDE-FGHJU"] {
        assert_eq!(InviteCode::parse(bad).expect_err(bad).field, "code");
    }
}

#[test]
fn issued_date_and_account_id_are_optional() {
    // Links made before M4.5a have neither and stay valid (same version).
    let old = invite();
    let parsed = Invite::parse(&old.to_link()).expect("old link");
    assert_eq!(parsed.issued, None);
    assert_eq!(parsed.user_id, None);
    assert_eq!(parsed.age_days(1_797_465_600), None);
    assert!(!parsed.is_old(i64::MAX));

    let new = Invite {
        issued: Some(cs_app::invite::utc_date(1_797_465_600)),
        user_id: Some(1002),
        ..invite()
    };
    let link = new.to_link();
    assert!(
        link.ends_with("&from=Alice&issued=2026-12-17&uid=1002"),
        "{link}"
    );
    let parsed = Invite::parse(&link).expect("new link");
    assert_eq!(parsed, new);
    let day = 86_400;
    assert_eq!(parsed.age_days(1_797_465_600), Some(0));
    assert_eq!(parsed.age_days(1_797_465_600 + 30 * day), Some(30));
    assert!(!parsed.is_old(1_797_465_600 + 30 * day + day - 1));
    assert!(parsed.is_old(1_797_465_600 + 31 * day));
    assert_eq!(parsed.age_days(1_797_465_600 - day), Some(-1), "clock skew");

    for (bad, field) in [
        ("&issued=2026-02-30", "issued"),
        ("&issued=17.12.2026", "issued"),
        ("&issued=", "issued"),
        ("&uid=abc", "uid"),
        ("&uid=-1", "uid"),
        ("&uid=+5", "uid"),
        ("&uid=007", "uid"),
        ("&uid=", "uid"),
    ] {
        let err = Invite::parse(&format!("{}{bad}", old.to_link())).expect_err(bad);
        assert_eq!(err.field, field, "{bad}");
    }
}
