"""Note sources: Obsidian, Evernote, Google Keep, Day One (spec/04 §15.10–15.17)."""
import base64
import hashlib

from common import FX, wjson, wtext, zip_files

V = FX / "obsidian/vault"


def obsidian():
    wjson(V / ".obsidian/daily-notes.json", {"format": "YYYY-MM-DD", "folder": "Journal", "template": ""})
    wjson(V / ".obsidian/app.json", {"userIgnoreFilters": ["Archive/"]})
    wtext(V / "Atlas.md", "---\ntags: [atlas, sync]\naliases: [Atlas engine]\ncreated: 2026-01-15T09:12:00+01:00\n---\n\n# Atlas\n\nThe sync engine. See [[Merge queue]], [[Merge queue|the queue]], [[Merge queue#Design]],\n[[Merge queue#^q1]], ![[board.png]] and ![[Merge queue#Design]].\n\n## Open\n\n- [ ] Test empty logs ^t1\n- [x] Pick Tauri\n")
    wtext(V / "Merge queue.md", "---\ntags: atlas, queue\n---\n\n## Design\n\nOrder by vector clock, not wall time. ^q1\n\nInline tag #design/merge and a heading below.\n\n# Not a tag heading\n")
    wtext(V / "Tags edge cases.md", "Real tags: #idea #tag/sub.\nNot tags: `#code` and\n\n```\n#fenced\n```\n\nURL https://example.invalid/page#anchor and issue #123.\n")
    wtext(V / "Links in code.md", "Inline `[[Not a link]]` and fenced:\n\n```md\n[[Also not a link]]\n```\n\nBut [[Atlas]] is.\n")
    wtext(V / "Broken frontmatter.md", "---\ntags: [unclosed\ncreated: yesterday-ish\n---\n\nBody survives a broken frontmatter.\n")
    wtext(V / "Journal/2026-03-03.md", "Long day. Fixed the merge loop. Ran 8 km in the evening.\n")
    wtext(V / "Archive/old.md", "This folder is excluded by userIgnoreFilters and must not be imported.\n")
    wtext(V / "Latin1.md", "Grüsse aus Zürich – Kaffee für 3 €.\n".replace("–", "-").replace("€", "EUR"), encoding="latin-1")
    (V / "board.png").write_bytes(base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="))


def evernote():
    png = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==")
    md5 = hashlib.md5(png).hexdigest()
    enml = lambda body: f'<![CDATA[<?xml version="1.0" encoding="UTF-8"?><!DOCTYPE en-note SYSTEM "http://xml.evernote.com/pub/enml2.dtd"><en-note>{body}</en-note>]]>'
    xml = f'''<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE en-export SYSTEM "http://xml.evernote.com/pub/evernote-export4.dtd">
<en-export export-date="20260303T201405Z" application="Evernote" version="10.x">
  <note>
    <title>Atlas kickoff</title>
    <created>20240115T091200Z</created><updated>20240116T101500Z</updated>
    <tag>work</tag><tag>atlas</tag>
    <note-attributes><author>Lena Hart</author></note-attributes>
    <content>{enml('<div>Kickoff checklist</div><div><en-todo checked="true"/>Book room</div><div><en-todo checked="false"/>Send agenda</div>')}</content>
  </note>
  <note>
    <title>Whiteboard photo</title>
    <created>20240120T180000Z</created><updated>20240120T180000Z</updated>
    <content>{enml(f'<div>Board after the workshop</div><en-media hash="{md5}" type="image/png"/>')}</content>
    <resource><data encoding="base64">{base64.b64encode(png).decode()}</data><mime>image/png</mime><resource-attributes><file-name>board.png</file-name></resource-attributes></resource>
  </note>
  <note>
    <title>Article: Slow tools</title>
    <created>20240201T070000Z</created><updated>20240201T070000Z</updated>
    <note-attributes><source-url>https://example.invalid/slow-tools</source-url><source>web.clip7</source></note-attributes>
    <content>{enml('<div>Someone else wrote this paragraph about slow tools.</div><en-crypt cipher="AES" length="128">U2FsdGVkX19invented</en-crypt>')}</content>
  </note>
</en-export>
'''
    wtext(FX / "evernote/notebook.enex", xml)


def keep():
    k = FX / "google_keep/Takeout/Keep"
    base = {"color": "DEFAULT", "isPinned": False, "isArchived": False, "labels": [{"name": "ideas"}],
            "userEditedTimestampUsec": 1772571600000000, "createdTimestampUsec": 1772485200000000}
    wjson(k / "Atlas ideas.json", {**base, "isTrashed": False, "isPinned": True, "title": "Atlas ideas", "textContent": "Offline mode first\nShare sheet",
                                   "textContentHtml": "<p dir=\"ltr\">Offline mode first</p><p dir=\"ltr\">Share sheet</p>"})
    wjson(k / "Shopping.json", {**base, "isTrashed": False, "title": "Shopping", "listContent": [{"text": "Buy filament", "isChecked": False}, {"text": "Oak boards", "isChecked": True}]})
    wjson(k / "Deleted.json", {**base, "isTrashed": True, "title": "Deleted", "textContent": "This note is in the trash."})
    wjson(k / "Shared plan.json", {**base, "isTrashed": False, "title": "Shared plan", "textContent": "Garden beds by the shed.",
                                   "sharees": [{"isOwner": True, "type": "WRITER", "email": "lena@example.invalid"}, {"isOwner": False, "type": "WRITER", "email": "friend@example.invalid"},
                                               {"isOwner": False, "type": "READER", "email": "other@example.invalid"}]})


def day_one():
    photo = b"\xff\xd8\xff\xe0" + b"invented-jpeg-bytes" + b"\xff\xd9"
    md5 = hashlib.md5(photo).hexdigest()
    journal = {"metadata": {"version": "1.0"}, "entries": [
        {"uuid": "A1B2C3D4E5F60718293A4B5C6D7E8F90", "creationDate": "2026-03-03T07:10:00Z", "modifiedDate": "2026-03-03T07:12:00Z", "timeZone": "Europe/Zurich",
         "text": "Morning run by the lake\\. Cold\\-ish\\.\n\n![](dayone-moment://C3D4)", "starred": False, "tags": ["run"], "isAllDay": False,
         "location": {"localityName": "Zurich", "country": "Switzerland", "latitude": 47.37, "longitude": 8.54},
         "weather": {"temperatureCelsius": 4, "conditionsDescription": "Clear"},
         "photos": [{"identifier": "C3D4", "md5": md5, "type": "jpeg"}]},
        {"uuid": "B1B2C3D4E5F60718293A4B5C6D7E8F91", "creationDate": "2026-03-03T19:30:00Z", "modifiedDate": "2026-03-03T19:30:00Z", "timeZone": "Europe/Zurich",
         "text": "Evening: chapter seven finally moves.", "starred": True, "tags": ["writing"], "isAllDay": False},
        {"uuid": "C1B2C3D4E5F60718293A4B5C6D7E8F92", "creationDate": "2026-03-03T23:40:00Z", "modifiedDate": "2026-03-03T23:40:00Z", "timeZone": "Europe/Zurich",
         "text": "Shortly after midnight in Zurich, still 3 March in UTC.", "starred": False, "tags": [], "isAllDay": False},
    ]}
    zip_files(FX / "day_one/export.zip", {"Journal.json": journal, f"photos/{md5}.jpeg": photo})


def build():
    obsidian(); evernote(); keep(); day_one()
