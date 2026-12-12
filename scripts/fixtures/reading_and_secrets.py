"""Kindle, Readwise (spec/04 §15.19–15.20) and the redaction fixtures (§9.2–9.3). Synthetic secrets only."""
import hashlib
import string

from common import FX, wtext

B62 = string.ascii_letters + string.digits


def fake(seed: str, n: int, alphabet: str = B62) -> str:
    """Deterministic pseudo-random string; never a real credential."""
    out, i = [], 0
    while len(out) < n:
        for b in hashlib.sha256(f"{seed}:{i}".encode()).digest():
            out.append(alphabet[b % len(alphabet)])
        i += 1
    return "".join(out[:n])


def kindle():
    sep = "=========="
    entries = [
        ("Deep Focus (Ada Byron)", "- Your Highlight on page 41 | Location 612-615 | Added on Monday, 2 March 2026 21:14:05", "Clarity about what matters provides clarity about what does not."),
        ("Deep Focus (Ada Byron)", "- Your Highlight on page 41 | Location 612-619 | Added on Monday, 2 March 2026 21:16:30", "Clarity about what matters provides clarity about what does not. Protect the morning."),
        ("Deep Focus (Ada Byron)", "- Your Note on page 41 | Location 615 | Added on Monday, 2 March 2026 21:17:10", "Use this for the Atlas focus blocks."),
        ("Deep Focus (Ada Byron)", "- Your Bookmark on page 50 | Location 700 | Added on Monday, 2 March 2026 21:20:00", ""),
        ("Langsame Werkzeuge (Ines Varga)", "- Ihre Markierung auf Seite 12 | Position 180-184 | Hinzugefügt am Dienstag, 3. März 2026 08:05:11", "Ein Werkzeug ist langsam, wenn es Denken erzwingt."),
        ("Langsame Werkzeuge (Ines Varga)", "- Ihre Notiz auf Seite 12 | Position 184 | Hinzugefügt am Dienstag, 3. März 2026 08:06:00", "Passt zum Essay über Slow Tools."),
    ]
    body = "\r\n".join(f"{t}\r\n{meta}\r\n\r\n{text}\r\n{sep}" for t, meta, text in entries) + "\r\n"
    wtext(FX / "kindle/My Clippings.txt", "﻿" + body)


def readwise():
    head = "Highlight,Book Title,Book Author,Amazon Book ID,Note,Color,Tags,Location Type,Location,Highlighted at,Document tags"
    rows = [
        '"Clarity about what matters provides clarity about what does not. Protect the morning.",Deep Focus,Ada Byron,B0INVENT01,,yellow,focus,location,612,2026-03-02 20:16:30+00:00,',
        '"Small tools compose.",Unix Notes,Ken Rivers,B0INVENT02,"Like Lantern",blue,,location,90,2026-03-05 19:00:00+00:00,cli',
        '"Write the test first.",Craft of Code,Ana Ruiz,B0INVENT03,,yellow,testing,page,33,2026-03-06 18:30:00+00:00,',
        '"Names are interfaces.",Craft of Code,Ana Ruiz,B0INVENT03,"rename the merge queue",pink,naming,page,58,2026-03-06 18:45:00+00:00,',
        '"A garden is a slow conversation.",Beds and Borders,Theo Lind,,,green,,location,1200,2026-03-07 07:10:00+00:00,garden',
        '"Rest is part of training.",Run Smarter,Dr. Aylin Weiss,B0INVENT05,,yellow,running,location,450,2026-03-08 06:00:00+00:00,',
    ]
    wtext(FX / "readwise/export.csv", head + "\n" + "\n".join(rows) + "\n")


def iban_ch() -> str:
    """Swiss IBAN with a valid mod-97 check (bank code 00762 is invented for tests)."""
    bban = "00762011623852957"
    digits = "".join(str(int(c, 36)) for c in bban + "CH00")
    check = 98 - int(digits) % 97
    s = f"CH{check:02d}{bban}"
    return " ".join(s[i:i + 4] for i in range(0, len(s), 4))


def luhn_card(prefix: str = "4111", length: int = 16) -> str:
    body = prefix + "5" * (length - len(prefix) - 1)
    total = 0
    for i, d in enumerate(reversed(body)):
        n = int(d)
        if i % 2 == 0:
            n = n * 2 - 9 if n * 2 > 9 else n * 2
        total += n
    num = body + str((10 - total % 10) % 10)
    return " ".join(num[i:i + 4] for i in range(0, len(num), 4))


def ahv() -> str:
    body = "756123456789"
    s = sum(int(d) * (3 if i % 2 else 1) for i, d in enumerate(body))
    num = body + str((10 - s % 10) % 10)
    return f"{num[:3]}.{num[3:7]}.{num[7:11]}.{num[11:]}"


def secrets():
    b58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
    words = "abandon ability able about above absent absorb abstract absurd abuse access accident"
    pos = [
        ("private_key", "-----BEGIN OPENSSH PRIVATE KEY-----\\n" + fake("pk", 64, B62 + "+/") + "\\n-----END OPENSSH PRIVATE KEY-----"),
        ("crypto_key", "xprv" + fake("xprv", 107, b58)),
        ("crypto_key", f"seed phrase: {words}"),
        ("api_key", "sk-ant-api03-" + fake("ant", 40, B62 + "_-")),
        ("api_key", "sk-proj-" + fake("oai", 48, B62 + "_-")),
        ("token", "ghp_" + fake("gh", 36)),
        ("token", "github_pat_" + fake("ghpat", 60, B62 + "_")),
        ("token", "glpat-" + fake("gl", 24, B62 + "_-")),
        ("api_key", "AKIA" + fake("aws", 16, string.ascii_uppercase + string.digits)),
        ("api_key", "aws_secret_access_key = " + fake("awssec", 40, B62 + "/+")),
        ("api_key", "AIza" + fake("goog", 35, B62 + "_-")),
        ("token", "ya29." + fake("ya", 40, B62 + "_-")),
        ("token", "xoxb-" + fake("slack", 30, B62 + "-")),
        ("api_key", "sk_live_" + fake("stripe", 28)),
        ("api_key", "SG." + fake("sg1", 22, B62 + "_-") + "." + fake("sg2", 43, B62 + "_-")),
        ("token", "npm_" + fake("npm", 36)),
        ("token", "hf_" + fake("hf", 34)),
        ("token", "1234567890:" + fake("tg", 35, B62 + "_-")),
        ("token", "M" + fake("dc1", 24, B62 + "_-") + "." + fake("dc2", 6, B62 + "_-") + "." + fake("dc3", 30, B62 + "_-")),
        ("token", "eyJ" + fake("j1", 20, B62 + "_-") + ".eyJ" + fake("j2", 30, B62 + "_-") + "." + fake("j3", 30, B62 + "_-")),
        ("token", "Authorization: Bearer " + fake("auth", 40, B62 + "._-")),
        ("token", "bearer " + fake("bear", 40)),
        ("connection_string", "postgres://atlas:" + fake("pg", 16) + "@db.example.invalid:5432/atlas"),
        ("api_key", "AccountKey=" + fake("az", 86, B62 + "+/") + "=="),
        ("password", "password: " + fake("pw", 14)),
        ("password", "export OPENAI_API_KEY=" + fake("env", 30)),
        ("iban", iban_ch()),
        ("card", luhn_card()),
        ("gov_id", ahv()),
        ("gov_id", "SSN 123-45-6789"),
        ("phone", "+41 79 123 45 67"),
        ("phone", "Natel 079 123 45 67"),
        ("phone", "Telefon 030 12345678"),
        ("token", fake("entropy", 40)),
    ]
    extra = [("api_key", "sk-ant-admin01-" + fake(f"x{k}", 40, B62 + "_-")) for k in range(6)] + \
            [("password", f"Passwort = {fake(f'p{k}', 12)}") for k in range(6)]
    lines = [f"{v}  # expect: {t}" for t, v in pos + extra]
    assert len(lines) >= 45
    wtext(FX / "redaction/secrets_positive.txt", "# one synthetic secret per rule 1-33 of spec/04 §9.2, then extras; none of these is real\n" + "\n".join(lines) + "\n")
    neg = [
        "commit 4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        "sha256 e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "uuid 6c1f0a52-1b7e-4a6a-9d55-2f1e7b0c9a11",
        "/Users/lena/code/atlas/src/merge/vector_clock.rs",
        "ReplicationConflictResolverFactoryBuilderImpl",
        "AbstractSingletonProxyFactoryBeanConfigurationLoader",
        "version 2.1.300-beta.4+build.20260303",
        "password: process.env.DB_PASSWORD",
        "password: ********",
        "api_key: ${API_KEY}",
        "token: <your token here>",
        "18,932 entries in 9 months",
        "Busiest at 19:00, most of all Business at 20:00.",
        "8400 Winterthur, 8001 Zürich",
        "ISBN 978-3-16-148410-0",
        "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==",
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl lena@laptop",
        "lena@example.invalid",
        "Order 4111 is ready",
        "Call me at 9 tomorrow",
        "Invoice 2026-0313 due 30 days",
        "The year 1990 and the year 2026",
        "price 1,850 CHF",
        "room 0123",
        "IBAN goes here: CH00 0000",
        "card ending 4242",
        "test result: ok. 120 passed; 0 failed",
        "merge::empty_log expects 3 rows",
        "https://example.invalid/page?ref=newsletter&utm_source=x",
        "git checkout -b fix/merge-loop-empty-log",
        "localhost:5178 and 127.0.0.1:7788",
        "RFC 9162 section 2.1.3.2",
        "chapter seven, scene four",
        "0.62 opacity and 1200 ms",
        "#FF3B6B lesson colour",
        "rgba(255,255,255,0.14)",
        "ULID 01JF8ZQ4M3V6W9X2Y5Z7A8B9CD",
        "rec_01JF8ZQ4M3V6W9X2Y5Z7A8B9CD",
        "x'00000000000000000000000000000000'",
        "the quick brown fox jumps over the lazy dog again and again",
        "ThisIsALongCamelCaseIdentifierForTesting",
        "SELECT count(*) FROM records WHERE hidden = 0",
        "PRAGMA journal_mode = WAL",
        "Monday, 2 March 2026 21:14:05",
        "03.03.26, 21:14:05",
        "47.37 N, 8.54 E",
        "+1 more reaction",
        "step 3 of 12",
        "UTC+5:45 and UTC-10",
        "temperature 14 C",
        "60 fps, p99 14.1 ms",
        "token_count 812",
        "password reset link sent",
        "the secret ingredient is salt",
        "api key rotation is on the roadmap",
        "Bearer token handling explained",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "0123456789012345678901234567890123456789",
        "Kapitel 7, Fassung 3",
        "BIP-39 is a word list standard",
    ]
    assert len(neg) >= 60
    wtext(FX / "redaction/secrets_negative.txt", "\n".join(neg) + "\n")


def build():
    kindle()
    readwise()
    secrets()
