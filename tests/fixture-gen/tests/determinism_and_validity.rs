//! Determinism (same seed → identical bytes) and validity (domain validation, integrity, fit,
//! PDF views) of every profile.

use cs_domain::metrics::ArimoMetrics;
use cs_fixture_gen::metrics::DomainTestMetrics;
use cs_fixture_gen::{Fixture, Profile, Spec, generate, verify, verify_with};

fn make(profile: Profile, seed: u64) -> Fixture {
    generate(&Spec { seed, profile }).expect("generate")
}

fn files(f: &Fixture) -> Vec<std::collections::BTreeMap<String, Vec<u8>>> {
    f.bands
        .iter()
        .map(|b| b.file_map().expect("export"))
        .collect()
}

#[test]
fn same_seed_gives_identical_bytes() {
    for profile in Profile::ALL {
        let a = make(profile, 42);
        let b = make(profile, 42);
        assert_eq!(a, b, "{profile}: data differs");
        assert_eq!(files(&a), files(&b), "{profile}: files differ");
    }
}

#[test]
fn different_seeds_and_profiles_differ() {
    for profile in Profile::ALL {
        let a = make(profile, 1);
        let b = make(profile, 2);
        assert_ne!(files(&a), files(&b), "{profile}");
        let ids_a: Vec<_> = a.bands[0].data.library.songs.iter().map(|s| s.id).collect();
        let ids_b: Vec<_> = b.bands[0].data.library.songs.iter().map(|s| s.id).collect();
        assert!(
            ids_a.iter().all(|id| !ids_b.contains(id)),
            "{profile}: IDs must derive from the seed"
        );
    }
    let small = make(Profile::Small, 1);
    let medium = make(Profile::Medium, 1);
    assert_ne!(
        small.bands[0].data.library.band.id,
        medium.bands[0].data.library.band.id
    );
}

#[test]
fn ids_are_uuid_v7_shaped() {
    let f = make(Profile::Small, 1);
    let lib = &f.bands[0].data.library;
    for id in lib.songs.iter().map(|s| *s.id.as_uuid()) {
        assert_eq!(id.get_version_num(), 7);
        assert_eq!(id.get_variant(), uuid::Variant::RFC4122);
    }
}

#[test]
fn every_profile_passes_validation_integrity_and_fit() {
    for profile in Profile::ALL {
        for seed in [1, 2, 0xdead_beef] {
            if profile == Profile::Stress && seed != 1 {
                continue; // one stress run is enough (it is large)
            }
            let f = make(profile, seed);
            for band in &f.bands {
                if let Err(errors) = verify(band) {
                    panic!(
                        "{profile} seed {seed} band {}: {} problem(s):\n{}",
                        band.dir_name,
                        errors.len(),
                        errors.join("\n")
                    );
                }
                // Also fits the domain's own (narrower) test metrics.
                assert_eq!(verify_with(band, &DomainTestMetrics), Ok(()));
                // And the production stage metrics: shows of every fixture must load on stage
                // (snapshot build check, ADR-0013 defence in depth, M3.3e).
                if let Err(errors) = verify_with(band, &ArimoMetrics) {
                    panic!(
                        "{profile} seed {seed} band {} (Arimo): {} problem(s):\n{}",
                        band.dir_name,
                        errors.len(),
                        errors.join("\n")
                    );
                }
            }
        }
    }
}

#[test]
fn many_seeds_stay_valid() {
    // Cheap property check over many seeds of the small profile.
    for seed in 100..140 {
        let f = make(Profile::Small, seed);
        assert_eq!(verify(&f.bands[0]), Ok(()), "seed {seed}");
    }
}

#[test]
fn profile_sizes() {
    let count = |p: Profile| {
        let f = make(p, 1);
        let l = &f.bands[0].data.library;
        (
            f.bands.len(),
            l.songs.len(),
            l.members.len(),
            l.sets.len(),
            l.shows.len(),
        )
    };
    assert_eq!(count(Profile::Small), (1, 11, 4, 3, 2));
    assert_eq!(count(Profile::Medium), (1, 40, 5, 3, 2));
    assert_eq!(count(Profile::TwoBands), (2, 6, 3, 2, 1));
    let stress = make(Profile::Stress, 1);
    let l = &stress.bands[0].data.library;
    assert_eq!(l.songs.len(), 400);
    assert!(l.pages.len() > 2000, "{} pages", l.pages.len());
    assert!(l.sets.iter().any(|s| s.entries.len() == 60));
    let longest = l
        .arrangements
        .iter()
        .map(|a| a.page_ids.len())
        .max()
        .unwrap_or(0);
    assert_eq!(longest, 60);
    assert!(l.assets.iter().any(|a| a.pdf_page_count == Some(40)));
}

/// Writers store documents in the canonical span form (`cs_domain::document`, ADR-0013): the
/// generated data and therefore the committed fixtures are canonical, so an editor that opens
/// and saves a fixture page unchanged produces no diff.
#[test]
fn every_document_is_in_canonical_span_form() {
    for profile in Profile::ALL {
        for seed in [1, 2, 3] {
            let f = make(profile, seed);
            for band in &f.bands {
                let lib = &band.data.library;
                for p in &lib.pages {
                    assert!(p.document.is_canonical(), "{profile}/{seed}: page {}", p.id);
                }
                for c in &lib.personal_contents {
                    assert!(c.is_canonical(), "{profile}/{seed}: personal {}", c.id);
                }
            }
        }
    }
}
