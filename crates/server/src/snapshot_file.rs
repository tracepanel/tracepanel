//! A trace as one HTML file to share: the console's script and stylesheet (its fonts inside) and the trace's
//! snapshot (`Reader::snapshot`), each gzipped and base64 in a script tag a small loader unpacks. Nothing in it loads
//! from anywhere: it opens in any browser, with no agent and no network, and the console in it reads the snapshot
//! (`readSnapshot` in `ui/packages/ui/src/snapshot.ts`). The one builder: the console's Share asks for it
//! (`POST api/snapshot/{id}`), the MCP server's `report` calls it. The same page without a snapshot is the MCP
//! server's trace viewer (`viewer_page`): a chat host shows it, and it asks the server for the snapshot.

use crate::Assets;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::Value;
use std::io::Write;
use tracepanel_store_local::Reader;

/// Where the console finds the snapshot it was opened from (`readSnapshot`).
const GLOBAL: &str = "__TRACEPANEL_SNAPSHOT__";

/// What tells the console it is an MCP App, the trace viewer a chat host shows (`readMcpApp`).
const MCP_APP: &str = "__TRACEPANEL_MCP_APP__";

/// The loader: unpacks the data, the stylesheet and the script, puts the data where the console finds it, then runs
/// the console. The script runs inline, not from a blob: URL, which a chat host's CSP for MCP Apps blocks.
const LOADER: &str = r#"const unpack = (text) =>
  new Response(
    new Blob([Uint8Array.from(atob(text), (char) => char.charCodeAt(0))]).stream().pipeThrough(new DecompressionStream("gzip")),
  ).text();
const packed = JSON.parse(document.getElementById("tracepanel-snapshot").textContent);
const [data, css, js] = await Promise.all([packed.data ? unpack(packed.data) : null, unpack(packed.css), unpack(packed.js)]);
if (data === null) window.${MCP_APP} = true;
else window.${GLOBAL} = JSON.parse(data);
const style = document.createElement("style");
style.textContent = css;
document.head.append(style);
const script = document.createElement("script");
script.type = "module";
script.textContent = js;
document.head.append(script);"#;

/// The page's ground until the loader has unpacked the stylesheet: each theme's --tp-bg (styles.css), at zero
/// specificity, so the stylesheet wins.
const GROUND: &str = r#":where(:root) { color-scheme: dark; background: #0a0c11; }
:where(:root[data-theme="light"]) { color-scheme: light; background: #fff; }"#;

/// The theme before the first paint, as the console's theme.ts sets it in a snapshot: the choice stored by its
/// switch, else the OS's. Storage blocked (a file opened in a locked-down browser): the OS's.
const THEME_SCRIPT: &str = r#"<script>(() => {
  let choice = null;
  try {
    choice = localStorage.getItem("tracepanel:theme");
  } catch {}
  const os = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  document.documentElement.dataset.theme = choice === "light" || choice === "dark" ? choice : os;
})();</script>"#;

fn asset(path: &str) -> Result<Vec<u8>, String> {
    Assets::get(path)
        .map(|file| file.data.into_owned())
        .ok_or_else(|| format!("the console's {path} is missing from this build"))
}

fn text_asset(path: &str) -> Result<String, String> {
    String::from_utf8(asset(path)?).map_err(|error| format!("{path}: {error}"))
}

/// Text gzipped, as base64.
fn packed(bytes: &[u8]) -> Result<String, String> {
    let mut zipped = GzEncoder::new(Vec::new(), Compression::best());
    zipped.write_all(bytes).map_err(|error| error.to_string())?;
    Ok(STANDARD.encode(zipped.finish().map_err(|error| error.to_string())?))
}

/// The stylesheet with what it loads (the fonts) inside it, as data URLs.
fn inline_styles(mut css: String) -> Result<String, String> {
    let mut urls: Vec<String> = Vec::new();
    for (at, _) in css.match_indices("url(") {
        let rest = &css[at + 4..];
        let Some(end) = rest.find(')') else { continue };
        let url = rest[..end].trim_matches(['\'', '"']);
        if !url.is_empty() && !url.starts_with("data:") && !urls.iter().any(|seen| seen == url) {
            urls.push(url.to_owned());
        }
    }
    for url in urls {
        let path = url.trim_start_matches("./");
        let path = path.split(['?', '#']).next().unwrap_or(path);
        let kind = mime_guess::from_path(path).first_or_octet_stream();
        let data = format!("data:{kind};base64,{}", STANDARD.encode(asset(path)?));
        css = css.replace(&url, &data);
    }
    Ok(css)
}

/// The stylesheet without its fonts, which fall back to the system's: a chat host's default CSP for MCP Apps
/// loads no fonts, data: URLs included.
fn without_fonts(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(at) = rest.find("@font-face") {
        out.push_str(&rest[..at]);
        rest = rest[at..].find('}').map_or("", |end| &rest[at + end + 1..]);
    }
    out.push_str(rest);
    out
}

/// The value of `attribute` in the first tag of `page` that starts with `tag`, e.g. the icon's `href`.
fn attribute<'a>(page: &'a str, tag: &str, attribute: &str) -> Option<&'a str> {
    let start = page.find(tag)?;
    let element = &page[start..start + page[start..].find('>')?];
    let at = element.find(&format!("{attribute}=\""))? + attribute.len() + 2;
    Some(&element[at..at + element[at..].find('"')?])
}

fn escape_html(text: &str) -> String {
    text.chars()
        .map(|char| match char {
            '&' | '<' | '>' | '"' => format!("&#{};", char as u32),
            char => char.to_string(),
        })
        .collect()
}

/// The console as one HTML file with `snapshot` (as `Reader::snapshot` makes it) inside, titled `title`; with none,
/// the MCP App that asks its server for one.
fn page(snapshot: Option<&Value>, title: &str) -> Result<String, String> {
    let index = text_asset("index.html")?;
    let icon = attribute(&index, "<link rel=\"icon\"", "href").unwrap_or("");
    let css = text_asset("tracepanel.min.css")?;
    let css = match snapshot {
        Some(_) => inline_styles(css)?,
        None => without_fonts(&css),
    };
    let js = asset("tracepanel.min.js")?;
    let data = match snapshot {
        Some(snapshot) => Value::String(packed(
            &serde_json::to_vec(snapshot).map_err(|error| error.to_string())?,
        )?),
        None => Value::Null,
    };
    // Base64 only: nothing in it can end the script tag it sits in.
    let parts = serde_json::json!({
        "data": data,
        "css": packed(css.as_bytes())?,
        "js": packed(&js)?,
    });
    let link = if icon.is_empty() {
        String::new()
    } else {
        format!("<link rel=\"icon\" href=\"{}\" />", escape_html(icon))
    };
    let loader = LOADER
        .replace("${GLOBAL}", GLOBAL)
        .replace("${MCP_APP}", MCP_APP);
    Ok(format!(
        r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1.0" />
    <title>{title}</title>
    {link}
    {THEME_SCRIPT}
    <style>{GROUND}</style>
    <script type="application/json" id="tracepanel-snapshot">{parts}</script>
    <script type="module">{loader}</script>
  </head>
  <body>
    <div id="root"></div>
  </body>
</html>
"#,
        title = escape_html(title),
    ))
}

/// A trace's snapshot (`Reader::snapshot`): its chain with other projects' traces (their agents' consoles asked, this
/// agent's own console `console` left out). None when the trace isn't stored.
pub fn snapshot_data(
    reader: &Reader,
    id: &str,
    values: bool,
    console: Option<&str>,
) -> Result<Option<Value>, String> {
    let remote = |owner: &str| match console {
        Some(console) => crate::neighbours_served(reader, owner, console),
        None => Ok(Vec::new()),
    };
    reader
        .snapshot(id, values, &remote)
        .map_err(|error| format!("the store can't be read: {error}"))
}

/// A trace's snapshot as one HTML file (`snapshot_data`), with the query plans the console fetched for it (`plans`,
/// by `<trace id>/<span id>`, kept with `values` only: EXPLAIN runs on the values). None when the trace isn't stored.
pub fn snapshot_file(
    reader: &Reader,
    id: &str,
    values: bool,
    plans: Option<&Value>,
    console: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(mut snapshot) = snapshot_data(reader, id, values, console)? else {
        return Ok(None);
    };
    if values && let Some(plans) = plans.filter(|plans| plans.is_object()) {
        snapshot["plans"] = plans.clone();
    }
    let name = snapshot["traces"][id]["name"].as_str().unwrap_or("trace");
    page(Some(&snapshot), &format!("{name} · Tracepanel snapshot")).map(Some)
}

/// The MCP server's trace viewer (an MCP App): the console with no snapshot inside. A chat host shows it with a tool's
/// result, and it asks the server for the traces' snapshots (`snapshot_data`) through the host.
pub fn viewer_page() -> Result<String, String> {
    page(None, "Tracepanel")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;
    use std::io::Read;

    fn unpack(text: &str) -> String {
        let mut out = String::new();
        GzDecoder::new(&STANDARD.decode(text).unwrap()[..])
            .read_to_string(&mut out)
            .unwrap();
        out
    }

    #[test]
    fn a_snapshot_file_holds_everything_it_needs() {
        let snapshot = serde_json::json!({"format": 1, "root": "A", "traces": {}});

        let file = page(Some(&snapshot), "GET /a<b> · Tracepanel snapshot").unwrap();

        assert!(file.contains("<title>GET /a&#60;b&#62; · Tracepanel snapshot</title>"));
        let start = file.find("id=\"tracepanel-snapshot\">").unwrap() + 25;
        let end = start + file[start..].find("</script>").unwrap();
        let parts: Value = serde_json::from_str(&file[start..end]).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&unpack(parts["data"].as_str().unwrap())).unwrap(),
            snapshot
        );
        assert_eq!(
            unpack(parts["js"].as_str().unwrap()),
            text_asset("tracepanel.min.js").unwrap()
        );
        let css = unpack(parts["css"].as_str().unwrap());
        assert!(css.contains("url(data:font/woff2;base64,"));
        assert!(!css.contains("url(./"), "every font inside");
        // Nothing the page loads comes from elsewhere: no src, href or url() but data URLs.
        for loaded in ["src=\"", "href=\"", "url("] {
            for (at, _) in file.match_indices(loaded) {
                assert!(
                    file[at + loaded.len()..].starts_with("data:"),
                    "{}",
                    &file[at..at + 60]
                );
            }
        }
    }

    #[test]
    fn the_viewer_is_the_console_without_a_snapshot_or_fonts() {
        let file = viewer_page().unwrap();

        assert!(file.contains("<title>Tracepanel</title>"));
        let start = file.find("id=\"tracepanel-snapshot\">").unwrap() + 25;
        let end = start + file[start..].find("</script>").unwrap();
        let parts: Value = serde_json::from_str(&file[start..end]).unwrap();
        assert_eq!(parts["data"], Value::Null);
        assert_eq!(
            unpack(parts["js"].as_str().unwrap()),
            text_asset("tracepanel.min.js").unwrap()
        );
        let css = unpack(parts["css"].as_str().unwrap());
        assert!(!css.contains("@font-face"));
        assert!(css.contains("--tp-bg"), "the rest of the stylesheet stays");
        // A chat host's CSP: inline scripts, nothing loaded, no blob: scripts.
        assert!(file.contains("window.__TRACEPANEL_MCP_APP__ = true"));
        assert!(!file.contains("blob:") && !file.contains("import("));
        for loaded in ["src=\"", "href=\"", "url("] {
            for (at, _) in file.match_indices(loaded) {
                assert!(
                    file[at + loaded.len()..].starts_with("data:"),
                    "{}",
                    &file[at..at + 60]
                );
            }
        }
    }
}
