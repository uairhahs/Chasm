//! snapper's `<snapshot dir>/<num>/info.xml`.

/// What Chasm shows of a snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub num: u32,
    /// `YYYY-MM-DD HH:MM:SS`, UTC.
    pub date: String,
    pub description: String,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&format!("</{name}>"))? + start;
    Some(&xml[start..end])
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Read `info.xml`; `None` without a number or date.
#[must_use]
pub fn parse(xml: &str) -> Option<Info> {
    let num = tag(xml, "num")?.trim().parse().ok()?;
    let date = unescape(tag(xml, "date")?.trim());
    let description = tag(xml, "description").map_or_else(String::new, |d| {
        unescape(d).split_whitespace().collect::<Vec<_>>().join(" ")
    });
    Some(Info {
        num,
        date,
        description,
    })
}
