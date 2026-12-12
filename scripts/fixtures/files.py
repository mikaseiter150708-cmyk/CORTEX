"""File sources: DOCX, PDF, images, CSV, web page, voice memo (spec/04 §15.18, §15.25–15.29).

Text formats are written byte-for-byte here. Images, the scanned PDF and the audio need macOS tools
(qlmanage, sips, say); they are generated once and committed, `--force` regenerates them.
"""
import shutil
import subprocess
import tempfile
from pathlib import Path

from common import FX, wtext, zip_files

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'


def docx():
    def para(text, style=None):
        ppr = '<w:pPr><w:pStyle w:val="' + style + '"/></w:pPr>' if style else ""
        return '<w:p>' + ppr + '<w:r><w:t xml:space="preserve">' + text + '</w:t></w:r></w:p>'
    body = "".join([
        para("Atlas launch plan", "Heading1"),
        para("The launch is planned for 14 April."),
        para("Risks", "Heading2"),
        '<w:p><w:r><w:t xml:space="preserve">Main risk: </w:t></w:r>'
        '<w:ins w:id="1" w:author="Max Muster" w:date="2026-03-03T10:00:00Z"><w:r><w:t xml:space="preserve">replication on slow networks </w:t></w:r></w:ins>'
        '<w:del w:id="2" w:author="Max Muster" w:date="2026-03-03T10:01:00Z"><w:r><w:delText>the logo</w:delText></w:r></w:del>'
        '<w:commentRangeStart w:id="0"/><w:r><w:t xml:space="preserve">and the pricing page.</w:t></w:r><w:commentRangeEnd w:id="0"/>'
        '<w:r><w:commentReference w:id="0"/></w:r></w:p>',
        '<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Task</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Owner</w:t></w:r></w:p></w:tc></w:tr>'
        '<w:tr><w:tc><w:p><w:r><w:t>Release notes</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Lena</w:t></w:r></w:p></w:tc></w:tr></w:tbl>',
    ])
    files = {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>'
        '<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
        '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>'
        '<Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/>'
        '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/></Types>',
        "_rels/.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>'
        '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>',
        "word/_rels/document.xml.rels": '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>'
        '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/></Relationships>',
        "word/document.xml": f'<?xml version="1.0" encoding="UTF-8"?><w:document {W}><w:body>{body}</w:body></w:document>',
        "word/styles.xml": f'<?xml version="1.0" encoding="UTF-8"?><w:styles {W}>'
        '<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>'
        '<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/></w:style></w:styles>',
        "word/comments.xml": f'<?xml version="1.0" encoding="UTF-8"?><w:comments {W}><w:comment w:id="0" w:author="Max Muster" w:date="2026-03-03T10:02:00Z">'
        '<w:p><w:r><w:t>Pricing is not a launch risk, the onboarding is.</w:t></w:r></w:p></w:comment></w:comments>',
        "docProps/core.xml": '<?xml version="1.0" encoding="UTF-8"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
        'xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">'
        '<dc:creator>Lena Hart</dc:creator><cp:lastModifiedBy>Max Muster</cp:lastModifiedBy>'
        '<dcterms:created xsi:type="dcterms:W3CDTF">2026-03-02T09:00:00Z</dcterms:created></cp:coreProperties>',
    }
    zip_files(FX / "docx/tracked.docx", files)


def pdf_text():
    """Three pages, repeated header line, PDF 1.4 with exact xref offsets."""
    pages = [["Atlas field notes - internal", "Page one: the merge loop drops the last row."],
             ["Atlas field notes - internal", "Page two: vector clocks order the queue."],
             ["Atlas field notes - internal", "Page three: launch on 14 April."]]
    objs = ["<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [" + " ".join(f"{3 + 2 * i} 0 R" for i in range(3)) + "] /Count 3 >>"]
    for i, lines in enumerate(pages):
        stream = "BT /F1 12 Tf 72 720 Td " + " ".join(f"({t}) Tj 0 -24 Td" for t in lines) + " ET"
        objs.append(f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 9 0 R >> >> /Contents {4 + 2 * i} 0 R >>")
        objs.append(f"<< /Length {len(stream)} >>\nstream\n{stream}\nendstream")
    objs.append("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>")
    info = len(objs) + 1
    objs.append("<< /Title (Atlas field notes) /Author (Lena Hart) /CreationDate (D:20260302090000+01'00') >>")
    out = b"%PDF-1.4\n"
    offsets = []
    for n, body in enumerate(objs, 1):
        offsets.append(len(out))
        out += f"{n} 0 obj\n{body}\nendobj\n".encode("latin-1")
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    out += "".join(f"{o:010d} 00000 n \n" for o in offsets).encode()
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    (FX / "pdf").mkdir(parents=True, exist_ok=True)
    (FX / "pdf/text.pdf").write_bytes(out)


def render_svg(svg: str, png: Path, width: int) -> None:
    with tempfile.TemporaryDirectory() as d:
        src = Path(d) / "in.svg"
        src.write_text(svg)
        subprocess.run(["qlmanage", "-t", "-s", str(width), "-o", d, str(src)], check=True, capture_output=True)
        png.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(Path(d) / "in.svg.png", png)


def images(force: bool):
    wb, blank = FX / "image/whiteboard.png", FX / "image/blank.png"
    if force or not wb.exists():
        render_svg('<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="600"><rect width="1200" height="600" fill="#f4f4f0"/>'
                   '<text x="80" y="320" font-family="Helvetica" font-size="72" fill="#111">Atlas v2 launch 14 April</text></svg>', wb, 1200)
    if force or not blank.exists():
        render_svg('<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300"><rect width="400" height="300" fill="#ffffff"/></svg>', blank, 400)
    scanned = FX / "pdf/scanned.pdf"
    if force or not scanned.exists():
        subprocess.run(["sips", "-s", "format", "pdf", str(wb), "--out", str(scanned)], check=True, capture_output=True)


def csv_cp1252():
    rows = ["Datum;Beschreibung;Betrag;Kategorie",
            "03.03.2026;Bäckerei Meridian – Brötchen;4.80;Essen",
            "04.03.2026;Zug Zürich–Winterthur;12.40;Reisen",
            "05.03.2026;\"Bücher; Notizen\";38.00;Arbeit",
            "06.03.2026;Physiotherapie Sitzung;95.00;Gesundheit"]
    wtext(FX / "csv/semicolon_cp1252.csv", "\r\n".join(rows) + "\r\n", encoding="cp1252")


def web():
    html = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Slow tools, fast thinking - Field Notes</title>
<link rel="canonical" href="https://example.invalid/essays/slow-tools?utm_source=newsletter&amp;utm_medium=email">
<meta property="article:published_time" content="2026-02-20T08:00:00+01:00">
<meta property="og:site_name" content="Field Notes"><meta name="author" content="Ines Varga">
<script>window.tracking = true;</script></head>
<body><header><nav>Home | Essays | Subscribe</nav><div class="ad">Advertisement: Buy the premium plan now!</div></header>
<main><article><h1>Slow tools, fast thinking</h1>
<p>A slow tool is one that makes you decide before it acts. Notebooks are slow; autocomplete is fast.</p>
<p>The trick is to keep the slow step where the thinking happens and to automate everything around it.</p>
<p>That is why a written plan beats a generated one: the plan is the thinking, not its by-product.</p>
</article></main>
<footer><div class="ad">Sponsored: 30% off today only</div><p>(c) Field Notes</p></footer></body></html>
"""
    wtext(FX / "web/article.html", html)


def voice(force: bool):
    memo = FX / "voice/memo.m4a"
    if force or not memo.exists():
        memo.parent.mkdir(parents=True, exist_ok=True)
        text = "Idea for Atlas. Order the merge queue by vector clocks, not by wall time. Test it with an empty change log."
        with tempfile.TemporaryDirectory() as d:
            aiff = Path(d) / "memo.aiff"
            # `say` can keep running after the file is complete when no audio session exists; the
            # AIFF is final once written, so a time limit is safe. afconvert then makes the AAC file.
            proc = subprocess.Popen(["say", "-o", str(aiff), text])
            try:
                proc.wait(timeout=30)
            except subprocess.TimeoutExpired:
                proc.kill()
            subprocess.run(["afconvert", "-f", "m4af", "-d", "aac", str(aiff), str(memo)], check=True, capture_output=True)


def build(force: bool = False):
    docx()
    pdf_text()
    images(force)
    csv_cp1252()
    web()
    voice(force)
