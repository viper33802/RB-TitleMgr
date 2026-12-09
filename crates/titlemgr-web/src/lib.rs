//! RB TitleManager's web front end, embedded: the same build the desktop app shows, for a host
//! that serves it next to `titlemgr-http`. Asset paths in the build are relative, so it works
//! under any mount point (the page's URL must end in `/`, e.g. `/titlemgr/`).

include!(concat!(env!("OUT_DIR"), "/files.rs"));

/// An embedded file.
#[derive(Debug, Clone, Copy)]
pub struct File {
    pub path: &'static str,
    pub bytes: &'static [u8],
    pub mime: &'static str,
}

/// The file at `path` (relative to the mount point; empty or `/` is `index.html`).
pub fn get(path: &str) -> Option<File> {
    let path = path.trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    FILES.iter().find(|(p, _)| *p == path).map(|(p, b)| File { path: p, bytes: b, mime: mime(p) })
}

/// Whether a front-end build was embedded (it is not when the crate was built before
/// `npm run build`).
pub fn is_built() -> bool {
    get("index.html").is_some()
}

/// Paths of all embedded files.
pub fn paths() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(p, _)| *p)
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn index_is_the_root() {
        if super::is_built() {
            assert_eq!(super::get("/").unwrap().path, "index.html");
            assert!(super::get("").unwrap().mime.starts_with("text/html"));
        }
        assert!(super::get("no-such-file.txt").is_none());
    }
}
