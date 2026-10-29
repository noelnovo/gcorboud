"""Static UI contracts; browser interactions are checked separately with Playwright."""
import os
import unittest
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


class Elements(HTMLParser):
    def __init__(self):
        super().__init__()
        self.images = []
        self.scripts = []

    def handle_starttag(self, tag, attrs):
        if tag == 'img':
            self.images.append(dict(attrs))
        if tag == 'script':
            self.scripts.append(dict(attrs))


class UiTests(unittest.TestCase):
    @unittest.skipUnless(os.environ.get('PUBLIC_DIR'), 'Set PUBLIC_DIR to check built HTML')
    def test_images_reserve_space_and_script_is_deferred(self):
        public = Path(os.environ['PUBLIC_DIR'])
        for page in public.rglob('*.html'):
            parser = Elements()
            parser.feed(page.read_text())
            for image in parser.images:
                with self.subTest(page=str(page), image=image.get('src')):
                    # A successful HTTP response is not enough: old template
                    # spacers/bullets must never become gallery artwork again.
                    self.assertGreater(int(image['width']), 32)
                    self.assertGreater(int(image['height']), 32)
                    self.assertIn('alt', image)
            for script in parser.scripts:
                with self.subTest(page=str(page), script=script.get('src')):
                    self.assertIn('defer', script)
                    self.assertTrue(script.get('integrity'))
                    self.assertTrue((public / script['src'].lstrip('/')).is_file())

    def test_progressive_enhancement_and_reduced_motion(self):
        css = (ROOT / 'assets/css/main.css').read_text()
        script = (ROOT / 'assets/js/site.js').read_text()
        self.assertIn('prefers-reduced-motion: no-preference', css)
        self.assertIn('prefers-reduced-motion: reduce', css)
        self.assertIn('animation: none !important', css)
        self.assertIn('requestAnimationFrame(update)', script)
        self.assertIn('passive: true', script)
        self.assertIn("image.addEventListener('error'", script)
        self.assertIn("header.addEventListener('focusin'", script)
        # Core content is never gated on a JS-enabled root class.
        self.assertNotIn('.js main', css)

    def test_mobile_menu_has_native_controls_and_keyboard_escape(self):
        layout = (ROOT / 'layouts/baseof.html').read_text()
        script = (ROOT / 'assets/js/site.js').read_text()
        css = (ROOT / 'assets/css/main.css').read_text()
        self.assertIn('<button class="nav-toggle" type="button"', layout)
        self.assertIn('aria-controls="navegacion-principal"', layout)
        self.assertIn('id="navegacion-principal"', layout)
        self.assertIn("event.key === 'Escape'", script)
        self.assertIn('toggle.focus()', script)
        self.assertIn('.header-enhanced.menu-open .main-nav', css)


if __name__ == '__main__':
    unittest.main()
