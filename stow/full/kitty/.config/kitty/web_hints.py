"""Use Kitty's hyperlink picker for both visible web URLs and OSC 8 web links."""

import re
from urllib.parse import urlsplit

OSC8 = re.compile(r"\x1b\]8;([^;\x07\x1b]*);([^\x07\x1b]*)(?:\x07|\x1b\\)")
ANSI = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\))")
WEB_URL = re.compile(r"(?<![\w+.-])https?://[^\s<>\x00-\x1f\x7f\"']+", re.IGNORECASE)
CLOSE = "\x1b]8;;\x1b\\"


def is_web_url(url):
    if any(char.isspace() or ord(char) < 32 or ord(char) == 127 for char in url):
        return False
    try:
        parts = urlsplit(url)
        return parts.scheme in ("http", "https") and bool(parts.hostname)
    except ValueError:
        return False


def osc8_start(url, params=""):
    return f"\x1b]8;{params};{url}\x1b\\"


def link_plain_urls(text):
    # Kitty uses carriage returns for soft wraps. Keep them in the label,
    # but not in the URL passed to the browser.
    starts = [i for i, char in enumerate(text) if char != "\r"]
    joined = text.replace("\r", "")
    output, offset = [], 0
    for match in WEB_URL.finditer(joined):
        url = match[0].rstrip(".,;:!?")
        for left, right in (("(", ")"), ("[", "]"), ("{", "}")):
            while url.endswith(right) and url.count(right) > url.count(left):
                url = url[:-1]
        if is_web_url(url):
            start, end = starts[match.start()], starts[match.start() + len(url) - 1] + 1
            output.extend((text[offset:start], osc8_start(url), text[start:end], CLOSE))
            offset = end
    return "".join((*output, text[offset:]))


def web_links_as_osc8(text):
    output, offset, target, web_link = [], 0, "", False
    for match in OSC8.finditer(text):
        label = ANSI.sub("", text[offset:match.start()])
        output.append(label if target else link_plain_urls(label))
        if web_link:
            output.append(CLOSE)
        params, target = match.groups()
        web_link = is_web_url(target)
        if web_link:
            output.append(osc8_start(target, params))
        offset = match.end()
    rest = ANSI.sub("", text[offset:])
    output.append(rest if target else link_plain_urls(rest))
    return "".join(output)


def main(args):
    pass  # Kitty requires an entry point even for a no-UI kitten.


def handle_result(args, result, target_window_id, boss):
    if window := boss.window_id_map.get(target_window_id):
        text = window.as_text(as_ansi=True, add_wrap_markers=True)
        boss.run_kitten_with_metadata(
            "hints", ("--type=hyperlink", *args[1:]), input_data=web_links_as_osc8(text), window=window
        )


handle_result.no_ui = True
