"""Synthetic HTTP/JWT/database acceptance; never reads production credentials."""
import copy
import hashlib
import http.client
import json
import os
from pathlib import Path
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

from cryptography.hazmat.primitives.asymmetric import rsa
import jwt
import app


class PublisherTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.key = rsa.generate_private_key(public_exponent=65537, key_size=2048)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.store = app.Store(Path(self.tmp.name) / "posts.sqlite3")
        self.env = patch.dict(os.environ, OIDC_ISSUER="https://issuer.example/realms/test", OIDC_AUDIENCE="synthetic-api",
            OIDC_PUBLISHER_CLIENT="synthetic-publisher", OIDC_PUBLISHER_SUB="synthetic-service-account")
        self.env.start()
        self.auth = app.Auth()
        self.auth.keys, self.auth.fetched = {"test-key": self.key.public_key()}, time.monotonic()
        self.claims = {"iss": self.auth.issuer, "aud": self.auth.audience, "azp": self.auth.client, "sub": self.auth.subject,
            "iat": int(time.time()), "exp": int(time.time()) + 300, "gcorboud_permissions": ["buenosdias:publish"]}
        self.payload = {"message_id": hashlib.sha256(b"synthetic-message").hexdigest(), "text": "Buenos días\n\nUna reflexión.\nSegunda línea."}
        shell = '<html><head><title>Buenos días</title><link rel="canonical" href="https://example/buenos-dias/"></head><body><main>' + app.MARKER + '</main></body></html>'
        self.public = app.Server(("127.0.0.1", 0), self.store, shell)
        self.private = app.Server(("127.0.0.1", 0), self.store, shell, self.auth)
        self.threads = []
        for server in (self.public, self.private):
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            self.threads.append(thread)

    def tearDown(self):
        for server, thread in zip((self.public, self.private), self.threads):
            server.shutdown()
            thread.join()
            server.server_close()
        self.env.stop()
        self.tmp.cleanup()

    def token(self, **changes):
        claims = copy.deepcopy(self.claims)
        claims.update(changes)
        return jwt.encode(claims, self.key, algorithm="RS256", headers={"kid": "test-key"})

    def call(self, server=None, method="POST", path="/v1/buenos-dias/posts", payload=None, token=True):
        server = server or self.private
        headers = {"Content-Type": "application/json"}
        if token:
            headers["Authorization"] = "Bearer " + (self.token() if token is True else token)
        client = http.client.HTTPConnection(*server.server_address, timeout=4)
        client.request(method, path, body=json.dumps(self.payload if payload is None else payload).encode() if method == "POST" else None, headers=headers)
        r = client.getresponse()
        out = r.status, r.read().decode(), dict(r.getheaders())
        client.close()
        return out

    def test_publish_and_read(self):
        self.assertEqual(self.call()[0], 201)
        status, body, headers = self.call(self.public, "GET", "/buenos-dias/" + self.payload["message_id"] + "/")
        self.assertEqual(status, 200)
        self.assertIn(self.payload["text"], body)
        self.assertIn("Content-Security-Policy", headers)

    def test_generated_title_and_original_body(self):
        with patch.object(app, "generate_title", return_value="Una mañana de invierno") as generate:
            self.assertEqual(self.call()[0], 201)
            self.assertEqual(self.call()[0], 200)
        generate.assert_called_once_with("Una reflexión.\nSegunda línea.")
        row = self.store.get(self.payload["message_id"])
        self.assertEqual(row["title"], "Una mañana de invierno")
        self.assertEqual(row["body"], self.payload["text"])

    def test_title_fallback_skips_greeting(self):
        self.payload["text"] = "¡Buenos días!:\n\nUna reflexión."
        with patch.object(app, "generate_title", return_value=None):
            self.assertEqual(self.call()[0], 201)
        self.assertEqual(self.store.get(self.payload["message_id"])["title"], "Una reflexión.")

    def test_disabled_provider_never_makes_a_request(self):
        with patch.dict(os.environ, OPENCODE_TITLE_MODEL=""), patch.object(app.urllib.request, "build_opener") as make:
            self.assertIsNone(app.generate_title("Una reflexión del día"))
            make.assert_not_called()

    def test_provider_fallback_uses_complete_excerpt_or_word_boundary(self):
        self.assertEqual(app.fallback_title("Buenos días:\n" + "Descripción extensa " * 20 + ".\nVenus brilla sobre el horizonte."),
                         "Venus brilla sobre el horizonte")
        self.assertTrue(app.fallback_title("Descripción extensa " * 20).endswith("…"))
        self.assertEqual(app.fallback_title("", has_image=True), "Imagen")

    def test_stateless_model_request(self):
        secret_file = Path(self.tmp.name) / "test-client"
        secret_file.write_text("synthetic-client-secret")
        with patch.dict(os.environ, OPENCODE_URL="https://opencode.example", OPENCODE_CLIENT_ID="test",
                        OPENCODE_SECRET_FILE=str(secret_file), OPENCODE_TITLE_MODEL="opencode-go/beam-free"), patch.object(app.urllib.request, "build_opener") as make:
            opener = make.return_value
            read = opener.open.return_value.__enter__.return_value.read
            read.side_effect = [b'{"access_token":"synthetic"}', b'{"data":{"text":"Una nueva mirada"}}']
            self.assertEqual(app.generate_title("Buenos días:\nUna reflexión."), "Una nueva mirada")
            requests = [item.args[0] for item in opener.open.call_args_list]
            self.assertEqual(len(requests), 2)
            self.assertEqual(requests[1].full_url, "https://opencode.example/api/experimental/generate")
            payload = json.loads(requests[1].data)
            self.assertEqual(payload["model"], {"providerID": "opencode-go", "id": "beam-free"})
            self.assertTrue(payload["prompt"].endswith("\n\nUna reflexión."))

    def test_missing_token_denied(self):
        self.assertEqual(self.call(token=False)[0], 401)
        self.assertIsNone(self.store.get(self.payload["message_id"]))

    def test_public_listener_never_publishes(self):
        self.assertEqual(self.call(self.public)[0], 404)

    def test_private_listener_never_serves_blog(self):
        self.assertEqual(self.call(self.private, "GET", "/buenos-dias/")[0], 404)

    def test_wrong_issuer_audience_client_subject_expiry(self):
        for changes, expected in [({"iss": "https://wrong.example"}, 401), ({"aud": "other"}, 401),
                ({"azp": "other-service"}, 403), ({"sub": "human-user"}, 403), ({"exp": int(time.time()) - 60}, 401),
                ({"gcorboud_permissions": []}, 403)]:
            with self.subTest(changes=changes):
                self.assertEqual(self.call(token=self.token(**changes))[0], expected)

    def test_forged_signature_denied(self):
        other = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        token = jwt.encode(self.claims, other, algorithm="RS256", headers={"kid": "test-key"})
        self.assertEqual(self.call(token=token)[0], 401)

    def test_hmac_confusion_denied(self):
        token = jwt.encode(self.claims, "synthetic-not-a-real-credential-123456", algorithm="HS256", headers={"kid": "test-key"})
        self.assertEqual(self.call(token=token)[0], 401)

    def test_idempotent_retry(self):
        self.assertEqual(self.call()[0], 201)
        self.assertEqual(self.call()[0], 200)
        self.assertEqual(len(self.store.list(1)), 1)

    def test_changed_replay_conflicts(self):
        self.call()
        changed = dict(self.payload, text="Different")
        self.assertEqual(self.call(payload=changed)[0], 409)

    def test_long_text_preserved(self):
        self.payload["text"] = "Buenos días\n\n" + "áéíóú ñ\n" * 7000
        self.assertEqual(self.call()[0], 201)
        self.assertEqual(self.store.get(self.payload["message_id"])["body"], self.payload["text"])

    def test_html_never_executes(self):
        self.payload["text"] = '<script>alert(1)</script>\n<img src=x onerror=alert(1)>\n{{ template }}'
        self.call()
        body = self.call(self.public, "GET", "/buenos-dias/" + self.payload["message_id"] + "/")[1]
        self.assertNotIn("<script>", body)
        self.assertNotIn("<img", body)
        self.assertIn("&lt;script&gt;", body)

    def test_invalid_inputs(self):
        for payload in [{}, dict(self.payload, text=" "), dict(self.payload, text="x" * 65537),
                dict(self.payload, message_id="../../etc/passwd"), dict(self.payload, text="a\0b"), dict(self.payload, extra=True)]:
            with self.subTest():
                self.assertEqual(self.call(payload=payload)[0], 400)

    def test_title_backslashes_are_literal(self):
        self.payload["text"] = r"Una reflexión \1 y \g<name>"
        self.assertEqual(self.call()[0], 201)
        status, body, _ = self.call(self.public, "GET", "/buenos-dias/" + self.payload["message_id"] + "/")
        self.assertEqual(status, 200)
        self.assertIn(r"Una reflexión \1 y \g&lt;name&gt;", body)

    def test_empty_state_and_not_found(self):
        self.assertIn("Todavía no hay publicaciones", self.call(self.public, "GET", "/buenos-dias/")[1])
        self.assertEqual(self.call(self.public, "GET", "/buenos-dias/" + "a" * 64 + "/")[0], 404)

    def test_listing_shows_headline_only_and_links_full_text(self):
        self.payload["text"] = "Titular de la publicación\n\n" + "Cuerpo extenso que no debe aparecer en el listado.\n" * 40
        self.call()
        status, listing, _ = self.call(self.public, "GET", "/buenos-dias/")
        self.assertEqual(status, 200)
        self.assertIn("Titular de la publicación", listing)
        self.assertNotIn("Cuerpo extenso", listing)
        self.assertIn('/buenos-dias/' + self.payload["message_id"] + '/', listing)
        status, detail, _ = self.call(self.public, "GET", "/buenos-dias/" + self.payload["message_id"] + "/")
        self.assertEqual(status, 200)
        self.assertIn("Cuerpo extenso", detail)

    def test_database_survives_reopen(self):
        self.call()
        reopened = app.Store(self.store.path)
        self.assertEqual(reopened.get(self.payload["message_id"])["body"], self.payload["text"])

    def test_rate_limit_and_duplicates(self):
        for i in range(30):
            payload = dict(self.payload, message_id=hashlib.sha256(str(i).encode()).hexdigest())
            self.store.publish(payload)
        self.assertEqual(self.call()[0], 429)
        self.assertEqual(self.call(payload=payload)[0], 200)

    def test_bad_pagination(self):
        self.assertEqual(self.call(self.public, "GET", "/buenos-dias/?page=-1")[0], 400)

    def test_unknown_kid_does_not_fetch_repeatedly(self):
        token = jwt.encode(self.claims, self.key, algorithm="RS256", headers={"kid": "unknown"})
        with patch("urllib.request.build_opener") as opener:
            self.assertEqual(self.call(token=token)[0], 401)
            opener.assert_not_called()


if __name__ == "__main__":
    unittest.main()
