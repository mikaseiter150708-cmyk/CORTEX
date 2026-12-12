# Writes the invented fixture exports of the phase-8 importers (04 §15, 02 §1). All content invented.
import json, os, sqlite3, sys, zipfile, datetime as dt
root = sys.argv[1]
def ms(s): return int(dt.datetime.fromisoformat(s.replace("Z","+00:00")).timestamp()*1000)
def w(rel, text):
    p = os.path.join(root, rel); os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, "w", encoding="utf-8").write(text)
def zipit(rel, files):
    p = os.path.join(root, rel); os.makedirs(os.path.dirname(p), exist_ok=True)
    with zipfile.ZipFile(p, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in files:
            zi = zipfile.ZipInfo(name, (2026,3,3,21,14,0)); zi.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(zi, data)

# Notion: Markdown & CSV export
A="0a1b2c3d4e5f60718293a4b5c6d7e8f9"; B="1b2c3d4e5f60718293a4b5c6d7e8f90a"; C="2c3d4e5f60718293a4b5c6d7e8f90a1b"; D="3d4e5f60718293a4b5c6d7e8f90a1b2c"
zipit("notion/export.zip", [
 (f"Projects {D}_all.csv", "Name,Status,Created,Owner\nAtlas,Active,\"March 3, 2026 9:12 AM\",Lena Hart\n"),
 (f"Projects {D}.csv", "Name,Status\nAtlas,Active\n"),
 (f"Projects {D}/Atlas {A}.md", f"# Atlas\n\nStatus: Active\nCreated: March 3, 2026 9:12 AM\nOwner: Lena Hart\n\nThe offline mode ships before the share sheet. The plan is in [Launch plan](Atlas%20{A}/Launch%20plan%20{B}.md).\n\n## Risks\n\nSync conflicts on two devices are the biggest open risk; we test them with three invented accounts first.\n"),
 (f"Projects {D}/Atlas {A}/Launch plan {B}.md", "# Launch plan\n\nWeek one: private beta with twelve testers from the Tidepool group, no marketing at all.\n\nWeek two: fix what the testers found, then open the waiting list.\n"),
 (f"Reading list {C}.csv", "Name,Author,Status\nDeep Focus,Ada Byron,Reading\n"),
 (f"Reading list {C}_all.csv", "Name,Author,Status,Created,Notes\nDeep Focus,Ada Byron,Reading,\"March 1, 2026 8:00 PM\",Chapter four on morning blocks is the useful one\nUnix Notes,Ken Rivers,Done,\"February 20, 2026 7:30 AM\",Small tools compose\n"),
])

# Tana: JSON export
t0 = ms("2026-03-03T09:00:00Z")
docs = [
 {"id":"ws","props":{"created":t0-86400000,"name":"Lena's workspace","_docType":"workspace"},"children":["home"]},
 {"id":"home","props":{"created":t0-86400000,"name":"Home","_docType":"home"},"children":["d1","d2"]},
 {"id":"d1","props":{"created":t0,"name":"Atlas kickoff with the Tidepool group","_metaNodeId":"m1"},"children":["n1","n2"]},
 {"id":"n1","props":{"created":t0+60000,"name":"Offline mode ships before the share sheet"},"children":["n3"]},
 {"id":"n3","props":{"created":t0+120000,"name":"Sync conflicts are tested with three invented accounts"}},
 {"id":"n2","props":{"created":t0+180000,"name":"Next check-in on Friday"}},
 {"id":"m1","props":{"_docType":"metanode","_ownerId":"d1"},"children":["tp1"]},
 {"id":"tp1","props":{"_docType":"tuple"},"children":["SYS_A13","tag1"]},
 {"id":"tag1","props":{"name":"meeting","_docType":"tagDef","created":t0-86400000}},
 {"id":"d2","props":{"created":t0+3600000,"name":"Idea: a quiet mode for the launcher that only shows my own notes"}},
]
w("tana/workspace.json", json.dumps({"formatVersion":1,"docs":docs,"editors":[["lena@invented.test",0]],"workspaces":{"ws":"Lena's workspace"}}, indent=1))

# Capacities: Markdown export, object type in the frontmatter
w("capacities/Pages/Atlas roadmap.md", "---\ntype: Page\ncreated: 2026-03-03T09:00:00+01:00\ntags: [atlas, roadmap]\n---\n# Atlas roadmap\n\nOffline mode first, then the share sheet, then the widget. Each step ships alone and gets its own week of testing.\n")
w("capacities/People/Ines Varga.md", "---\ntype: Person\ncreated: 2026-03-02T18:00:00+01:00\nrole: Designer\n---\n# Ines Varga\n\nDesigner on Atlas, prefers written feedback over calls and answers within a day.\n")
w("capacities/DailyNotes/2026-03-03.md", "---\ntype: DailyNote\ncreated: 2026-03-03\n---\nToday I decided that the beta stays private until the sync conflicts are fixed. No exceptions for friends.\n")
w("capacities/Weblinks/Slow tools.md", "---\ntype: Weblink\ncreated: 2026-03-01T20:00:00+01:00\nurl: https://invented.test/slow-tools\n---\nSource: https://invented.test/slow-tools\n\nA tool is slow when it forces thinking, and that is sometimes exactly what a tool should do.\n")

# Logseq: graph folder
w("logseq/logseq/config.edn", "{:meta/version 1\n :preferred-format :markdown\n :journal/page-title-format \"yyyy_MM_dd\"}\n")
w("logseq/logseq/bak/pages/Atlas/2026-03-01T10_00_00.000Z.Desktop.md", "- an old backup copy that must not be imported\n")
w("logseq/pages/Atlas.md", "title:: Atlas\ntags:: project, mobile\n\n- Offline mode ships before the share sheet\n  id:: 6650a1b2-0000-4000-8000-000000000001\n- The share sheet depends on ((6650a1b2-0000-4000-8000-000000000001))\n\t- and on the new sync engine that Ines designs\n")
w("logseq/journals/2026_03_03.md", "- Talked with Ines about the Atlas sync engine, she wants written feedback by Friday\n- TODO write the feedback for [[Atlas]]\n")
w("logseq/journals/2026_03_04.md", "- The private beta stays private until the sync conflicts are fixed\n")

# Roam: JSON export
r0 = ms("2026-03-03T08:30:00Z")
roam = [
 {"title":"Atlas","uid":"pAtlas01","create-time":r0,"edit-time":r0+600000,"children":[
   {"string":"Offline mode ships before the share sheet","uid":"bR000001","create-time":r0+60000,"children":[
     {"string":"Sync conflicts are tested with three invented accounts","uid":"bR000002","create-time":r0+120000}]},
   {"string":"See ((bR000001)) for the order of the launch","uid":"bR000003","create-time":r0+180000}]},
 {"title":"March 3rd, 2026","uid":"03-03-2026","create-time":r0+3600000,"children":[
   {"string":"Wrote down the [[Atlas]] launch order with Ines in the morning","uid":"bR000004","create-time":r0+3600000}]},
]
w("roam/lena-graph.json", json.dumps(roam, indent=1))

# Heptabase: export folder with cards and whiteboards
h0 = "2026-03-02T16:00:00.000Z"
w("heptabase/Card Library/Atlas offline mode.md", "# Atlas offline mode\n\nEverything the person writes must work without a network, and the sync engine catches up later without asking.\n")
w("heptabase/Card Library/Share sheet.md", "# Share sheet\n\nThe share sheet comes after offline mode, because it depends on the same sync engine and its conflict rules.\n")
w("heptabase/All-Data.json", json.dumps({"cards":[
  {"id":"c-0001","title":"Atlas offline mode","createdTime":h0,"lastEditedTime":"2026-03-03T09:00:00.000Z"},
  {"id":"c-0002","title":"Share sheet","createdTime":"2026-03-02T16:20:00.000Z","lastEditedTime":"2026-03-02T16:20:00.000Z"}],
  "whiteboards":[{"id":"w-0001","name":"Atlas launch"}],
  "cardInstances":[{"cardId":"c-0001","whiteboardId":"w-0001","x":120,"y":80,"width":320,"height":200},
                   {"cardId":"c-0002","whiteboardId":"w-0001","x":520,"y":80,"width":320,"height":200}],
  "connections":[{"beginId":"c-0001","endId":"c-0002","whiteboardId":"w-0001"}]}, indent=1))

# Mem: JSON export
w("mem/mems.json", json.dumps({"mems":[
 {"id":"mem_0001","title":"Atlas pricing thoughts","markdown":"# Atlas pricing thoughts\n\nOne price for everyone, no launch discount. The free tier keeps the full record but no sync.","created_at":"2026-03-02T19:40:00Z","updated_at":"2026-03-02T19:45:00Z","collections":["Atlas"]},
 {"id":"mem_0002","title":None,"markdown":"Call the Tidepool group on Thursday about the private beta testers and their devices.","created_at":"2026-03-03T07:05:00Z","updated_at":"2026-03-03T07:05:00Z","collections":[]}]}, indent=1))

# Reflect: JSON export
w("reflect/reflect-export.json", json.dumps({"notes":[
 {"id":"rf-01","subject":"Tue, March 3rd, 2026","text":"Decided that the beta stays private until the sync conflicts are fixed.\n\n- [[Atlas]] launch order is final","created_at":"2026-03-03T20:10:00Z","updated_at":"2026-03-03T20:12:00Z","daily_at":"2026-03-03","tags":["daily"]},
 {"id":"rf-02","subject":"Atlas","text":"# Atlas\n\nA calm note app that works offline first and syncs later without asking.","created_at":"2026-02-27T10:00:00Z","updated_at":"2026-03-01T10:00:00Z","daily_at":None,"tags":["project"]}]}, indent=1))

# mymind: cards.csv with files
w("mymind/cards.csv", "id,type,title,url,content,note,tags,created\n"
  "mm-01,Article,Slow tools,https://invented.test/slow-tools,\"A tool is slow when it forces thinking.\",Fits the essay on calm software for Atlas,\"tools,essay\",2026-03-01T20:00:00Z\n"
  "mm-02,Note,,,\"Ask Ines whether the widget needs its own sync rules before the beta.\",,atlas,2026-03-03T08:15:00Z\n"
  "mm-03,Image,Whiteboard photo,,,The launch order as we drew it,atlas,2026-03-03T10:00:00Z\n")
w("mymind/files/mm-03.txt", "placeholder for an image file\n")

# Pocket: HTML and CSV exports
w("pocket/ril_export.html", "<!DOCTYPE html>\n<html><head><title>Pocket Export</title></head><body>\n<h1>Unread</h1>\n<ul>\n<li><a href=\"https://invented.test/slow-tools?utm_source=pocket\" time_added=\"1772395200\" tags=\"tools,essay\">Slow tools</a></li>\n<li><a href=\"https://invented.test/offline-first\" time_added=\"1772481600\" tags=\"\">Offline first, honestly</a></li>\n</ul>\n<h1>Read Archive</h1>\n<ul>\n<li><a href=\"https://invented.test/calm-software\" time_added=\"1771000000\" tags=\"essay\">Calm software</a></li>\n</ul>\n</body></html>\n")
w("pocket/part_000000.csv", "title,url,time_added,cursor,tags,status\nSlow tools,https://invented.test/slow-tools,1772395200,1,tools|essay,unread\nCalm software,https://invented.test/calm-software,1771000000,2,essay,archive\n")

# Todoist: CSV template export of one project
w("todoist/Atlas.csv", "TYPE,CONTENT,DESCRIPTION,PRIORITY,INDENT,AUTHOR,RESPONSIBLE,DATE,DATE_LANG,TIMEZONE,DURATION,DURATION_UNIT\n"
  "section,Launch,,,,,,,,,,\n"
  "task,Send the invoice to the Tidepool group,The March one,1,1,Lena Hart (40001),,every friday,en,Europe/Zurich,,\n"
  "note,Remember the new address,,,,Lena Hart (40001),,,,,,\n"
  "task,Write written feedback for Ines,,2,1,Lena Hart (40001),,2026-03-06,en,Europe/Zurich,30,minute\n"
  "task,Pick the beta testers,,4,2,Ines Varga (40002),,,en,Europe/Zurich,,\n")

# Things: a copy of the database (main.sqlite)
p = os.path.join(root, "things/main.sqlite")
os.makedirs(os.path.dirname(p), exist_ok=True)
if os.path.exists(p): os.remove(p)
c = sqlite3.connect(p)
c.executescript("""
CREATE TABLE TMArea (uuid TEXT PRIMARY KEY, title TEXT, visible INTEGER, "index" INTEGER);
CREATE TABLE TMTask (uuid TEXT PRIMARY KEY, title TEXT, notes TEXT, type INTEGER, status INTEGER, trashed INTEGER,
  creationDate REAL, userModificationDate REAL, stopDate REAL, project TEXT, area TEXT, heading TEXT, start INTEGER, deadline INTEGER);
CREATE TABLE TMTag (uuid TEXT PRIMARY KEY, title TEXT);
CREATE TABLE TMTaskTag (tasks TEXT, tags TEXT);
INSERT INTO TMArea VALUES ('ar1','Work',1,0);
INSERT INTO TMTag VALUES ('tg1','atlas');
""")
base = ms("2026-03-03T08:00:00Z")/1000
rows = [
 ("pj1","Atlas launch","",1,0,0,base,base,None,None,"ar1",None,1,None),
 ("tk1","Fix the sync conflicts before the beta","Three invented accounts, two devices each",0,0,0,base+60,base+60,None,"pj1",None,None,1,None),
 ("tk2","Book the room for the Tidepool call","",0,3,0,base+120,base+600,base+600,None,"ar1",None,1,None),
 ("tk3","An old task in the trash","",0,0,1,base+180,base+180,None,None,None,None,1,None),
]
c.executemany("INSERT INTO TMTask VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)", rows)
c.execute("INSERT INTO TMTaskTag VALUES ('tk1','tg1')")
c.commit(); c.execute("VACUUM"); c.close()
print("ok")
