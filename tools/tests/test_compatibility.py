"""Check published client selection and rejection of stale pins."""
import importlib.util
from io import BytesIO
import json
from pathlib import Path
import unittest
from urllib.error import HTTPError
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("compatibility", Path(__file__).resolve().parents[1] / "compatibility.py")
compatibility = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compatibility)


class NightlyRevisionTests(unittest.TestCase):
    def test_published_tag_wins_over_main(self):
        main, nightly = "a" * 40, "b" * 40
        self.assertEqual(compatibility.resolve_nightly_revision(
            f"{main}\trefs/heads/main\n{nightly}\trefs/tags/nightly\n"), nightly)

    def test_annotated_tag_uses_source_commit_not_tag_object(self):
        tag, source = "c" * 40, "d" * 40
        self.assertEqual(compatibility.resolve_nightly_revision(
            f"{source}\trefs/tags/nightly^{{}}\n{tag}\trefs/tags/nightly\n"), source)

    def test_missing_or_invalid_tag_fails_without_main_fallback(self):
        for refs in ("", f"{'a' * 40}\trefs/heads/main\n", "invalid\trefs/tags/nightly\n"):
            with self.subTest(refs=refs), self.assertRaises(ValueError):
                compatibility.resolve_nightly_revision(refs)

    def test_remote_query_only_requests_official_nightly(self):
        with patch.object(compatibility.subprocess, "check_output", return_value=f"{'e' * 40}\trefs/tags/nightly\n") as query:
            self.assertEqual(compatibility.latest_nightly("https://example.test/horizon"), "e" * 40)
        self.assertEqual(query.call_args.args[0], ["git", "ls-remote", "https://example.test/horizon", "refs/tags/nightly", "refs/tags/nightly^{}"])


class PinCheckTests(unittest.TestCase):
    compat = {
        "horizon_repository": "https://example.test/horizon", "horizon_revision": "a" * 40, "horizon_channel": "nightly",
        "sunrise": {"repository": "https://example.test/sunrise", "revision": "b" * 40, "channel": "dev"},
    }

    def check(self, horizon, sunrise, strict):
        with patch.object(compatibility, "latest_nightly", return_value=horizon), \
                patch.object(compatibility, "latest_sunrise_dev", return_value=sunrise):
            return compatibility.check_pins(self.compat, strict)

    def test_current_pins_pass_and_both_are_reported(self):
        lines, errors = self.check("a" * 40, "b" * 40, True)
        self.assertEqual(errors, [])
        self.assertEqual(len(lines), 2)

    def test_stale_horizon_is_always_an_error(self):
        _, errors = self.check("c" * 40, "b" * 40, False)
        self.assertEqual(len(errors), 1)
        self.assertIn("Horizon pin", errors[0])

    def test_stale_sunrise_warns_unless_strict(self):
        lines, errors = self.check("a" * 40, "c" * 40, False)
        self.assertEqual(errors, [])
        self.assertTrue(any(line.startswith("warning: Sunrise pin") for line in lines))
        _, errors = self.check("a" * 40, "c" * 40, True)
        self.assertEqual(len(errors), 1)

    def test_both_stale_pins_are_reported_together(self):
        _, errors = self.check("c" * 40, "d" * 40, True)
        self.assertEqual(len(errors), 2)

    def test_sunrise_only_never_contacts_horizon(self):
        with patch.object(compatibility, "latest_nightly") as nightly, \
                patch.object(compatibility, "latest_sunrise_dev", return_value="b" * 40) as query:
            lines, errors = compatibility.check_pins(self.compat, True, sunrise_only=True)
        query.assert_called_once_with(self.compat["sunrise"]["repository"])
        self.assertEqual(errors, [])
        nightly.assert_not_called()
        self.assertIn("Sunrise Dev build: " + "b" * 40, lines)

    def test_sunrise_only_still_rejects_a_stale_sunrise_pin(self):
        with patch.object(compatibility, "latest_sunrise_dev", return_value="c" * 40) as query:
            _, errors = compatibility.check_pins(self.compat, True, sunrise_only=True)
        query.assert_called_once_with(self.compat["sunrise"]["repository"])
        self.assertEqual(len(errors), 1)
        self.assertIn("Sunrise pin", errors[0])


class DevPinTests(unittest.TestCase):
    repository = "https://github.com/example/sunrise"

    def test_selects_latest_by_publication_time_across_pages(self):
        older = {"tag_name": "dev-2026-12-02-aaaaaaa", "published_at": "2026-12-03T00:30:00Z"}
        latest = {"tag_name": "dev-2026-12-02-bbbbbbb", "published_at": "2026-12-03T00:51:00Z"}
        draft = {"tag_name": "dev-2026-12-03-ccccccc", "published_at": "2026-12-04T00:00:00Z", "draft": True}
        nightly = {"tag_name": "nightly", "published_at": "2026-12-04T00:00:00Z"}
        first_page = [older, draft] + [nightly] * 98
        responses = [BytesIO(json.dumps(page).encode()) for page in (first_page, [latest])]
        with patch.object(compatibility, "urlopen", side_effect=responses) as query, \
                patch.object(compatibility, "tag_revision", return_value="b" * 40) as revision:
            self.assertEqual(compatibility.latest_sunrise_dev(self.repository), "b" * 40)
        self.assertEqual(query.call_count, 2)
        revision.assert_called_once_with(self.repository, "refs/tags/dev-2026-12-02-bbbbbbb")

    def test_rate_limit_uses_the_public_release_feed(self):
        atom = b"""<feed xmlns="http://www.w3.org/2005/Atom">
          <entry><id>repo/dev-2026-12-02-bbbbbbb</id><updated>2026-12-03T00:51:00Z</updated></entry>
          <entry><id>repo/nightly</id><updated>2026-12-04T00:00:00Z</updated></entry>
        </feed>"""
        limited = HTTPError("https://api.github.com/", 403, "rate limited", {}, None)
        with patch.object(compatibility, "urlopen", side_effect=[limited, BytesIO(atom)]) as query, \
                patch.object(compatibility, "tag_revision", return_value="b" * 40) as revision:
            self.assertEqual(compatibility.latest_sunrise_dev(self.repository), "b" * 40)
        self.assertEqual(query.call_args.args[0], self.repository + "/releases.atom")
        revision.assert_called_once_with(self.repository, "refs/tags/dev-2026-12-02-bbbbbbb")

    def test_fails_without_a_published_dev_release(self):
        with patch.object(compatibility, "urlopen", return_value=BytesIO(b"[]")):
            with self.assertRaisesRegex(ValueError, "no published Sunrise Dev release"):
                compatibility.latest_sunrise_dev(self.repository)

    def test_dev_tag_peels_to_its_source_commit(self):
        ref = "refs/tags/dev-2026-12-02-bbbbbbb"
        refs = f"{'c' * 40}\t{ref}\n{'b' * 40}\t{ref}^{{}}\n"
        self.assertEqual(compatibility.resolve_tag_revision(refs, ref), "b" * 40)

    def test_matching_revision_with_wrong_channel_fails(self):
        compat = {"sunrise": {"repository": self.repository, "revision": "b" * 40, "channel": "nightly"}}
        with patch.object(compatibility, "latest_sunrise_dev", return_value="b" * 40):
            _, problem = compatibility.sunrise_problem(compat)
        self.assertIn("must target the latest Dev release", problem)


if __name__ == "__main__":
    unittest.main()
