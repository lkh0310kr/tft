//! The ratchet: Prism 1.29.0's output, token for token.
//!
//! `tests/corpus/prism-1.29.0.json` holds, per language, a sample of source
//! and the exact `innerHTML` Prism rendered it to. A ported grammar is
//! correct when its HTML is identical, and that is a strong test: it
//! compares every token's name, its aliases, its nesting and its boundaries
//! at once.
//!
//! A language with no grammar yet is listed as unported rather than failed,
//! so a corpus can hold more samples than the crate has languages.

use std::collections::BTreeMap;
use tft_highlight::{languages, to_html, tokenize_language};

#[derive(serde::Deserialize)]
struct Sample {
    source: String,
    html: String,
}

fn corpus(text: &str) -> BTreeMap<String, Sample> {
    serde_json::from_str(text).expect("the corpus parses")
}

fn prism() -> BTreeMap<String, Sample> {
    corpus(include_str!("corpus/prism-1.29.0.json"))
}

/// Renders every sample whose language is ported and panics with each one
/// that differs; returns the languages that matched.
fn check(name: &str, corpus: &BTreeMap<String, Sample>) -> Vec<String> {
    let mut unported = Vec::new();
    let mut checked = Vec::new();
    let mut wrong = Vec::new();
    for (lang, sample) in corpus {
        let Some(nodes) = tokenize_language(&sample.source, lang) else {
            unported.push(lang.clone());
            continue;
        };
        let got = to_html(&sample.source, &nodes);
        if got == sample.html {
            checked.push(lang.clone());
        } else {
            wrong.push((lang.clone(), sample.html.clone(), got));
        }
    }
    if !wrong.is_empty() {
        let mut report = String::new();
        for (lang, want, got) in &wrong {
            report.push_str(&format!("\n=== {lang} ===\n{name}: {want}\nTFT:   {got}\n"));
        }
        panic!(
            "{} of {} ported languages differ from {name}:{report}",
            wrong.len(),
            wrong.len() + checked.len()
        );
    }
    assert!(
        !checked.is_empty(),
        "no ported language was in the corpus at all"
    );
    eprintln!("matched: {checked:?}");
    eprintln!("not ported yet: {unported:?}");
    checked
}

/// Every ported language renders exactly as Prism renders it.
#[test]
fn the_ported_languages_match_prism() {
    check("Prism", &prism());
}

/// No language is ported without a sample to hold it to: each one in the
/// table has a Prism sample under its own id.
#[test]
fn every_ported_language_has_a_prism_sample() {
    let prism = prism();
    let missing: Vec<_> = languages::LANGUAGES
        .iter()
        .map(|(id, _, _)| *id)
        .filter(|id| !prism.contains_key(*id))
        .collect();
    assert!(missing.is_empty(), "no Prism sample for {missing:?}");
}

/// The corpus's own bookkeeping: a sample's HTML is the source with markup
/// around it, so stripping the markup gives the source back. A sample that
/// fails this was recorded wrong and would make the test above a lie.
#[test]
fn every_sample_s_html_carries_its_own_source() {
    for (lang, sample) in prism() {
        let text = strip_tags(&sample.html);
        assert_eq!(
            text, sample.source,
            "{lang}'s recorded HTML does not spell out its source"
        );
    }
}

/// `<span …>`/`</span>` out, `&amp;`/`&lt;`/`&gt;` back in.
fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(ix) = rest.find('<') {
        out.push_str(&rest[..ix]);
        let Some(end) = rest[ix..].find('>') else {
            break;
        };
        rest = &rest[ix + end + 1..];
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
