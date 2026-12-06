//! A snapshot as one HTML file, as the console's Share downloads it (`snapshotFile` in
//! `ui/packages/ui/src/snapshot.ts`): the console's script and stylesheet (its fonts inside) and the snapshot, each
//! gzipped and base64 in a script tag a small loader unpacks. Nothing in it loads from anywhere: it opens in any
//! browser, with no agent and no network. The browser builds it from the page it runs in; the agent (the MCP server's
//! `report`) from the UI it embeds, the same files.

use crate::Assets;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::write::GzEncoder;
use serde_json::Value;
use std::io::Write;

/// Where the console finds the snapshot it was opened from (`readSnapshot`).
const GLOBAL: &str = "__TRACEPANEL_SNAPSHOT__";

/// The loader (snapshot.ts's `LOADER`): unpacks the data, the stylesheet and the script, puts the data where the
/// console finds it, then runs the console.
const LOADER: &str = r#"const unpack = (text) =>
  new Response(
    new Blob([Uint8Array.from(atob(text), (char) => char.charCodeAt(0))]).stream().pipeThrough(new DecompressionStream("gzip")),
  ).text();
const packed = JSON.parse(document.getElementById("tracepanel-snapshot").textContent);
const [data, css, js] = await Promise.all([unpack(packed.data), unpack(packed.css), unpack(packed.js)]);
window.${GLOBAL} = JSON.parse(data);
const style = document.createElement("style");
style.textContent = css;
document.head.append(style);
await import(URL.createObjectURL(new Blob([js], { type: "text/javascript" })));"#;

/// The page's ground until the stylesheet is unpacked (snapshot.ts's `GROUND`).
const GROUND: &str = r#":where(:root) { color-scheme: dark; background: #0a0c11; }
:where(:root[data-theme="light"]) { color-scheme: light; background: #fff; }"#;

/// The theme before the first paint (snapshot.ts's `THEME_SCRIPT`): the stored choice, else the OS's.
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

/// The console as one HTML file with `snapshot` (as `Reader::snapshot` makes it) inside, titled `title`.
pub fn snapshot_file(snapshot: &Value, title: &str) -> Result<String, String> {
    let index = text_asset("index.html")?;
    let icon = attribute(&index, "<link rel=\"icon\"", "href").unwrap_or("");
    let css = inline_styles(text_asset("tracepanel.min.css")?)?;
    let js = asset("tracepanel.min.js")?;
    let data = serde_json::to_vec(snapshot).map_err(|error| error.to_string())?;
    // Base64 only: nothing in it can end the script tag it sits in.
    let parts = serde_json::json!({
        "data": packed(&data)?,
        "css": packed(css.as_bytes())?,
        "js": packed(&js)?,
    });
    let link = if icon.is_empty() {
        String::new()
    } else {
        format!("<link rel=\"icon\" href=\"{}\" />", escape_html(icon))
    };
    let loader = LOADER.replace("${GLOBAL}", GLOBAL);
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
    fn the_file_is_the_one_the_console_downloads() {
        // The browser's twin: the same loader, ground and theme script, so the file opens the same way.
        let twin = include_str!("../../../ui/packages/ui/src/snapshot.ts");
        for part in [LOADER, GROUND, THEME_SCRIPT] {
            assert!(twin.contains(part), "snapshot.ts no longer has:\n{part}");
        }
        assert!(twin.contains(&format!("const GLOBAL = \"{GLOBAL}\";")));
    }

    #[test]
    fn a_snapshot_file_holds_everything_it_needs() {
        let snapshot = serde_json::json!({"format": 1, "root": "A", "traces": {}});

        let file = snapshot_file(&snapshot, "GET /a<b> · Tracepanel snapshot").unwrap();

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
}
