"""Messenger exports: WhatsApp, Telegram, Slack, Discord (spec/04 §15.21–15.24). Invented people."""
from common import FX, wjson, wtext, zip_files

LRM, NNBSP = "‎", " "


def whatsapp():
    lines = [
        f"[03.03.26, 20:58:01] Mara Lind: {LRM}Messages and calls are end-to-end encrypted.",
        "[03.03.26, 21:14:05] Lena Ostrow: Bin unterwegs",
        "[03.03.26, 21:14:40] Mara Lind: Super, bis gleich",
        "[03.03.26, 21:15:02] Lena Ostrow: Kapitel sieben ist fertig.",
        "Ich schicke es dir heute Abend.",
        "Mit den Notizen von letzter Woche.",
        f"{LRM}[03.03.26, 21:16:10] Lena Ostrow: {LRM}<attached: 00000012-PHOTO-2026-03-03-21-16-10.jpg>",
        "[03.03.26, 21:17:00] Mara Lind: Danke! Ich lese es morgen.",
        f"[03.03.26, 21:17:30] Mara Lind: {LRM}Diese Nachricht wurde gelöscht.",
        "[04.03.26, 08:02:00] Lena Ostrow: Guten Morgen",
        "[04.03.26, 08:03:15] Mara Lind: Morgen! Die Szene im Salzwerk ist stark.",
        "[04.03.26, 08:04:00] Lena Ostrow: Freut mich. Zu lang?",
        "[04.03.26, 08:05:12] Mara Lind: Ein bisschen. Streich den zweiten Absatz.",
        "[04.03.26, 08:06:00] Lena Ostrow: Mache ich.",
        f"[04.03.26, 08:06:30] {LRM}Mara Lind hat die Gruppenbeschreibung geändert.",
        "[04.03.26, 12:30:00] Lena Ostrow: Mittag?",
        "[04.03.26, 12:31:00] Mara Lind: 12:45 beim Bahnhof",
        "[04.03.26, 12:31:20] Lena Ostrow: \U0001F44D",
        "[05.03.26, 19:00:00] Mara Lind: Hast du die neue Version?",
        "[05.03.26, 19:02:00] Lena Ostrow: Ja, kommt gleich.",
        "[05.03.26, 19:10:00] Lena Ostrow: Hier:",
        "Kapitel 7, Fassung 3.",
        f"[05.03.26, 19:10:30] Lena Ostrow: {LRM}image omitted",
        "[13.03.26, 22:00:00] Mara Lind: Gute Nacht",
        "[13.03.26, 22:00:30] Lena Ostrow: Nacht!",
    ]
    assert len(lines) == 25
    chat = "\n".join(lines) + "\n"
    photo = b"\xff\xd8\xff\xe0invented-photo\xff\xd9"
    wtext(FX / "whatsapp/ios_de/_chat.txt", chat)
    zip_files(FX / "whatsapp/ios_de.zip", {"_chat.txt": chat, "00000012-PHOTO-2026-03-03-21-16-10.jpg": photo})
    en = []
    for k in range(20):
        h, m = 9 + k // 3, (k * 7) % 60
        ampm = "AM" if h < 12 else "PM"
        hh = h if h <= 12 else h - 12
        who = "Lena Ostrow" if k % 2 == 0 else "Theo Brandt"
        en.append(f"3/{3 + k // 10}/26, {hh}:{m:02d}{NNBSP}{ampm} - {who}: Message {k + 1} about the bakery order")
    wtext(FX / "whatsapp/android_en_us.txt", "\n".join(en) + "\n")
    amb = [
        "03/04/26, 21:14 - Lena Ostrow: Is this March or April?",
        "05/06/26, 08:00 - Sam Okafor: Ambiguous on purpose",
        "07/08/26, 10:30 - Lena Ostrow: Every field is at most 12",
        "11/12/26, 18:45 - Sam Okafor: So the hub must ask",
    ]
    wtext(FX / "whatsapp/ambiguous.txt", "\n".join(amb) + "\n")


def telegram():
    full = {
        "personal_information": {"user_id": 1001, "first_name": "Lena", "last_name": "Ostrow"},
        "chats": {"list": [
            {"name": "Sam Okafor", "type": "personal_chat", "id": 2002, "messages": [
                {"id": 1, "type": "service", "date": "2026-03-03T20:00:00", "date_unixtime": "1772564400", "actor": "Sam Okafor", "action": "phone_call"},
                {"id": 2, "type": "message", "date": "2026-03-03T21:14:05", "date_unixtime": "1772568845", "from": "Sam Okafor", "from_id": "user2002",
                 "text": ["See the spec: ", {"type": "link", "text": "https://example.invalid/spec"}, " - page 3."], "text_entities": []},
                {"id": 3, "type": "message", "date": "2026-03-03T21:15:00", "date_unixtime": "1772568900", "from": "Lena Ostrow", "from_id": "user1001",
                 "text": "Thanks, I read it tonight.", "text_entities": [], "reply_to_message_id": 2},
                {"id": 4, "type": "message", "date": "2026-03-03T21:16:00", "date_unixtime": "1772568960", "from": "Lena Ostrow", "from_id": "user1001",
                 "forwarded_from": "Atlas Updates", "text": "Release 2.1 is out.", "text_entities": []},
            ]},
            {"name": "Saved Messages", "type": "saved_messages", "id": 1001, "messages": [
                {"id": 10, "type": "message", "date": "2026-03-04T07:00:00", "date_unixtime": "1772604000", "from": "Lena Ostrow", "from_id": "user1001",
                 "text": "Idea: printed yearly edition of Field Notes.", "text_entities": []},
            ]},
        ]},
    }
    wjson(FX / "telegram/full/result.json", full)


def slack():
    users = [
        {"id": "U01LENA", "name": "lena", "real_name": "Lena Ostrow", "profile": {"display_name": "lena", "email": "lena@example.invalid"}},
        {"id": "U02JONAS", "name": "jonas", "real_name": "Jonas Keller", "profile": {"display_name": "jonas", "email": "jonas@example.invalid"}},
        {"id": "U03SAM", "name": "sam", "real_name": "Sam Okafor", "profile": {"display_name": "sam", "email": "sam@example.invalid"}},
        {"id": "B01BOT", "name": "deploybot", "real_name": "Deploy Bot", "is_bot": True, "profile": {"display_name": "deploybot"}},
    ]
    channels = [{"id": "C01GEN", "name": "general", "created": 1772485200, "members": ["U01LENA", "U02JONAS", "U03SAM"]}]
    day = [
        {"type": "message", "subtype": "channel_join", "user": "U03SAM", "text": "<@U03SAM> has joined the channel", "ts": "1772568000.000100"},
        {"type": "message", "user": "U02JONAS", "text": "<@U01LENA> can you check <#C01GEN|general> for <https://example.invalid/brief|the brief>?",
         "ts": "1772568845.000200", "reply_count": 1, "thread_ts": "1772568845.000200"},
        {"type": "message", "user": "U01LENA", "text": "On it &amp; will reply &lt;today&gt;.", "ts": "1772568900.000300", "thread_ts": "1772568845.000200"},
        {"type": "message", "subtype": "bot_message", "bot_id": "B01BOT", "text": "Deploy of harbor finished.", "ts": "1772569000.000400"},
        {"type": "message", "user": "U03SAM", "text": "Rate goes to 110 CHF next month.", "ts": "1772569100.000500",
         "reactions": [{"name": "+1", "users": ["U01LENA"], "count": 1}]},
    ]
    zip_files(FX / "slack/export.zip", {"users.json": users, "channels.json": channels, "general/2026-03-03.json": day})


def discord():
    base = FX / "discord/package/messages"
    wjson(base / "index.json", {"123": "atlas-dev"})
    wjson(base / "c123/channel.json", {"id": "123", "type": 0, "name": "atlas-dev", "guild": {"id": "900", "name": "Atlas Builders"}})
    texts = ["Pushed the merge fix", "Anyone seen flaky replication tests?", "Fixed: vector clocks, not wall time",
             'Release notes are up, ""v2.1""', "Logging off"]
    rows = ["ID,Timestamp,Contents,Attachments"]
    for k, t in enumerate(texts):
        rows.append(f'{9000 + k},2026-03-0{3 + k // 3} 2{k}:14:05.123000+00:00,"{t}",')
    wtext(base / "c123/messages.csv", "\n".join(rows) + "\n")


def build():
    whatsapp()
    telegram()
    slack()
    discord()
