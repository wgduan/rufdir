#!/usr/bin/env python3
"""Generate the website's README / HELP pages from the repository Markdown docs.

Requires the `markdown` package (pip install markdown). Run from anywhere:

    python tools/build_website_docs.py

Source docs are read from the repository root and written to website/.
"""
from pathlib import Path

import markdown

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "website"

# (source markdown, output html, page title, meta description,
#  doc kind, language, alternate-language href)
DOCS = [
    ("README.md",       "README.html",       "README — Rufdir",
     "Rufdir project overview, features, source layout and configuration.",
     "README", "en", "README.zh-CN.html"),
    ("README.zh-CN.md", "README.zh-CN.html", "README — Rufdir 中文",
     "Rufdir 项目概览、功能特性、源码结构与配置说明。",
     "README", "zh-CN", "README.html"),
    ("HELP.md",         "HELP.html",         "Help guide — Rufdir",
     "Rufdir installation, interface, how-to guide, shortcuts and FAQ.",
     "HELP", "en", "HELP.zh-CN.html"),
    ("HELP.zh-CN.md",   "HELP.zh-CN.html",   "帮助文档 — Rufdir 中文",
     "Rufdir 安装、界面、操作指南、快捷键与常见问题。",
     "HELP", "zh-CN", "HELP.html"),
]

# Markdown files are not deployed; rewrite doc-to-doc links to the generated pages.
LINK_REWRITE = {
    "README.md": "README.html",
    "README.zh-CN.md": "README.zh-CN.html",
    "HELP.md": "HELP.html",
    "HELP.zh-CN.md": "HELP.zh-CN.html",
    "LICENSE": "https://github.com/wgduan/rufdir/blob/main/LICENSE",
}

# Show friendly labels instead of raw .md filenames as the link text.
TEXT_REWRITE = {
    ">README.md</a>": ">English</a>",
    ">README.zh-CN.md</a>": ">中文</a>",
    ">HELP.md</a>": ">English</a>",
    ">HELP.zh-CN.md</a>": ">中文</a>",
}

DOWNLOAD_URL = (
    "https://github.com/wgduan/rufdir/releases/download/"
    "v0.6.29.0/Rufdir.0.6.29.0.zip"
)
GITHUB_URL = "https://github.com/wgduan/rufdir"

GITHUB_ICON = (
    '<a class="nav-icon" href="' + GITHUB_URL + '" target="_blank" '
    'rel="noopener noreferrer" aria-label="Rufdir on GitHub" title="Rufdir on GitHub">'
    '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 0c4.42 0 8 3.58 8 8a8.013 8.013 0 0 1-5.45 7.59c-.4.08-.55-.17-.55-.38 '
    '0-.27.01-1.13.01-2.2 0-.75-.25-1.23-.54-1.48 1.78-.2 3.65-.88 3.65-3.95 0-.88-.31-1.59-.82-2.15.08-.2.36-1.02-.08-2.12 '
    '0 0-.67-.22-2.2.82-.64-.18-1.32-.27-2-.27-.68 0-1.36.09-2 .27-1.53-1.03-2.2-.82-2.2-.82-.44 1.1-.16 1.92-.08 2.12-.51.56-.82 1.28-.82 2.15 '
    '0 3.06 1.86 3.75 3.64 3.95-.23.2-.44.55-.51 1.07-.46.21-1.61.55-2.33-.66-.15-.24-.6-.83-1.23-.82-.67.01-.27.38-.01.53.34.19.73.9.82 1.13.16.45.68 1.31 2.69.94 '
    '0 .67-.01 1.3-.01 1.49 0 .21-.15.45-.55.38A7.995 7.995 0 0 1 0 8c0-4.42 3.58-8 8-8z"/></svg></a>'
)


def nav_html(lang: str) -> str:
    if lang == "zh-CN":
        return (
            '<a href="index.zh-CN.html">首页</a>'
            '<a href="README.zh-CN.html">README</a>'
            '<a href="HELP.zh-CN.html">帮助</a>'
            f'<a class="nav-cta" href="{DOWNLOAD_URL}">下载</a>'
            '<a href="README.html" lang="en">English</a>'
        )
    return (
        '<a href="index.html">Home</a>'
        '<a href="README.html">README</a>'
        '<a href="HELP.html">Help</a>'
        f'<a class="nav-cta" href="{DOWNLOAD_URL}">Download</a>'
        '<a href="README.zh-CN.html" lang="zh-CN">中文</a>'
    )


def switch_html(kind: str, lang: str) -> str:
    def active(k: str, l: str) -> str:
        return ' class="active"' if k == kind and l == lang else ""

    return (
        '<div class="doc-switch">'
        '<span class="doc-switch-label">Docs</span>'
        '<nav class="doc-switch-links">'
        f'<a href="README.html"{active("README", "en")} lang="en">README · EN</a>'
        f'<a href="README.zh-CN.html"{active("README", "zh-CN")} lang="zh-CN">README · 中文</a>'
        f'<a href="HELP.html"{active("HELP", "en")} lang="en">Help · EN</a>'
        f'<a href="HELP.zh-CN.html"{active("HELP", "zh-CN")} lang="zh-CN">帮助 · 中文</a>'
        '</nav></div>'
    )


def footer_html(lang: str) -> str:
    if lang == "zh-CN":
        links = (
            '<a href="index.zh-CN.html">首页</a>'
            '<a href="README.zh-CN.html">README</a>'
            '<a href="HELP.zh-CN.html">帮助</a>'
            f'<a href="{DOWNLOAD_URL}">下载</a>'
        )
    else:
        links = (
            '<a href="index.html">Home</a>'
            '<a href="README.html">README</a>'
            '<a href="HELP.html">Help</a>'
            f'<a href="{DOWNLOAD_URL}">Download</a>'
        )
    return (
        '<footer><div class="container foot">'
        '<p>Rufdir · 0.1.0 · MIT © 2026 David Duan</p>'
        f'<div class="foot-links">{links}</div>'
        '</div></footer>'
    )


def build_page(title, desc, body, kind, lang, other_href) -> str:
    back = '<a class="doc-back" href="index.html">← Back to home</a>' if lang == "en" \
        else '<a class="doc-back" href="index.zh-CN.html">← 返回首页</a>'
    other_flag = "zh-CN" if lang == "en" else "en"
    return f'''<!DOCTYPE html>
<html lang="{lang}">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>{title}</title>
  <meta name="description" content="{desc}">
  <link rel="icon" href="assets/favicon.png">
  <link rel="alternate" hreflang="{other_flag}" href="{other_href}">
  <link rel="stylesheet" href="assets/docs.css">
</head>
<body>

<header>
  <div class="container nav">
    <div class="brand"><img src="assets/favicon.png" alt=""><span>Ruf<span>dir</span></span></div>
    <nav class="nav-links">
      {nav_html(lang)}
      {GITHUB_ICON}
    </nav>
  </div>
</header>

<main>
  <div class="doc-top"><div class="container">{switch_html(kind, lang)}</div></div>
  <article class="doc container">
    {body}
    {back}
  </article>
</main>

{footer_html(lang)}

</body>
</html>
'''


def main() -> None:
    for src, out, title, desc, kind, lang, other_href in DOCS:
        text = (ROOT / src).read_text(encoding="utf-8")
        body = markdown.markdown(text, extensions=["tables", "fenced_code"])
        for old, new in LINK_REWRITE.items():
            body = body.replace(f'href="{old}"', f'href="{new}"')
        for old, new in TEXT_REWRITE.items():
            body = body.replace(old, new)
        (SITE / out).write_text(
            build_page(title, desc, body, kind, lang, other_href),
            encoding="utf-8",
        )
        print(f"generated website/{out}")


if __name__ == "__main__":
    main()
