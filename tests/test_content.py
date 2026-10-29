"""Content regression checks; run with python3 -m unittest discover -s tests."""
import os
import re
import struct
import unittest
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]


class References(HTMLParser):
    def __init__(self):
        super().__init__()
        self.urls = []
        self.images = []

    def handle_starttag(self, tag, attrs):
        for key, value in attrs:
            if value and ((tag == 'a' and key == 'href') or
                          (tag == 'img' and key == 'src')):
                self.urls.append(value)
                if tag == 'img':
                    self.images.append(value)


class ContentTests(unittest.TestCase):
    def test_removed_links_do_not_reappear(self):
        text = '\n'.join(p.read_text() for p in (ROOT / 'content').rglob('*.md'))
        for url in ('www.artsalud.biz', 'www.artsalud.org',
                    'calbosquer.com/eventos/exposicion', 'video.dainutekstai.lt'):
            with self.subTest(url=url):
                self.assertNotIn(url, text)

    def test_no_empty_exhibition_years(self):
        text = (ROOT / 'content/biografia.md').read_text()
        self.assertNotRegex(text, r'(?m)^200[89]$')

    def test_original_homepage_text_is_preserved(self):
        text = (ROOT / 'content/archivo-original.md').read_text()
        for phrase in ('¿Qué es el arte?', 'salvaguarda de la lengua',
                       'antiguas artes alquímicas', '333€', 'Webs amigas',
                       'Ms5iU0JKftw', '1116928_1.mp3', 'España Directo'):
            with self.subTest(phrase=phrase):
                self.assertIn(phrase, text)

    def test_gallery_images_exist(self):
        for page in (ROOT / 'content').rglob('*.md'):
            for url in re.findall(r'"(/images/[^"\n]+)"', page.read_text()):
                with self.subTest(page=str(page), image=url):
                    self.assertTrue((ROOT / 'static' / unquote(url).lstrip('/')).is_file())

    def test_gallery_cover_and_images_avoid_ad_filter_paths(self):
        for page in (ROOT / 'content/galerias').glob('*.md'):
            if page.name == '_index.md':
                continue
            images = re.findall(r'"(/images/[^"\n]+)"', page.read_text())
            with self.subTest(page=str(page)):
                self.assertTrue(images, 'A published gallery must have a cover and artwork')
            for url in images:
                with self.subTest(page=str(page), image=url):
                    # EasyList: /publicidad/*$~xmlhttprequest blocks real art too.
                    self.assertNotIn('/publicidad/', url)

    @unittest.skipUnless(os.environ.get('PUBLIC_DIR'), 'Set PUBLIC_DIR to check built HTML')
    def test_foundation_phone_is_not_an_ordered_list_marker(self):
        text = (Path(os.environ['PUBLIC_DIR']) / 'fundacion/index.html').read_text()
        self.assertIn('href=tel:+34981221525', text.replace('"', ''))
        self.assertNotRegex(text, r'<ol\s+start=["\']?981221525')

    def test_legacy_template_spacers_are_not_archived_as_art(self):
        for image in (ROOT / 'static/images/art').rglob('*.gif'):
            data = image.read_bytes()
            if data[:3] == b'GIF':
                with self.subTest(image=str(image)):
                    width, height = struct.unpack('<HH', data[6:10])
                    self.assertGreater(width, 32)
                    self.assertGreater(height, 32)

    @unittest.skipUnless(os.environ.get('PUBLIC_DIR'), 'Set PUBLIC_DIR to check built HTML')
    def test_built_site_internal_links_and_images(self):
        public = Path(os.environ['PUBLIC_DIR']).resolve()
        displayed_images = set()
        for page in public.rglob('*.html'):
            parser = References()
            parser.feed(page.read_text())
            displayed_images.update(unquote(url) for url in parser.images)
            for url in parser.urls:
                parts = urlsplit(url)
                if parts.scheme or parts.netloc or not parts.path:
                    continue
                target = (public / unquote(parts.path).lstrip('/') if parts.path.startswith('/')
                          else page.parent / unquote(parts.path))
                if target.is_dir():
                    target /= 'index.html'
                with self.subTest(page=str(page.relative_to(public)), url=url):
                    self.assertTrue(target.is_file(), str(target))
        for image in (ROOT / 'static/images/art').rglob('*'):
            if image.is_file():
                with self.subTest(archived_image=str(image)):
                    self.assertIn('/' + image.relative_to(ROOT / 'static').as_posix(),
                                  displayed_images, 'Archived image is not displayed on any page')


if __name__ == '__main__':
    unittest.main()
