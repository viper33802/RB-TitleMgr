"""Build one PDF user guide from the project's Gitea wiki (dev tool, not shipped).

Fetches the rendered wiki pages and their images from Gitea, joins them into one self-contained
HTML file (cover, contents, one section per page, links between pages kept as links inside the
document), then prints it to PDF with a headless Chrome/Chromium.

    python3 tools/wiki-pdf/build.py                 # -> work/wiki-pdf/RB-TitleManager-User-Guide.pdf
    python3 tools/wiki-pdf/build.py --out DIR       # another output folder
    python3 tools/wiki-pdf/build.py --html-only     # stop after the HTML (no Chrome needed)

Chrome is looked up in the usual places; set CHROME=/path/to/chrome to override. Output goes to
work/ (gitignored) by default: the PDF is a hand-out, not part of the repo.
"""
import argparse, base64, datetime, html, os, pathlib, re, shutil, subprocess, sys, tempfile, urllib.request

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
SERVER = "https://git.lunatick.dedyn.io"
REPO = "Viper33802/RB-TitleMgr"
WIKI_PATH = f"/{REPO}/wiki/"
NAME = "RB-TitleManager-User-Guide"
# (wiki page, title in the contents), in reading order
PAGES = [
    ("Home", "Overview"),
    ("Installation", "Installation"),
    ("Common-workflows", "Common workflows"),
    ("Maintenance", "Maintenance"),
    ("Settings-and-data-safety", "Settings and data safety"),
    ("Troubleshooting", "Troubleshooting"),
]

CSS = """
@page { size: Letter; margin: 18mm 16mm; }
body { font: 10.5pt/1.45 -apple-system, "Segoe UI", "Helvetica Neue", Arial, sans-serif; color: #1f2328; }
h1 { font-size: 20pt; border-bottom: 2px solid #d0d7de; padding-bottom: 4px; margin-top: 0; }
h2 { font-size: 14pt; margin-top: 1.4em; border-bottom: 1px solid #e5e7eb; padding-bottom: 2px; }
h3 { font-size: 12pt; margin-top: 1.2em; }
h1, h2, h3 { break-after: avoid; }
.page { break-before: page; }
img { max-width: 100%; border: 1px solid #d0d7de; border-radius: 4px; break-inside: avoid; }
table { border-collapse: collapse; margin: 0.6em 0; break-inside: avoid; }
th, td { border: 1px solid #d0d7de; padding: 4px 8px; vertical-align: top; text-align: left; }
th { background: #f6f8fa; }
code { font: 9pt Menlo, Consolas, monospace; background: #f6f8fa; padding: 1px 4px; border-radius: 3px; }
blockquote { border-left: 3px solid #d0d7de; margin-left: 0; padding-left: 10px; color: #57606a; }
a { color: #0969da; text-decoration: none; }
hr { border: none; border-top: 1px solid #e5e7eb; }
.cover { text-align: center; padding-top: 30vh; }
.cover h1 { border: none; font-size: 30pt; }
.cover p { color: #57606a; }
.toc { break-before: page; }
.toc ol { font-size: 13pt; line-height: 2; }
"""


def fetch(url: str) -> bytes:
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read()


def page_content(page: str) -> str:
    """The rendered Markdown of one wiki page (Gitea's main wiki content block)."""
    doc = fetch(SERVER + WIKI_PATH + page).decode()
    start = doc.index('<div class="render-content markup wiki-content-main')
    start = doc.index(">", start) + 1
    end = doc.index('<div class="render-content markup wiki-content-sidebar">', start)
    body = doc[start:end]
    return body[: body.rstrip().rfind("</div>")]


def embed_image(m: re.Match) -> str:
    data = fetch(SERVER + WIKI_PATH + "raw/images/" + m.group(1))
    mime = "image/png" if m.group(1).lower().endswith(".png") else "image/jpeg"
    return f'src="data:{mime};base64,{base64.b64encode(data).decode()}"'


def release_tag() -> str:
    try:
        return subprocess.run(["git", "describe", "--tags", "--abbrev=0"], cwd=REPO_ROOT, capture_output=True, text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return ""


def build_html() -> str:
    sections = []
    for page, _ in PAGES:
        b = page_content(page)
        # images: drop the link Gitea wraps around them, embed the file itself
        b = re.sub(r'<a href="[^"]*/images/[^"]*"[^>]*>(<img[^>]*>)</a>', r"\1", b)
        b = re.sub(r'src="' + re.escape(WIKI_PATH) + r'raw/images/([^"]+)"', embed_image, b)
        # anchors unique per page; links between wiki pages point inside the document
        b = b.replace('id="user-content-', f'id="{page}--').replace('href="#user-content-', f'href="#{page}--')
        b = re.sub(r'href="' + re.escape(WIKI_PATH) + r'([A-Za-z\-]+)#([^"]+)"', r'href="#\1--\2"', b)
        b = re.sub(r'href="' + re.escape(WIKI_PATH) + r'([A-Za-z\-]+)"', r'href="#page-\1"', b)
        sections.append(f'<section class="page" id="page-{page}">{b}</section>')
    doc = "".join(sections)
    ids = set(re.findall(r'id="([^"]+)"', doc))
    broken = sorted({h for h in re.findall(r'href="#([^"]+)"', doc)} - ids)
    if broken:
        print("warning: links with no target:", ", ".join(broken), file=sys.stderr)
    tag = release_tag()
    toc = "".join(f'<li><a href="#page-{p}">{html.escape(t)}</a></li>' for p, t in PAGES)
    online = SERVER + WIKI_PATH + "Home"
    return f"""<!doctype html><html><head><meta charset="utf-8"><title>RB TitleManager - User guide</title>
<style>{CSS}</style></head><body>
<div class="cover"><h1>RB TitleManager</h1><p>User guide</p>
<p>{html.escape(("Release " + tag + " · ") if tag else "")}{datetime.date.today().isoformat()}</p>
<p>Online version: <a href="{online}">{online}</a></p></div>
<div class="toc"><h1>Contents</h1><ol>{toc}</ol></div>
{doc}
</body></html>"""


def find_chrome() -> str | None:
    if os.environ.get("CHROME"):
        return os.environ["CHROME"]
    candidates = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    ]
    for c in candidates:
        if pathlib.Path(c).exists():
            return c
    for name in ("google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "msedge"):
        if shutil.which(name):
            return shutil.which(name)
    return None


def print_pdf(chrome: str, html_file: pathlib.Path, pdf_file: pathlib.Path) -> None:
    with tempfile.TemporaryDirectory() as profile:
        subprocess.run(
            [chrome, "--headless=new", "--disable-gpu", "--no-pdf-header-footer", f"--user-data-dir={profile}",
             f"--print-to-pdf={pdf_file}", html_file.resolve().as_uri()],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )


def main() -> int:
    ap = argparse.ArgumentParser(description="Build one PDF user guide from the Gitea wiki.")
    ap.add_argument("--out", type=pathlib.Path, default=REPO_ROOT / "work" / "wiki-pdf", help="output folder (default: work/wiki-pdf)")
    ap.add_argument("--html-only", action="store_true", help="write the HTML only, skip the PDF")
    args = ap.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    html_file, pdf_file = args.out / f"{NAME}.html", args.out / f"{NAME}.pdf"
    html_file.write_text(build_html(), encoding="utf-8")
    print(f"wrote {html_file}")
    if args.html_only:
        return 0
    chrome = find_chrome()
    if not chrome:
        print("no Chrome/Chromium/Edge found; set CHROME=/path/to/chrome or use --html-only and print the HTML from a browser", file=sys.stderr)
        return 1
    print_pdf(chrome, html_file, pdf_file)
    print(f"wrote {pdf_file} ({pdf_file.stat().st_size // 1024} KB)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
