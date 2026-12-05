use crate::crates::domain::Domain;
use crate::model::{group_order, nav_bucket, subgroup_order, Page, Section};
use crate::render::href_from;
use crate::util::html_escape;

pub const CHEVRON_SVG: &str = r#"<svg class="chev" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;

fn render_page_link(p: &Page, current: Option<&Page>, from_depth: usize, out: &mut String) {
    let href = href_from(from_depth, &p.href);
    let is_active = match current {
        Some(cur) => std::ptr::eq(p, cur),
        None => false,
    };
    let active_class = if is_active { " active" } else { "" };
    let label_html = if p.section == Section::Syntax {
        format!("<span class=\"tok\">{}</span>", html_escape(&p.front.title))
    } else {
        html_escape(&p.front.title)
    };
    out.push_str(&format!(
        "        <a class=\"nav-link{active_class}\" href=\"{href}\">{label_html}</a>\n"
    ));
}

fn contains_current(pages: &[&Page], current: Option<&Page>) -> bool {
    match current {
        Some(cur) => pages.iter().any(|p| std::ptr::eq(*p, cur)),
        None => false,
    }
}

/// Bucket `pages` by `nav_bucket()`, in `order` first, then any unlisted
/// buckets alphabetically, then render each as its own nested, collapsible
/// `.nav-group` inside the caller's `.nav-children`.
fn render_nested_groups(
    pages: &[&Page],
    order: &[&str],
    current: Option<&Page>,
    from_depth: usize,
    out: &mut String,
) {
    let mut buckets: Vec<(String, Vec<&Page>)> = Vec::new();
    for &p in pages {
        let key = nav_bucket(&p.front).to_string();
        if let Some(entry) = buckets.iter_mut().find(|(k, _)| *k == key) {
            entry.1.push(p);
        } else {
            buckets.push((key, vec![p]));
        }
    }
    // Listed buckets in `order`'s sequence; unlisted buckets after, alphabetical.
    let listed_len = order.len();
    buckets.sort_by(|(a_key, _), (b_key, _)| {
        let a_rank = order.iter().position(|o| o == a_key).unwrap_or(listed_len);
        let b_rank = order.iter().position(|o| o == b_key).unwrap_or(listed_len);
        a_rank.cmp(&b_rank).then_with(|| a_key.cmp(b_key))
    });

    for (bucket_label, mut bucket_pages) in buckets {
        bucket_pages.sort_by(|a, b| a.front.title.cmp(&b.front.title));
        let is_current = contains_current(&bucket_pages, current);
        let open_class = if is_current { " open" } else { "" };
        let expanded = if is_current { "true" } else { "false" };
        out.push_str(&format!(
            "\n        <div class=\"nav-group nav-subgroup{open_class}\">\n          <button class=\"nav-toggle\" aria-expanded=\"{expanded}\">\n            {CHEVRON_SVG}\n            <span class=\"g-label\">{label}</span><span class=\"g-count\">{count}</span>\n          </button>\n          <div class=\"nav-children\"><div>\n",
            label = html_escape(&bucket_label),
            count = bucket_pages.len(),
        ));
        for p in &bucket_pages {
            render_page_link(p, current, from_depth, out);
        }
        out.push_str("          </div></div>\n        </div>\n");
    }
}

const CHAT_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>"#;
const ARTICLE_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 4h11a2 2 0 0 1 2 2v13a1 1 0 0 0 1 1H6a2 2 0 0 1-2-2z"/><path d="M8 8h6M8 12h6M8 16h4"/></svg>"#;
const CRATE_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 8.5 12 4l9 4.5v7L12 20l-9-4.5z"/><path d="M3 8.5 12 13l9-4.5M12 13v7"/></svg>"#;
const WASM_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="3" width="18" height="18" rx="4"/><path d="m7 9 2.5 7L12 11l2.5 5L17 9"/></svg>"#;
const VERSIONS_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 8v4l3 2"/><circle cx="12" cy="12" r="9"/></svg>"#;
const MORE_SVG: &str = r#"<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="5" cy="12" r="1.4"/><circle cx="12" cy="12" r="1.4"/><circle cx="19" cy="12" r="1.4"/></svg>"#;

/// Which top-level ("not a wiki page") nav link is active, if any. The
/// conversations/articles/crates/wasm pages aren't in `pages`, so they can't
/// be matched via `current` the way syntax/concept pages are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopNav {
    None,
    Conversations,
    Articles,
    /// A crate-directory page. The payload is the section the page belongs
    /// to, so the sidebar can mark it — `None` on the index, which is every
    /// section at once, and on a page that named no valid `domain:`.
    Crates(Option<&'static Domain>),
    Wasm,
    Versions,
    More,
}

/// The Crates row: a link to the directory *and* a disclosure for the
/// sections inside it, so one press of the label opens the page while the
/// chevron beside it expands the list in place.
///
/// The two are separate controls on purpose. An anchor that also toggles
/// would have to swallow its own click, and a `<button>` alone would lose
/// middle-click, open-in-new-tab and the status-bar URL preview — everything
/// that makes a link a link.
fn render_crates_toplink(
    domains: &[&'static Domain],
    from_depth: usize,
    active: TopNav,
    out: &mut String,
) {
    let on_crates = matches!(active, TopNav::Crates(_));
    let active_class = if on_crates { " active" } else { "" };
    let href = href_from(from_depth, "crates/");

    // Nothing to disclose: render exactly the row the other three top links
    // render, rather than a chevron that expands onto an empty list.
    if domains.is_empty() {
        out.push_str(&format!(
            "      <a class=\"nav-toplink{active_class}\" href=\"{href}\">{CRATE_SVG}<span>Crates</span></a>\n"
        ));
        return;
    }

    // Arriving on a crate page should show where you are in the directory
    // without a second click; anywhere else the list stays folded away.
    let open_class = if on_crates { " open" } else { "" };
    let expanded = if on_crates { "true" } else { "false" };

    out.push_str(&format!(
        "      <div class=\"nav-group nav-toplink-group{open_class}\">\n        <div class=\"nav-toplink-row\">\n          <a class=\"nav-toplink{active_class}\" href=\"{href}\">{CRATE_SVG}<span>Crates</span></a>\n          <button class=\"nav-toggle nav-toplink-toggle\" aria-expanded=\"{expanded}\" aria-label=\"Show crate sections\">{CHEVRON_SVG}</button>\n        </div>\n        <div class=\"nav-children\"><div>\n"
    ));
    for d in domains {
        let is_active = active == TopNav::Crates(Some(*d));
        let link_active = if is_active { " active" } else { "" };
        out.push_str(&format!(
            "          <a class=\"nav-link nav-domain-link{link_active}\" href=\"{href}#{slug}\">{label}</a>\n",
            slug = d.slug,
            label = html_escape(d.label),
        ));
    }
    out.push_str("        </div></div>\n      </div>\n");
}

/// The site's full sidebar. `active` marks whichever top-level link
/// (Conversations / Articles / Crates / WebAssembly / Versions / More) the
/// current page belongs to.
///
/// `crate_domains` are the crate-directory sections that currently have at
/// least one page (see `crates::domain::occupied`), listed under the Crates
/// link. Pass an empty slice and the Crates link renders as a plain link, the
/// way the other three do.
pub fn render_sidebar(
    pages: &[Page],
    current: Option<&Page>,
    from_depth: usize,
    active: TopNav,
    crate_domains: &[&'static Domain],
) -> String {
    let mut out = String::new();

    let sel = |t: TopNav| if active == t { " active" } else { "" };
    out.push_str(&format!(
        "\n    <div class=\"nav-toplinks\">\n      <a class=\"nav-toplink{ca}\" href=\"{ch}\">{cicon}<span>Conversations</span></a>\n      <a class=\"nav-toplink{aa}\" href=\"{ah}\">{aicon}<span>Articles</span></a>\n",
        ca = sel(TopNav::Conversations),
        ch = href_from(from_depth, "conversations/"),
        cicon = CHAT_SVG,
        aa = sel(TopNav::Articles),
        ah = href_from(from_depth, "articles/"),
        aicon = ARTICLE_SVG,
    ));
    render_crates_toplink(crate_domains, from_depth, active, &mut out);
    out.push_str(&format!(
        "      <a class=\"nav-toplink{wa}\" href=\"{wh}\">{wicon}<span>WebAssembly</span></a>\n      <a class=\"nav-toplink{va}\" href=\"{vh}\">{vicon}<span>Versions</span></a>\n      <a class=\"nav-toplink{ma}\" href=\"{mh}\">{micon}<span>More</span></a>\n    </div>\n",
        wa = sel(TopNav::Wasm),
        wh = href_from(from_depth, "wasm/"),
        wicon = WASM_SVG,
        va = sel(TopNav::Versions),
        vh = href_from(from_depth, "versions/"),
        vicon = VERSIONS_SVG,
        ma = sel(TopNav::More),
        mh = href_from(from_depth, "more/"),
        micon = MORE_SVG,
    ));

    for section in [Section::Syntax, Section::Concepts] {
        out.push_str(&format!(
            "\n    <div class=\"nav-section-label\">{}</div>\n",
            section.label()
        ));
        for (folder, label) in group_order(section) {
            let mut group_pages: Vec<&Page> = pages
                .iter()
                .filter(|p| p.section == section && p.subgroup == *folder)
                .collect();
            if group_pages.is_empty() {
                continue;
            }
            group_pages.sort_by(|a, b| a.front.title.cmp(&b.front.title));

            let group_has_current = contains_current(&group_pages, current);
            let open_class = if group_has_current { " open" } else { "" };
            let expanded = if group_has_current { "true" } else { "false" };

            out.push_str(&format!(
                "\n    <div class=\"nav-group{open_class}\" data-group=\"{folder}\">\n      <button class=\"nav-toggle\" aria-expanded=\"{expanded}\">\n        {CHEVRON_SVG}\n        <span class=\"g-label\">{label}</span><span class=\"g-count\">{count}</span>\n      </button>\n      <div class=\"nav-children\"><div>\n",
                count = group_pages.len(),
            ));

            match subgroup_order(section, folder) {
                Some(order) => render_nested_groups(&group_pages, order, current, from_depth, &mut out),
                None => {
                    for p in &group_pages {
                        render_page_link(p, current, from_depth, &mut out);
                    }
                }
            }

            out.push_str("      </div></div>\n    </div>\n");
        }
    }
    out
}
