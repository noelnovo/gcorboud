"""Capture the presentation-only contract from a reviewed, pre-change Hugo build.

Rebaseline only when the owner authorizes content/value changes. Formatting and
whitespace may change; every visible content character, link and image must stay.
"""
import argparse
import hashlib
import json
from html.parser import HTMLParser
from pathlib import Path


def digest(text):
    return hashlib.sha256(''.join(text.split()).encode()).hexdigest()


class PageContent(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.in_main = False
        self.in_article = False
        self.has_article = False
        self.main_text = []
        self.article_text = []
        self.links = []
        self.images = []
        self.heading_ids = []
        self.ids = []
        self.class_counts = {}

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == 'main':
            self.in_main = True
        if self.in_main:
            for name in attrs.get('class', '').split():
                self.class_counts[name] = self.class_counts.get(name, 0) + 1
        if self.in_main and tag == 'article' and 'prose' in attrs.get('class', '').split():
            self.in_article = True
            self.has_article = True
        if self.in_main and tag == 'img':
            self.images.append({key: attrs.get(key) for key in ('src', 'alt', 'width', 'height')})
        if self.in_article and tag == 'a':
            self.links.append(attrs.get('href'))
        if self.in_article and tag in ('h2', 'h3', 'h4') and attrs.get('id'):
            self.heading_ids.append(attrs['id'])
        if self.in_main and attrs.get('id'):
            self.ids.append(attrs['id'])

    def handle_endtag(self, tag):
        if tag == 'article' and self.in_article:
            self.in_article = False
        if tag == 'main':
            self.in_main = False

    def handle_data(self, data):
        if self.in_main:
            self.main_text.append(data)
        if self.in_article:
            self.article_text.append(data)

    def snapshot(self):
        return {
            'text_sha256': digest(''.join(self.article_text if self.has_article else self.main_text)),
            'links': self.links,
            'images': self.images,
            'heading_ids': self.heading_ids,
        }


def capture(root, public):
    pages = {}
    for file in sorted(public.rglob('*.html')):
        parser = PageContent()
        parser.feed(file.read_text())
        if parser.main_text:
            pages[file.relative_to(public).as_posix()] = parser.snapshot()
    return {
        'contract': 'Gcorboud presentation only; preserve all original content and values',
        'source_files': {file.relative_to(root).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
                         for file in sorted((root / 'content').rglob('*.md'))},
        'pages': pages,
    }


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--public', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[1]
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(capture(root, args.public), ensure_ascii=False, indent=2) + '\n')
