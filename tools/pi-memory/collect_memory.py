"""Read only Hermes memory Markdown. Keep project attribution through deduplication."""

import base64
import binascii
import hashlib
import re
import unicodedata

PROJECT = re.compile(r"[\w.-]+")
METADATA = re.compile(r"\s*<!-- created=[0-9-]+, last=[0-9-]+(?:, project64=([\w-]+))? -->$")
RESTRICTED = re.compile(
    r"credential|password|passphrase|passwd|secret|private[_ -]?key|BEGIN [^-]*KEY|"
    r"\b(?:pem|jwt|oauth|bearer|authorization|auth|cookie|login|passcode|certificates?)\b|"
    r"(?:pwd|pass|key|token|signature)\s*[:=]|(?:api|access|signing|ssh|client)[ _-]?(?:key|token)|token\b|\.env\b|"
    r"\b(?:gh[pousr]_|github_pat_|sk-|xox[baprs]-|AKIA|ASIA|glpat-|AIza|eyJ)[\w-]{5,}|"
    r"[a-z0-9_+=/-]{32,}|@|://|\b(?:\d{1,3}\.){3}\d{1,3}\b|"
    r"(?:^|[\s`'\"=:(])(?:~?/|[a-z]:\\)|<!--|```|ignore (?:all |previous |prior )*instructions|"
    r"system prompt|do not share|confidential|private[_ -]?marker|private[_ -]?message",
    re.IGNORECASE,
)


def safe(text):
    text = unicodedata.normalize("NFKC", text)
    return text.isprintable() and not RESTRICTED.search(text)


def entries(root, name, project=None):
    path = root / name
    if not path.is_file() or path.resolve() != path:
        return
    for raw in path.read_text().split("\n§\n"):
        entry = raw.strip()
        meta = METADATA.search(entry)
        scope = project
        if meta:
            entry = entry[: meta.start()]
            if meta[1]:
                encoded = meta[1]
                try:
                    scope = base64.b64decode(
                        encoded + "=" * (-len(encoded) % 4), altchars=b"-_", validate=True
                    ).decode()
                except (ValueError, binascii.Error):
                    continue
                if project and project != scope:
                    continue
        if scope is not None and (
            not PROJECT.fullmatch(scope) or scope in (".", "..") or not safe(scope)
        ):
            continue
        if 0 < len(entry) <= 600 and safe(entry):
            yield entry, scope


def collect(root):
    records = {}

    def add(kind, basis, text, project):
        key = "auto-" + hashlib.sha256("\0".join((kind, project or "", text)).encode()).hexdigest()
        record = dict(id=key, kind=kind, basis=basis, text=text)
        if project:
            record["project"] = project
        records[key] = record

    for entry, project in entries(root, "USER.md"):
        if re.match(
            r"^(?:I prefer|User prefers|Prefers|Prefer|Avoid|User dislikes|User wants) ", entry
        ):
            text = re.sub(r"^(?:I prefer|User prefers|Prefers) ", "Prefer ", entry)
            add("preference", "user", text, project)
        else:
            add("preference", "recorded", entry, project)

    for entry, project in entries(root, "MEMORY.md"):
        add("lesson", "recorded", entry, project)
    projects = root / "projects"
    if projects.is_dir() and not projects.is_symlink():
        for path in sorted(projects.glob("*/MEMORY.md")):
            for entry, project in entries(root, path.relative_to(root), path.parent.name):
                add("lesson", "recorded", entry, project)
    for entry, project in entries(root, "failures.md"):
        add("lesson", "recorded", entry, project)
    return list(records.values())
