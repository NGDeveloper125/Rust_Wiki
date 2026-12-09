//! The Rust versions section: what each stable release changed, from the
//! release this wiki started against to the current one.
//!
//! Laid out as a directory (`versions/`) rather than a single file, so a page
//! per release or per edition can be added under it later without changing
//! the URL of this one — the same reasoning as `wasm/`.
//!
//! The prose lives in `pages/versions/_index.md` rather than here, and that
//! matters more for this section than for any other: it gains an entry every
//! six weeks, and adding one must never mean editing the generator.

use std::collections::HashSet;
use std::io;
use std::path::Path;

use crate::bodylinks;
use crate::crates::domain::Domain;
use crate::markdown;
use crate::model::Page;
use crate::nav::{render_sidebar, TopNav};
use crate::render::{abs_url, href_from, shell, Head};

/// Site-root-relative URLs this module writes. The canonical link and the
/// sitemap are both built from it, so a page added here cannot reach one and
/// not the other.
const URLS: [&str; 1] = ["versions/"];

/// `docs/versions/*.html` — one directory below the site root.
const DEPTH: usize = 1;

/// A heading's `id`, derived from its own text: lowercased, with every run of
/// anything that is not a letter or digit collapsed to a single `-`. Inline
/// markup is dropped first, so a heading written with backticks slugs the same
/// as one without.
fn slug(heading_html: &str) -> String {
    let mut text = String::with_capacity(heading_html.len());
    let mut in_tag = false;
    for c in heading_html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }

    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// Give every heading an `id`, so each release's summary list can link
/// straight to the entry that explains the change.
///
/// pulldown-cmark emits a bare `<h2>`, which leaves nothing for a `#fragment`
/// to land on. Deriving the `id` from the heading text rather than writing it
/// into the markdown by hand is what keeps the six-weekly edit to one file:
/// a new entry gets its anchor by being written, not by being registered.
///
/// Headings arrive one per line from `push_html`, which is why this can be a
/// line transform; anything else is passed through untouched.
fn add_heading_ids(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 1024);
    for line in html.lines() {
        let tagged = ["h2", "h3", "h4"]
            .into_iter()
            .find(|t| line.starts_with(&format!("<{t}>")) && line.ends_with(&format!("</{t}>")));
        match tagged {
            Some(t) => {
                let inner = &line[t.len() + 2..line.len() - (t.len() + 3)];
                out.push_str(&format!("<{t} id=\"{}\">{inner}</{t}>\n", slug(inner)));
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Warn about an in-page link whose target heading does not exist.
///
/// The summary lists are the page's table of contents, and a renamed heading
/// silently breaks every bullet pointing at it. The anchors are derived, so
/// nothing else would notice.
fn report_dead_anchors(html: &str) {
    let ids: HashSet<&str> = html
        .match_indices("id=\"")
        .filter_map(|(i, _)| {
            let after = &html[i + 4..];
            after.find('"').map(|e| &after[..e])
        })
        .collect();

    for (i, _) in html.match_indices("href=\"#") {
        let after = &html[i + 7..];
        if let Some(e) = after.find('"') {
            let target = &after[..e];
            if !ids.contains(target) {
                eprintln!("  warning: versions: in-page link \"#{target}\" has no such heading");
            }
        }
    }
}

/// The section's prose, from `pages/versions/_index.md`.
///
/// Body `.md` links are rewritten here rather than left to the caller: this
/// page cites the syntax and concepts pages a release affected, and a link
/// that reaches the reader still spelled `.md` is a dead one. `main` catches
/// that after the fact; doing it here means it never happens.
fn load_intro(pages_root: &Path, known: &HashSet<String>) -> String {
    let path = pages_root.join("versions").join("_index.md");
    match std::fs::read_to_string(&path) {
        Ok(md) => {
            let html = markdown::to_html(markdown::strip_leading_comment(&md).trim());
            let html = add_heading_ids(&html);
            let html = bodylinks::rewrite_links_in(&html, "versions", DEPTH, known);
            report_dead_anchors(&html);
            html
        }
        Err(_) => String::new(),
    }
}

fn render_index(
    pages_root: &Path,
    pages: &[Page],
    domains: &[&'static Domain],
    known: &HashSet<String>,
) -> String {
    let sidebar = render_sidebar(pages, None, DEPTH, TopNav::Versions, domains);
    let home = href_from(DEPTH, "");

    let main = format!(
        r##"      <nav class="breadcrumb" aria-label="Breadcrumb">
        <a href="{home}">Home</a><span class="sep">&rsaquo;</span>
        <span style="color:var(--content-fg);font-weight:600">Versions</span>
      </nav>

      <div class="page-head">
        <div class="title-block">
          <h1 class="page-title">Rust versions</h1>
        </div>
      </div>

      <p class="lead">What each stable release changed in the language, and which of those changes can break code that already compiles.</p>

      <hr class="divider">

      <div class="versions-prose">
{intro}      </div>

      <div class="footer-note">
        <span>Rusty Yellow Pages &middot; a free, open-source Rust reference</span>
      </div>
"##,
        intro = load_intro(pages_root, known),
    );

    let head = Head {
        title: "Rust - Versions - Rusty Yellow Pages".to_string(),
        description:
            "What each stable Rust release changed in the language, the APIs it stabilised, and the compatibility notes that can break code which already compiles."
                .to_string(),
        canonical: abs_url(URLS[0]),
        og_type: "website",
        image: None,
    };
    shell(&head, DEPTH, &sidebar, &main)
}

fn write_pages(
    docs_root: &Path,
    pages_root: &Path,
    pages: &[Page],
    domains: &[&'static Domain],
    known: &HashSet<String>,
) -> io::Result<()> {
    let dir = docs_root.join("versions");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("index.html"),
        render_index(pages_root, pages, domains, known),
    )?;
    Ok(())
}

/// Write the Versions section.
///
/// Returns the site-root-relative paths it wrote, for the sitemap; empty if
/// writing failed, matching how the other section modules report the same
/// thing.
pub fn build(
    docs_root: &Path,
    pages_root: &Path,
    pages: &[Page],
    domains: &[&'static Domain],
    known: &HashSet<String>,
) -> Vec<String> {
    if let Err(e) = write_pages(docs_root, pages_root, pages, domains, known) {
        eprintln!("versions: could not write pages: {e}");
        return Vec::new();
    }
    println!("versions: rendered section index");
    URLS.iter().map(|u| u.to_string()).collect()
}
