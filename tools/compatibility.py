#!/usr/bin/env python3
"""Check the latest Horizon Nightly and Sunrise Dev pins, or refresh them from upstream checkouts.

Refresh before each task: python tools/compatibility.py --update --horizon PATH
and, for the Sunrise target: python tools/compatibility.py --update-sunrise --sunrise PATH
This updates identity and source hashes, not API adapters: native validation is required.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
NIGHTLY_REF = "refs/tags/nightly"
DEV_TAG = re.compile(r"dev-\d{4}-\d{2}-\d{2}-[0-9a-f]{7,40}")


def resolve_tag_revision(refs, ref):
    """Use the published tag's source commit, peeling annotated tags."""
    entries = dict(line.split()[::-1] for line in refs.splitlines() if line.strip())
    revision = entries.get(ref + "^{}", entries.get(ref, ""))
    if re.fullmatch(r"[0-9a-f]{40}", revision) is None:
        raise ValueError(f"published tag {ref} is missing or has an invalid source revision")
    return revision


def resolve_nightly_revision(refs):
    return resolve_tag_revision(refs, NIGHTLY_REF)


def tag_revision(repository, ref):
    refs = subprocess.check_output(
        ["git", "ls-remote", repository, ref, ref + "^{}"], text=True
    )
    return resolve_tag_revision(refs, ref)


def latest_nightly(repository):
    return tag_revision(repository, NIGHTLY_REF)


def recent_dev_releases(repository):
    """Use GitHub's public release feed when its REST API is rate-limited."""
    with urlopen(f"{repository}/releases.atom", timeout=30) as response:
        feed = ElementTree.parse(response)
    atom = {"a": "http://www.w3.org/2005/Atom"}
    releases = []
    for entry in feed.findall("a:entry", atom):
        tag = entry.findtext("a:id", "", atom).rsplit("/", 1)[-1]
        updated = entry.findtext("a:updated", "", atom)
        if updated and DEV_TAG.fullmatch(tag):
            releases.append((updated, tag))
    return releases


def published_dev_releases(owner_and_repo):
    headers = {"Accept": "application/vnd.github+json"}
    candidates = []
    page = 1
    while True:
        url = f"https://api.github.com/repos/{owner_and_repo}/releases?per_page=100&page={page}"
        with urlopen(Request(url, headers=headers), timeout=30) as response:
            releases = json.load(response)
        candidates.extend(
            (release["published_at"], release["tag_name"])
            for release in releases
            if release.get("published_at") and not release.get("draft")
            and DEV_TAG.fullmatch(release.get("tag_name", ""))
        )
        if len(releases) < 100:
            break
        page += 1
    return candidates


def latest_sunrise_dev(repository):
    owner_and_repo = repository.removeprefix("https://github.com/")
    if re.fullmatch(r"[A-Za-z0-9_-]+/[A-Za-z0-9_-]+", owner_and_repo) is None:
        raise ValueError("Sunrise repository must be a GitHub repository URL")
    try:
        candidates = published_dev_releases(owner_and_repo)
    except HTTPError as error:
        if error.code not in (403, 429):
            raise
        error.close()
        candidates = recent_dev_releases(repository)
    if not candidates:
        raise ValueError("no published Sunrise Dev release found")
    _, tag = max(candidates)
    return tag_revision(repository, "refs/tags/" + tag)


def refresh_sunrise(compat, checkout):
    """Pin the latest Sunrise Dev commit and the hashes of the sources the adapter reads."""
    sunrise = compat["sunrise"]
    if checkout is None or not (checkout / ".git").exists():
        raise SystemExit("--update-sunrise needs --sunrise pointing to an existing Sunrise Git checkout")
    latest = latest_sunrise_dev(sunrise["repository"])
    subprocess.run(["git", "-C", str(checkout), "fetch", "--depth=1", sunrise["repository"], latest], check=True)
    for source in sunrise["source_sha256"]:
        data = subprocess.check_output(["git", "-C", str(checkout), "show", f"{latest}:{source}"])
        sunrise["source_sha256"][source] = hashlib.sha256(data).hexdigest()
    previous, sunrise["revision"], sunrise["channel"] = sunrise["revision"], latest, "dev"
    return previous, latest


def horizon_problem(compat):
    """The published Horizon Nightly and what is wrong with the pin, if anything."""
    latest = latest_nightly(compat["horizon_repository"])
    if compat["horizon_revision"] != latest or compat.get("horizon_channel") != "nightly":
        return latest, (f"Horizon pin {compat['horizon_revision']} must target official Nightly {latest}; "
                        "refresh compatibility and validate before release.")
    return latest, None


def sunrise_problem(compat):
    sunrise = compat.get("sunrise")
    if sunrise is None:
        return None, None
    latest = latest_sunrise_dev(sunrise["repository"])
    if sunrise["revision"] != latest or sunrise.get("channel") != "dev":
        return latest, (f"Sunrise pin {sunrise['revision']} must target the latest Dev release {latest}; "
                        "refresh compatibility and validate before a Sunrise release.")
    return latest, None


def check_pins(compat, strict_sunrise, sunrise_only=False):
    """Check selected pins. A stale Sunrise pin is a warning unless strict_sunrise.
    sunrise_only avoids contacting Horizon during an upstream outage."""
    lines, errors = [], []
    if sunrise_only:
        lines.append("Horizon pin check skipped (--sunrise-only).")
    else:
        latest, problem = horizon_problem(compat)
        if problem:
            errors.append(problem)
        else:
            lines.append(f"Horizon official Nightly: {latest}")
    latest, problem = sunrise_problem(compat)
    if problem:
        (errors if strict_sunrise else lines).append(problem if strict_sunrise else "warning: " + problem)
    elif latest:
        lines.append(f"Sunrise Dev build: {latest}")
    return lines, errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--update", action="store_true")
    parser.add_argument("--horizon", type=Path)
    parser.add_argument("--update-sunrise", action="store_true")
    parser.add_argument("--sunrise", type=Path)
    parser.add_argument("--sunrise-only", action="store_true", help="check only Sunrise without contacting Horizon")
    parser.add_argument("--strict-sunrise", action="store_true", help="fail when the Sunrise pin is not the latest published Dev build")
    args = parser.parse_args()
    if args.sunrise_only and (args.update or args.update_sunrise):
        parser.error("--sunrise-only is a check-only option")
    path = ROOT / "compatibility.json"
    compat = json.loads(path.read_text(encoding="utf-8"))
    if args.update_sunrise:
        previous, latest = refresh_sunrise(compat, args.sunrise)
        path.write_text(json.dumps(compat, indent=2) + "\n", encoding="utf-8")
        print(f"Sunrise Dev {previous[:7]} -> {latest[:7]}; stage the Sunrise target and compile it before release.")
        return
    if not args.update:
        lines, errors = check_pins(compat, args.strict_sunrise, args.sunrise_only)
        print("\n".join(lines))
        if errors:
            raise SystemExit("\n".join(errors))
        return
    repo = compat["horizon_repository"]
    latest = latest_nightly(repo)
    current = compat["horizon_revision"]
    if args.horizon is None or not (args.horizon / ".git").exists():
        parser.error("--update needs --horizon pointing to an existing upstream Git checkout")
    subprocess.run(["git", "-C", str(args.horizon), "fetch", "--depth=1", repo, latest], check=True)
    for source in compat["source_sha256"]:
        data = subprocess.check_output(["git", "-C", str(args.horizon), "show", f"{latest}:{source}"])
        compat["source_sha256"][source] = hashlib.sha256(data).hexdigest()
    compat["horizon_revision"] = latest
    compat["horizon_channel"] = "nightly"
    path.write_text(json.dumps(compat, indent=2) + "\n", encoding="utf-8")
    manifest = ROOT / "mixins/draimhorizon/horizon-mixin.toml"
    manifest.write_text(manifest.read_text(encoding="utf-8").replace(current, latest), encoding="utf-8")
    print(f"Horizon official Nightly {current[:7]} -> {latest[:7]}; apply mixins and compile the real client before release.")


if __name__ == "__main__":
    main()
