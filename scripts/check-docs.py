#!/usr/bin/env python3
"""Check tracked public Markdown without installing tools or using the network."""

import os
import posixpath
import re
import subprocess
import sys
from functools import cache
from html import unescape
from pathlib import Path, PurePosixPath
from urllib.parse import unquote, urlsplit

AGENTS_LIMIT = 1536
PUBLIC_LEAK = re.compile(r"Xon333/t3(?![\w.-])|/Users/|/home/t3code|M1 Pro|M4 client|OMV", re.I)
BLOCKS = re.compile(
    r"^ {0,3}(?P<fence>\x60{3,}|~{3,})[^\n]*\n.*?"
    r"(?:^ {0,3}(?P=fence)[\x60~]*[ \t]*$|\Z)|<!--.*?(?:-->|\Z)",
    re.M | re.S,
)
CODE_SPANS = re.compile(r"(?<!\x60)(\x60+)(?!\x60).*?(?<!\x60)\1(?!\x60)", re.S)

# Common Markdown links, images and reference definitions. Angle brackets
# allow spaces, and bare destinations can contain escaped or paired parentheses.
DESTINATION = r"<(?P<angle>[^>\n]+)>|(?P<bare>(?:\\[^\n]|[^\s()\\]|[(][^\s()]*[)])+)"
INLINE_LINK = re.compile(
    r"(?<!\\)\[(?P<label>(?:\\.|[^\[\]\\]|\[[^\[\]]*\])*)\]\(\s*(?:"
    + DESTINATION
    + r""")(?:\s+(?:"[^"]*"|'[^']*'|\([^()]*\)))?\s*\)"""
)
REFERENCE = re.compile(r"^ {0,3}\[[^\]\n]+\]:\s*(?:" + DESTINATION + r")", re.M)
HEADING = re.compile(r"^ {0,3}#{1,6}[ \t]+(.+?)\s*#*[ \t]*$|^([^\n]+)\n {0,3}(?:=+|-+)[ \t]*$", re.M)
HTML_ANCHOR = re.compile(r"""<(?:a|h[1-6])\b[^>]*\b(?:id|name)=["']([^"']+)["']""", re.I)


def mask(match):
    return re.sub(r"[^\n]", " ", match[0])


@cache
def markdown_body(path):
    return BLOCKS.sub(mask, path.read_text(encoding="utf-8"))


@cache
def anchors(path):
    body = markdown_body(path)
    names = set(HTML_ANCHOR.findall(body))
    for heading in HEADING.finditer(body):
        title = heading[1] or heading[2]
        title = INLINE_LINK.sub(r"\g<label>", title)
        slug = re.sub(r"[^\w -]", "", unescape(title.strip()).lower()).replace(" ", "-")
        name = slug
        suffix = 0
        while name in names:
            suffix += 1
            name = f"{slug}-{suffix}"
        names.add(name)
    return names


def check_docs():
    root = Path(__file__).resolve().parents[1]
    listed = subprocess.check_output(["git", "ls-files", "-z"], cwd=root)
    files = {os.fsdecode(name) for name in listed.split(b"\0") if name}
    directories = {str(parent) for filename in files for parent in PurePosixPath(filename).parents}
    tracked = files | directories
    documents = sorted(
        name for name in files if name.lower().endswith(".md") and not name.startswith("vendor/")
    )

    problems = []
    agents_size = (root / "AGENTS.md").stat().st_size
    if agents_size > AGENTS_LIMIT:
        problems.append(f"AGENTS.md: {agents_size} bytes exceeds the {AGENTS_LIMIT}-byte limit")

    for name in documents:
        source = root / name
        for line, content in enumerate(source.read_text(encoding="utf-8").splitlines(), 1):
            for leak in PUBLIC_LEAK.finditer(content):
                problems.append(f"{name}:{line}: internal reference {leak[0]!r}")

        body = CODE_SPANS.sub(mask, markdown_body(source))
        for pattern in (INLINE_LINK, REFERENCE):
            for match in pattern.finditer(body):
                raw_destination = match["angle"] or match["bare"]
                destination = unescape(re.sub(r"\\([\\()])", r"\1", raw_destination))
                if destination.startswith("/"):
                    continue
                link = urlsplit(destination)
                if link.scheme or link.netloc:
                    continue

                target = name
                if link.path:
                    target = posixpath.normpath(posixpath.join(posixpath.dirname(name), unquote(link.path)))
                line = body.count("\n", 0, match.start()) + 1
                location = f"{name}:{line}"
                if target not in tracked or not (root / target).exists():
                    problems.append(f"{location}: missing link target {destination!r}")
                elif link.fragment and target.lower().endswith(".md"):
                    if unquote(link.fragment) not in anchors(root / target):
                        problems.append(f"{location}: missing Markdown anchor {destination!r}")

    if problems:
        print("\n".join(problems), file=sys.stderr)
        return 1
    print(f"Checked {len(documents)} Markdown files. AGENTS.md uses {agents_size}/{AGENTS_LIMIT} bytes.")
    return 0


if __name__ == "__main__":
    sys.exit(check_docs())
