use crate::assets;
use pulldown_cmark::{Alignment, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd, html};
use serde_json::{Value, json};
use std::path::Path;

/// Link targets the page may follow; anything else (`javascript:`, `data:`) is cut.
const SAFE_SCHEMES: [&str; 4] = ["http://", "https://", "mailto:", "file://"];
const BLOCKED_TARGET: &str = "#";
/// Local pictures an answer may show inline, served by the core under a registered name as the user's are.
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
/// A fence longer than three marks exists only to hold nested fences: its content is a Markdown document.
const PLAIN_FENCE: usize = 3;
const MARKDOWN_LANGUAGES: [&str; 2] = ["md", "markdown"];
const DRAFT_TAG: &str = "draft";
/// What a draft's fence may say besides its title: who gets it, on which app, or the Beeper chat itself.
const DRAFT_FIELDS: [&str; 10] = ["to", "via", "chat", "title", "subject", "from", "reply", "send", "watch", "close"];
const DRAFT_DEFAULT_TITLE: &str = "Draft";
/// The copy icon, and the check it turns into once copied (the dashboard's button, template 26).
const COPY_ICONS: &str = r#"<svg class="ready" viewBox="0 0 24 24"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg><svg class="done" viewBox="0 0 24 24"><path d="M20 6 9 17l-5-5"/></svg>"#;

/// The answer lines Marius's replies open and close with, each drawn as its own coloured band.
/// The band's colour tells which it is, so its label is left out of the text.
const ANSWER_LINES: [(&str, &str); 4] = [("⟶ Next:", "next"), ("⟶ Waiting:", "waiting"), ("⟶ ", "short"), ("✓ Done:", "done")];
/// Addresses written bare in the text, linked as GitHub does; CommonMark links only `<https://…>`.
const BARE_SCHEMES: [&str; 2] = ["https://", "http://"];
/// Punctuation that ends the sentence rather than the address it follows.
const TRAILING_PUNCTUATION: [char; 10] = ['.', ',', ':', ';', '!', '?', '\'', '"', '*', '_'];
/// Brackets cut off an address's end only when it does not open them itself, as `(see https://a.b/c_(d))`.
const CLOSING_BRACKETS: [(char, char); 2] = [('(', ')'), ('[', ']')];
/// A task's statuses: `removed` takes it off the panel, for an entry that no longer applies.
const TASK_STATUSES: [&str; 3] = ["todo", "done", "removed"];

fn task_update(value: Value) -> Option<Value> {
    let id = value.get("id")?.as_str()?.trim();
    let title = value.get("title")?.as_str()?.trim();
    let status = value.get("status")?.as_str()?;
    let next = value.get("next").and_then(Value::as_str).map(str::trim).filter(|next| !next.is_empty());
    (!id.is_empty() && !title.is_empty() && TASK_STATUSES.contains(&status)).then(|| match next {
        Some(next) => json!({"id": id, "title": title, "status": status, "next": next}),
        None => json!({"id": id, "title": title, "status": status}),
    })
}

/// Agent Markdown as HTML the page can insert as is: raw HTML in the source comes out as text.
pub fn to_html(markdown: &str) -> String {
    render(markdown, None)
}

pub fn answer(markdown: &str) -> (String, Option<Vec<Value>>) {
    let mut tasks = None;
    let html = render(markdown, Some(&mut tasks));
    (html, tasks)
}

fn render(markdown: &str, mut tasks: Option<&mut Option<Vec<Value>>>) -> String {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut parser = Parser::new_ext(markdown, options).into_offset_iter();
    let mut events = Vec::new();
    while let Some((event, range)) = parser.next() {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let mut code = String::new();
                for (inner, _) in parser.by_ref() {
                    match inner {
                        Event::Text(text) => code.push_str(&text),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                let source = &markdown[range];
                if let Some(tasks) = tasks.as_deref_mut()
                    && matches!(&kind, CodeBlockKind::Fenced(language) if language.as_ref() == "session-tasks")
                {
                    let updates = tasks.get_or_insert_with(Vec::new);
                    if fence(source).1 && let Ok(parsed) = serde_json::from_str::<Vec<Value>>(&code) {
                        updates.extend(parsed.into_iter().filter_map(task_update));
                    }
                    continue;
                }
                events.push(Event::Html(code_block(&kind, &code, source).into()));
            }
            Event::Html(raw) | Event::InlineHtml(raw) => events.push(Event::Text(raw)),
            Event::Start(Tag::Link { link_type, dest_url, id, .. }) => events.push(Event::Start(Tag::Link { link_type, dest_url: safe_target(dest_url), title: "".into(), id })),
            Event::Start(Tag::Image { link_type, dest_url, id, .. }) => events.push(Event::Start(Tag::Image { link_type, dest_url: image_target(dest_url), title: "".into(), id })),
            other => events.push(other),
        }
    }
    mark_answer_lines(&mut events);
    let events = link_bare_urls(align_columns(number_tables(events)));
    let mut output = String::with_capacity(markdown.len() * 3 / 2);
    html::push_html(&mut output, events.into_iter());
    output
}

fn mark_answer_lines(events: &mut [Event<'_>]) {
    for index in 1..events.len() {
        if !matches!(events[index - 1], Event::Start(Tag::Paragraph)) {
            continue;
        }
        let Event::Text(text) = &events[index] else { continue };
        let Some((prefix, class)) = ANSWER_LINES.iter().find(|(prefix, _)| text.starts_with(prefix)) else { continue };
        let rest = text[prefix.len()..].trim_start().to_string();
        events[index] = Event::Text(rest.into());
        events[index - 1] = Event::Html(format!("<p class=\"answer {class}\">").into());
    }
}

/// Every bare address outside a link, an image's text and code becomes a link the page opens like the others.
fn link_bare_urls(events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    let mut linked = Vec::with_capacity(events.len());
    // Pulldown splits a text at escapes and entities, which can fall inside an address.
    let mut text = String::new();
    let mut inside_link = 0;
    for event in events {
        if let (Event::Text(piece), 0) = (&event, inside_link) {
            text.push_str(piece);
            continue;
        }
        push_linked(&mut linked, std::mem::take(&mut text));
        match event {
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => inside_link += 1,
            Event::End(TagEnd::Link | TagEnd::Image) => inside_link -= 1,
            _ => {}
        }
        linked.push(event);
    }
    push_linked(&mut linked, text);
    linked
}

fn push_linked(events: &mut Vec<Event<'_>>, text: String) {
    let mut rest = text.as_str();
    while let Some((start, end)) = bare_url(rest) {
        if start > 0 {
            events.push(Event::Text(rest[..start].to_owned().into()));
        }
        let url = &rest[start..end];
        events.push(Event::Start(Tag::Link { link_type: LinkType::Autolink, dest_url: url.to_owned().into(), title: "".into(), id: "".into() }));
        events.push(Event::Text(url.to_owned().into()));
        events.push(Event::End(TagEnd::Link));
        rest = &rest[end..];
    }
    if !rest.is_empty() {
        events.push(Event::Text(rest.to_owned().into()));
    }
}

/// The byte range of the first address in the text that is not glued to a word before it.
fn bare_url(text: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some((start, scheme)) = BARE_SCHEMES.iter().filter_map(|scheme| text[from..].find(scheme).map(|at| (from + at, scheme.len()))).min() {
        let glued = text[..start].chars().next_back().is_some_and(char::is_alphanumeric);
        let tail = &text[start..];
        let end = start + address_end(&tail[..tail.find(|letter: char| letter.is_whitespace() || matches!(letter, '<' | '>' | '"' | '`')).unwrap_or(tail.len())]);
        if !glued && end > start + scheme {
            return Some((start, end));
        }
        from = start + scheme;
    }
    None
}

fn address_end(mut url: &str) -> usize {
    loop {
        let before = url.len();
        url = url.trim_end_matches(TRAILING_PUNCTUATION);
        if let Some((open, close)) = CLOSING_BRACKETS.iter().find(|(_, close)| url.ends_with(*close))
            && url.matches(*close).count() > url.matches(*open).count()
        {
            url = &url[..url.len() - close.len_utf8()];
        }
        if url.len() == before {
            return url.len();
        }
    }
}

/// Each table in its card, its rows numbered so Marius can answer "row 3", as Swift's `numberedTable`; a table whose
/// first header is already `#` keeps its own numbers.
fn number_tables(events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    let mut numbered = Vec::with_capacity(events.len());
    let mut own_numbers = false;
    let mut row = 0;
    let mut events = events.into_iter().peekable();
    while let Some(event) = events.next() {
        match event {
            Event::Start(Tag::Table(_)) => {
                numbered.push(Event::Html("<div class=\"table\">".into()));
                numbered.push(event);
                row = 0;
                own_numbers = false;
            }
            Event::End(TagEnd::Table) => {
                numbered.push(event);
                numbered.push(Event::Html("</div>".into()));
            }
            Event::Start(Tag::TableHead) => {
                numbered.push(event);
                if let Some(Event::Start(Tag::TableCell)) = events.peek() {
                    numbered.push(events.next().expect("peeked"));
                    let first: Vec<Event<'_>> = std::iter::from_fn(|| events.next_if(|next| !matches!(next, Event::End(TagEnd::TableCell)))).collect();
                    own_numbers = matches!(first.as_slice(), [Event::Text(text)] if text.trim() == "#");
                    if !own_numbers {
                        let cell = numbered.pop().expect("the first cell");
                        numbered.push(Event::Html("<th class=\"number\">#</th>".into()));
                        numbered.push(cell);
                    }
                    numbered.extend(first);
                }
            }
            Event::Start(Tag::TableRow) => {
                numbered.push(event);
                row += 1;
                if !own_numbers {
                    numbered.push(Event::Html(format!("<td class=\"number\">{row}</td>").into()));
                }
            }
            other => numbered.push(other),
        }
    }
    numbered
}

/// Letters a unit after a figure may have ("19 min", "91 GB") for its column to still read as numbers.
const MAX_UNIT_LETTERS: usize = 5;
const PLACEHOLDER_CELLS: [&str; 7] = ["", "-", "\u{2013}", "\u{2014}", "?", "n/a", "\u{2026}"];

/// Names left, numbers right: a column whose body cells are all figures is right-aligned unless the markdown sets its
/// own alignment. Alignment goes through classes because the page's policy refuses pulldown's inline `style`.
fn align_columns(events: Vec<Event<'_>>) -> Vec<Event<'_>> {
    let mut tables = table_alignments(&events).into_iter();
    let mut aligns: Vec<Alignment> = Vec::new();
    let (mut in_head, mut column) = (false, 0);
    let mut aligned = Vec::with_capacity(events.len());
    for event in events {
        match event {
            Event::Start(Tag::Table(declared)) => {
                aligns = tables.next().unwrap_or_default();
                aligned.push(Event::Start(Tag::Table(vec![Alignment::None; declared.len()])));
            }
            Event::Start(Tag::TableHead) | Event::Start(Tag::TableRow) => {
                in_head = matches!(event, Event::Start(Tag::TableHead));
                column = 0;
                aligned.push(event);
            }
            Event::Start(Tag::TableCell) => {
                let tag = if in_head { "th" } else { "td" };
                let class = match aligns.get(column) {
                    Some(Alignment::Right) => " class=\"right\"",
                    Some(Alignment::Center) => " class=\"center\"",
                    _ => "",
                };
                aligned.push(Event::Html(format!("<{tag}{class}>").into()));
                column += 1;
            }
            other => aligned.push(other),
        }
    }
    aligned
}

/// Each table's alignment per column, in order: the declared one, or right for a column of figures.
fn table_alignments(events: &[Event<'_>]) -> Vec<Vec<Alignment>> {
    let mut tables = Vec::new();
    let mut cells: Vec<Vec<String>> = Vec::new();
    let mut declared: &[Alignment] = &[];
    let (mut in_head, mut column) = (false, 0);
    for event in events {
        match event {
            Event::Start(Tag::Table(aligns)) => {
                declared = aligns;
                cells = vec![Vec::new(); aligns.len()];
            }
            Event::Start(Tag::TableHead) => in_head = true,
            Event::End(TagEnd::TableHead) => in_head = false,
            Event::Start(Tag::TableRow) => column = 0,
            Event::Start(Tag::TableCell) if !in_head => cells.get_mut(column).into_iter().for_each(|cells| cells.push(String::new())),
            Event::End(TagEnd::TableCell) => column += 1,
            Event::Text(text) | Event::Code(text) if !in_head => {
                if let Some(cell) = cells.get_mut(column).and_then(|cells| cells.last_mut()) {
                    cell.push_str(text);
                }
            }
            Event::End(TagEnd::Table) => tables.push(
                declared
                    .iter()
                    .zip(&cells)
                    .map(|(align, cells)| match align {
                        Alignment::None if is_number_column(cells) => Alignment::Right,
                        other => *other,
                    })
                    .collect(),
            ),
            _ => {}
        }
    }
    tables
}

fn is_number_column(cells: &[String]) -> bool {
    let filled: Vec<&str> = cells.iter().map(|cell| cell.trim()).filter(|cell| !PLACEHOLDER_CELLS.contains(&cell.to_lowercase().as_str())).collect();
    !filled.is_empty() && filled.iter().all(|cell| is_number(cell))
}

/// A figure, signed or not, with an optional currency before and a short unit after: "1,200", "-3.5%", "$40", "19 min".
fn is_number(cell: &str) -> bool {
    let cell = cell.trim_start_matches(['~', '\u{2248}', '<', '>', '+', '-', '\u{2212}', '$', '\u{20ac}', '\u{a3}']);
    let figure_end = cell.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | ' ' | '\'' | '\u{a0}' | '\u{202f}'))).unwrap_or(cell.len());
    let (figure, unit) = cell.split_at(figure_end);
    let unit = unit.trim();
    figure.starts_with(|c: char| c.is_ascii_digit())
        && (["", "%", "\u{d7}", "\u{20ac}", "$"].contains(&unit) || (unit.chars().count() <= MAX_UNIT_LETTERS && unit.chars().all(char::is_alphabetic)))
}

fn code_block(kind: &CodeBlockKind<'_>, code: &str, source: &str) -> String {
    let info = match kind {
        CodeBlockKind::Fenced(info) => info.as_ref(),
        CodeBlockKind::Indented => "",
    };
    let tags: Vec<String> = info.split_whitespace().map(str::to_lowercase).collect();
    let language = info.split_whitespace().next().unwrap_or_default();
    let (fence, closed) = fence(source);
    if tags.first().map(String::as_str) == Some("chart") {
        if !closed {
            return String::new();
        }
        let id = if tags.get(1).is_some_and(|tag| tag == "file") {
            let id = code.trim();
            if !assets::is_chart_file_id(id) {
                return "<p>Invalid chart reference.</p>".to_owned();
            }
            format!("file/{id}")
        } else {
            assets::chart(code)
        };
        return format!("<iframe sandbox=\"allow-scripts\" src=\"vcx://chart/{id}\" title=\"Embedded content\"></iframe>");
    }
    if tags.first().map(String::as_str) == Some(DRAFT_TAG) && closed {
        return draft_block(info, code);
    }
    let markdown = matches!(kind, CodeBlockKind::Fenced(_)) && (MARKDOWN_LANGUAGES.contains(&tags.first().map(String::as_str).unwrap_or_default()) || fence > PLAIN_FENCE);
    let label = match (language.is_empty(), markdown) {
        (false, _) => escape(language),
        (true, true) => "Markdown".to_owned(),
        (true, false) => "Code".to_owned(),
    };
    let head = format!("<figcaption><span class=\"language\">{label}</span><button type=\"button\" class=\"copy b b-ghost icon sm\" aria-label=\"Copy code\">{COPY_ICONS}</button></figcaption>");
    if markdown {
        return format!("<figure class=\"code markdown\">{head}<div class=\"prose\">{}</div><pre class=\"source\" hidden><code>{}</code></pre></figure>", to_html(code), escape(code));
    }
    let class = if language.is_empty() { String::new() } else { format!(" class=\"language-{}\"", escape(language)) };
    format!("<figure class=\"code\">{head}<pre><code{class}>{}</code></pre></figure>", escape(code))
}

/// A text for a person (```` ```draft Ping Mat to="Matthieu Therond" via=teams ````): a code block the page's
/// `draft.js` turns into an editable sheet with Send, its recipient in data attributes.
fn draft_block(info: &str, code: &str) -> String {
    let mut title = Vec::new();
    let mut fields = Vec::new();
    for word in info_words(info).into_iter().skip(1) {
        match word.split_once('=') {
            Some((key, value)) if DRAFT_FIELDS.contains(&key.to_lowercase().as_str()) => fields.push((key.to_lowercase(), value.to_owned())),
            _ => title.push(word),
        }
    }
    let named = fields.iter().find(|(key, _)| key == "title").map(|(_, value)| value.clone());
    let title = named.unwrap_or_else(|| title.join(" "));
    let title = if title.trim().is_empty() { DRAFT_DEFAULT_TITLE.to_owned() } else { title.trim().to_owned() };
    let data: String = fields.iter().filter(|(key, _)| key != "title").map(|(key, value)| format!(" data-{key}=\"{}\"", escape(value))).collect();
    let head = format!("<figcaption><span class=\"language\">{}</span><button type=\"button\" class=\"copy b b-ghost icon sm\" aria-label=\"Copy draft\">{COPY_ICONS}</button></figcaption>", escape(&title));
    format!("<figure class=\"code draft\" data-title=\"{}\"{data}>{head}<pre><code>{}</code></pre></figure>", escape(&title), escape(code.trim_end_matches('\n')))
}

/// A fence's info string split on spaces, a quoted part (`to="Matthieu Therond"`) kept whole without its quotes.
fn info_words(info: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    for letter in info.chars() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (Some(_), _) => word.push(letter),
            (None, '"' | '\'') => quote = Some(letter),
            (None, _) if letter.is_whitespace() => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, _) => word.push(letter),
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// The length of the block's opening fence and whether a fence closes it.
fn fence(source: &str) -> (usize, bool) {
    let mut lines = source.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(first) = lines.next() else { return (0, false) };
    let Some(mark) = first.chars().next().filter(|mark| matches!(mark, '`' | '~')) else { return (0, true) };
    let length = first.chars().take_while(|letter| *letter == mark).count();
    let closed = lines.last().is_some_and(|last| last.chars().all(|letter| letter == mark) && last.chars().count() >= length);
    (length, closed)
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() + text.len() / 8);
    for letter in text.chars() {
        match letter {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn safe_target(target: CowStr<'_>) -> CowStr<'_> {
    let lowered = target.trim_start().to_ascii_lowercase();
    let has_scheme = lowered.split(['/', '?', '#']).next().is_some_and(|head| head.contains(':'));
    if !has_scheme || SAFE_SCHEMES.iter().any(|scheme| lowered.starts_with(scheme)) { target } else { CowStr::Borrowed(BLOCKED_TARGET) }
}

fn image_target(target: CowStr<'_>) -> CowStr<'_> {
    match local_image(&target) {
        Some(path) => format!("vcx://image/{}", assets::image(&path)).into(),
        None => safe_target(target),
    }
}

/// A `file://` address or an absolute path naming an existing picture file; the page cannot load either by itself.
fn local_image(target: &str) -> Option<String> {
    let path = match target.strip_prefix("file://") {
        Some(rest) => percent_decoded(rest)?,
        None => target.to_owned(),
    };
    let extension = Path::new(&path).extension()?.to_str()?.to_ascii_lowercase();
    (path.starts_with('/') && IMAGE_EXTENSIONS.contains(&extension.as_str()) && Path::new(&path).is_file()).then_some(path)
}

fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_a_draft_fence_with_its_title_and_recipient() {
        let html = to_html("```draft Ping Mat to=\"Matthieu Therond\" via=teams\nsalut <3\n```\n");

        assert!(html.contains("<figure class=\"code draft\" data-title=\"Ping Mat\" data-to=\"Matthieu Therond\" data-via=\"teams\">"), "{html}");
        assert!(html.contains("<span class=\"language\">Ping Mat</span>"), "{html}");
        assert!(html.contains("<pre><code>salut &lt;3</code></pre>"), "{html}");
    }

    #[test]
    fn keeps_a_mail_drafts_subject_and_box() {
        let html = to_html("```draft Mail to HR to=\"rh@s14.com\" via=gmail subject=\"RIB de mars\" from=me@gmail.com\nbonjour\n```\n");

        assert!(html.contains("data-title=\"Mail to HR\" data-to=\"rh@s14.com\" data-via=\"gmail\" data-subject=\"RIB de mars\" data-from=\"me@gmail.com\">"), "{html}");
    }

    #[test]
    fn leaves_a_draft_still_being_written_as_plain_code() {
        let html = to_html("```draft Ping Mat to=Mat\nsalut");

        assert!(!html.contains("class=\"code draft\""), "{html}");
    }

    #[test]
    fn renders_a_table_and_a_code_block() {
        let html = to_html("| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet x = 1;\n```\n");

        assert!(html.contains("<div class=\"table\"><table>"), "{html}");
        assert!(html.contains("<th class=\"number\">#</th><th class=\"right\">a</th>"), "{html}");
        assert!(html.contains("<tr><td class=\"number\">1</td><td class=\"right\">1</td>"), "{html}");
        assert!(html.contains("<code class=\"language-rust\">let x = 1;"), "{html}");
    }

    #[test]
    fn right_aligns_a_column_of_figures_and_leaves_names_left() {
        let html = to_html("| name | size | runs |\n|---|---|---|\n| qwen | 91 GB | 1,200 |\n| fp8 | - | 40% |\n");

        assert!(html.contains("<th>name</th><th class=\"right\">size</th><th class=\"right\">runs</th>"), "{html}");
        assert!(html.contains("<td>qwen</td><td class=\"right\">91 GB</td><td class=\"right\">1,200</td>"), "{html}");
        assert!(!html.contains("style="), "{html}");
    }

    #[test]
    fn keeps_a_column_left_when_one_cell_is_not_a_figure() {
        let html = to_html("| when | commit |\n|---|---|\n| 12 | 0f660ab |\n| soon | 57fb8a2 |\n");

        assert!(html.contains("<th>when</th><th>commit</th>"), "{html}");
    }

    #[test]
    fn keeps_the_alignment_the_markdown_declares() {
        let html = to_html("| a | b |\n|:-:|:--|\n| x | 3 |\n");

        assert!(html.contains("<td class=\"center\">x</td><td>3</td>"), "{html}");
    }

    #[test]
    fn keeps_the_row_numbers_of_a_table_that_already_has_them() {
        let html = to_html("| # | a |\n|---|---|\n| 7 | x |\n");

        assert!(!html.contains("class=\"number\""), "{html}");
        assert!(html.contains("<th class=\"right\">#</th><th>a</th>"), "{html}");
    }

    #[test]
    fn shows_raw_html_as_text_instead_of_running_it() {
        let html = to_html("before <script>alert(1)</script> after\n\n<img src=x onerror=alert(1)>\n");

        assert!(!html.contains("<script>"), "{html}");
        assert!(!html.contains("<img"), "{html}");
        assert!(html.contains("&lt;script&gt;"), "{html}");
    }

    #[test]
    fn cuts_a_javascript_link_target() {
        let html = to_html("[click](javascript:alert(1)) and [ok](https://example.com/a?b=1)");

        assert!(!html.contains("javascript:"), "{html}");
        assert!(html.contains("href=\"https://example.com/a?b=1\""), "{html}");
    }

    #[test]
    fn keeps_a_local_path_link() {
        let html = to_html("[notes](/Users/me/notes.md) [rel](docs/a.md#top)");

        assert!(html.contains("href=\"/Users/me/notes.md\""), "{html}");
        assert!(html.contains("href=\"docs/a.md#top\""), "{html}");
    }

    #[test]
    fn gives_a_code_block_its_language_and_a_copy_button() {
        let html = to_html("```sh\necho \"<hi>\"\n```\n\n    indented\n");

        assert!(html.contains("<span class=\"language\">sh</span><button type=\"button\" class=\"copy b b-ghost icon sm\""), "{html}");
        assert!(html.contains("<code class=\"language-sh\">echo &quot;&lt;hi&gt;&quot;\n</code>"), "{html}");
        assert!(html.contains("<span class=\"language\">Code</span>"), "{html}");
    }

    #[test]
    fn draws_a_long_fence_as_formatted_markdown_holding_its_nested_fences() {
        let html = to_html("````\n# Title\n\n```js\nx()\n```\n````\n");

        assert!(html.contains("<figure class=\"code markdown\">"), "{html}");
        assert!(html.contains("<h1>Title</h1>"), "{html}");
        assert!(html.contains("<code class=\"language-js\">x()"), "{html}");
    }

    #[test]
    fn renders_a_legacy_pinned_chart_as_an_inline_sandboxed_frame() {
        let html = to_html("```chart pin\n<p>chart</p>\n```\n");

        let id = assets::chart("<p>chart</p>\n");
        assert_eq!(html, format!("<iframe sandbox=\"allow-scripts\" src=\"vcx://chart/{id}\" title=\"Embedded content\"></iframe>"));
    }

    #[test]
    fn waits_for_a_closed_chart_before_rendering_it() {
        let html = to_html("Before\n\n```chart\n<p>half");

        assert_eq!(html, "<p>Before</p>\n");
    }

    #[test]
    fn serves_a_local_picture_of_an_answer_by_a_registered_name_and_refuses_other_files() {
        let folder = std::env::temp_dir().join(format!("vcx-markdown-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let picture = folder.join("a shot.png");
        let notes = folder.join("notes.txt");
        std::fs::write(&picture, b"png").unwrap();
        std::fs::write(&notes, b"text").unwrap();
        let path = picture.to_str().unwrap();
        let source = format!("![by url](file://{}) ![by path](<{path}>) ![text](file://{}) ![gone]({})", path.replace(' ', "%20"), notes.display(), folder.join("gone.png").display());

        let html = to_html(&source);

        let served = format!("src=\"vcx://image/{}\"", assets::image(path));
        assert_eq!(html.matches(&served).count(), 2, "{html}");
        assert_eq!(html.matches("vcx://image/").count(), 2, "{html}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn marks_the_answer_lines_with_their_band() {
        let html = to_html("⟶ It works.\n\nDetails.\n\n✓ Done: shipped.\n\n⟶ Next: ship it?\n\n⟶ Waiting: the agent's report.");

        assert!(html.contains("<p class=\"answer short\">It works.</p>"), "{html}");
        assert!(html.contains("<p class=\"answer done\">shipped.</p>"), "{html}");
        assert!(html.contains("<p class=\"answer next\">ship it?</p>"), "{html}");
        assert!(html.contains("<p class=\"answer waiting\">the agent's report.</p>"), "{html}");
        assert!(html.contains("<p>Details.</p>"), "{html}");
    }

    #[test]
    fn links_every_bare_address_and_leaves_code_and_written_links_alone() {
        let markdown = "⟶ Next: can you open https://login.tailscale.com/a/gb2e (on your phone), log in?\n\n- see (https://a.b/c_(d)), then http://x.y/z.\n- `https://code.only` [named](https://named.link) <https://angle.link> xhttps://glued.no\n\n✓ Done: https://done.link/a?b=1&c=2";

        let html = to_html(markdown);

        assert!(html.contains("<p class=\"answer next\">can you open <a href=\"https://login.tailscale.com/a/gb2e\">https://login.tailscale.com/a/gb2e</a> (on your phone)"), "{html}");
        assert!(html.contains("see (<a href=\"https://a.b/c_(d)\">https://a.b/c_(d)</a>), then <a href=\"http://x.y/z\">http://x.y/z</a>.</li>"), "{html}");
        assert!(html.contains("<code>https://code.only</code>"), "{html}");
        assert!(html.contains("<a href=\"https://named.link\">named</a>") && html.contains("<a href=\"https://angle.link\">https://angle.link</a>"), "{html}");
        assert!(html.contains("xhttps://glued.no") && !html.contains("href=\"https://glued.no"), "{html}");
        assert!(html.contains("<p class=\"answer done\"><a href=\"https://done.link/a?b=1&amp;c=2\">https://done.link/a?b=1&amp;c=2</a></p>"), "{html}");
    }
}
