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
            bodylinks::rewrite_links_in(&html, "versions", DEPTH, known)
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
