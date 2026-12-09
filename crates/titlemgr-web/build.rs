//! Embeds the Vite build: `dist/` in this crate (the published crate carries one), else the
//! repo's `dist/` (`npm run build`). Without either the crate builds with no files, so
//! `cargo test` works before the front end is built.

use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, base, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.push((rel, p.canonicalize().unwrap_or(p)));
        }
    }
}

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let own = manifest.join("dist");
    let repo = manifest.join("../../dist");
    println!("cargo:rerun-if-changed={}", own.display());
    println!("cargo:rerun-if-changed={}", repo.display());
    let dist = [own, repo].into_iter().find(|d| d.join("index.html").is_file());

    let mut files = Vec::new();
    if let Some(d) = &dist {
        walk(d, d, &mut files);
        files.sort();
        for (_, p) in &files {
            println!("cargo:rerun-if-changed={}", p.display());
        }
    }
    let mut code = String::from("pub(crate) static FILES: &[(&str, &[u8])] = &[\n");
    for (rel, p) in &files {
        writeln!(code, "    ({rel:?}, include_bytes!({:?})),", p.display().to_string()).unwrap();
    }
    code.push_str("];\n");
    fs::write(PathBuf::from(env::var("OUT_DIR").unwrap()).join("files.rs"), code).unwrap();
}
