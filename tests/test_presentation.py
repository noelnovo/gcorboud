"""Reading hierarchy and exact preservation of the owner's archival content."""
import hashlib
import json
import os
import unittest
from pathlib import Path
from presentation_snapshot import PageContent

ROOT = Path(__file__).resolve().parents[1]
SNAPSHOT = ROOT / 'tests/fixtures/presentation-baseline.json'


class PresentationTests(unittest.TestCase):
    def test_every_original_content_file_is_byte_identical(self):
        expected = json.loads(SNAPSHOT.read_text())['source_files']
        actual = {file.relative_to(ROOT).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
                  for file in (ROOT / 'content').rglob('*.md')}
        self.assertEqual({name: digest for name, digest in actual.items() if name in expected}, expected,
                         'Original archival text, numbers, URLs and images must stay unchanged.')
        self.assertEqual(set(actual) - set(expected), {'content/buenos-dias/_index.md'},
                         'Only the explicitly requested Buenos días section may be added.')

    @unittest.skipUnless(os.environ.get('PUBLIC_DIR'), 'Set PUBLIC_DIR to check built HTML')
    def test_all_pages_keep_their_complete_content_links_images_and_legacy_anchors(self):
        public = Path(os.environ['PUBLIC_DIR'])
        expected = json.loads(SNAPSHOT.read_text())['pages']
        for path, before in expected.items():
            with self.subTest(page=path):
                parser = PageContent()
                parser.feed((public / path).read_text())
                after = parser.snapshot()
                self.assertEqual(after['text_sha256'], before['text_sha256'], 'Visible content changed or was omitted')
                self.assertEqual(after['links'], before['links'], 'Original content links must not change')
                self.assertEqual(after['images'], before['images'], 'Original artwork must stay in place')
                self.assertTrue(set(before['heading_ids']) <= set(after['heading_ids']), 'Existing heading anchors must remain usable')
                self.assertEqual(len(parser.ids), len(set(parser.ids)), 'Every in-page navigation target must be unique')

    @unittest.skipUnless(os.environ.get('PUBLIC_DIR'), 'Set PUBLIC_DIR to check built HTML')
    def test_content_types_have_semantic_reading_formats(self):
        public = Path(os.environ['PUBLIC_DIR'])
        contracts = {
            'biografia/index.html': ('career-timeline', 'timeline-year', 'education-list'),
            'literatura/index.html': ('document-quotation', 'reading-layout--indexed'),
            'fundacion/index.html': ('artist-roster', 'event-detail', 'reading-layout--indexed'),
            'contacto/index.html': ('contact-details', 'contact-detail'),
            'blog/espacio-del-lector/index.html': ('reader-comment', 'reader-reply', 'comment-field'),
            'blog/eventos-2007/index.html': ('schedule-entry', 'interview-question', 'interview-answer'),
            'galerias/kuas-proteccion/index.html': ('kua-grid', 'kua-sheet', 'fact-list'),
            'criticas/ramon-casale/index.html': ('source-line', 'document-quotation'),
        }
        for path, classes in contracts.items():
            text = (public / path).read_text()
            for cls in classes:
                with self.subTest(page=path, role=cls):
                    self.assertIn(cls, text)
        # The archival Kua labels include a repeated TUI and an unnamed north
        # entry. Present the nine records; do not silently correct their values.
        parser = PageContent()
        parser.feed((public / 'galerias/kuas-proteccion/index.html').read_text())
        self.assertEqual(parser.class_counts.get('kua-sheet'), 9)


if __name__ == '__main__':
    unittest.main()
