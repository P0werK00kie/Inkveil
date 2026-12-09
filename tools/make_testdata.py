#!/usr/bin/env python3
"""Generate the synthetic sample .docx files in testdata/.

Standard library only. Run from the repository root:

    python3 tools/make_testdata.py

The files are committed; rerun this script only when changing the samples.
All text is invented. Never put real documents in testdata/.
"""

import os
import zipfile

OUT = os.path.join(os.path.dirname(__file__), "..", "testdata")

W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
NS = (
    f'xmlns:w="{W}" xmlns:r="{R}" '
    'xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math" '
    'xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" '
    'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
    'xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" '
    'xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" '
    'xmlns:v="urn:schemas-microsoft-com:vml" '
    'xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml" '
    'mc:Ignorable="w14"'
)
DECL = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
CT = "application/vnd.openxmlformats-officedocument.wordprocessingml"


def p(text, style=None, rpr=""):
    ppr = f'<w:pPr><w:pStyle w:val="{style}"/></w:pPr>' if style else ""
    return f'<w:p>{ppr}{r(text, rpr)}</w:p>'


def r(text, rpr=""):
    rpr = f"<w:rPr>{rpr}</w:rPr>" if rpr else ""
    space = ' xml:space="preserve"' if text != text.strip() else ""
    return f"<w:r>{rpr}<w:t{space}>{text}</w:t></w:r>"


def body(content, sect=""):
    return (
        f"{DECL}<w:document {NS}><w:body>{content}"
        f'<w:sectPr>{sect}<w:pgSz w:w="12240" w:h="15840"/>'
        '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" '
        'w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>'
    )


def styles(body_font_rfonts):
    return (
        f'{DECL}<w:styles xmlns:w="{W}">'
        f"<w:docDefaults><w:rPrDefault><w:rPr>{body_font_rfonts}"
        '<w:sz w:val="22"/><w:lang w:val="en-US"/></w:rPr></w:rPrDefault>'
        '<w:pPrDefault><w:pPr><w:spacing w:after="160" w:line="259" w:lineRule="auto"/></w:pPr></w:pPrDefault>'
        "</w:docDefaults>"
        '<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>'
        '<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/>'
        '<w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="240"/><w:outlineLvl w:val="0"/></w:pPr>'
        '<w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>'
        '<w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/>'
        '<w:pPr><w:ind w:left="720"/></w:pPr></w:style>'
        '<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style>'
        '<w:style w:type="character" w:styleId="Hyperlink"><w:name w:val="Hyperlink"/><w:rPr><w:color w:val="0563C1"/><w:u w:val="single"/></w:rPr></w:style>'
        '<w:style w:type="paragraph" w:styleId="FootnoteText"><w:name w:val="footnote text"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="20"/></w:rPr></w:style>'
        '<w:style w:type="character" w:styleId="FootnoteReference"><w:name w:val="footnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>'
        '<w:style w:type="paragraph" w:styleId="EndnoteText"><w:name w:val="endnote text"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="20"/></w:rPr></w:style>'
        '<w:style w:type="character" w:styleId="EndnoteReference"><w:name w:val="endnote reference"/><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>'
        '<w:style w:type="paragraph" w:styleId="CommentText"><w:name w:val="annotation text"/><w:basedOn w:val="Normal"/></w:style>'
        '<w:style w:type="character" w:styleId="CommentReference"><w:name w:val="annotation reference"/></w:style>'
        '<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/>'
        '<w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="108" w:type="dxa"/>'
        '<w:bottom w:w="0" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>'
        "</w:styles>"
    )


CALIBRI = '<w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:eastAsia="Calibri" w:cs="Times New Roman"/>'
THEMED = '<w:rFonts w:asciiTheme="minorHAnsi" w:hAnsiTheme="minorHAnsi" w:eastAsiaTheme="minorEastAsia" w:cstheme="minorBidi"/>'

def settings(notes=False):
    # Footnote/endnote separator settings only when those parts exist.
    note_pr = (
        '<w:footnotePr><w:footnote w:id="-1"/><w:footnote w:id="0"/></w:footnotePr>'
        '<w:endnotePr><w:endnote w:id="-1"/><w:endnote w:id="0"/></w:endnotePr>'
        if notes
        else ""
    )
    return (
        f'{DECL}<w:settings xmlns:w="{W}"><w:zoom w:percent="100"/>'
        '<w:defaultTabStop w:val="720"/><w:characterSpacingControl w:val="doNotCompress"/>'
        f"{note_pr}"
        '<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>'
        "</w:settings>"
    )

FONT_TABLE = (
    f'{DECL}<w:fonts xmlns:w="{W}" xmlns:r="{R}">'
    '<w:font w:name="Calibri"><w:panose1 w:val="020F0502020204030204"/><w:charset w:val="00"/>'
    '<w:family w:val="swiss"/><w:pitch w:val="variable"/></w:font>'
    '<w:font w:name="Times New Roman"><w:panose1 w:val="02020603050405020304"/><w:charset w:val="00"/>'
    '<w:family w:val="roman"/><w:pitch w:val="variable"/></w:font>'
    '<w:font w:name="Cambria Math"><w:panose1 w:val="02040503050406030204"/><w:charset w:val="00"/>'
    '<w:family w:val="roman"/><w:pitch w:val="variable"/></w:font>'
    "</w:fonts>"
)

NUMBERING = (
    f'{DECL}<w:numbering xmlns:w="{W}">'
    '<w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="hybridMultilevel"/>'
    '<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="bullet"/><w:lvlText w:val="•"/>'
    '<w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr>'
    '<w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial"/></w:rPr></w:lvl></w:abstractNum>'
    '<w:abstractNum w:abstractNumId="1"><w:multiLevelType w:val="hybridMultilevel"/>'
    '<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/>'
    '<w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>'
    '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>'
    '<w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>'
    "</w:numbering>"
)

THEME = (
    f'{DECL}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Inkveil Test">'
    '<a:themeElements><a:clrScheme name="T"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>'
    '<a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="1F497D"/></a:dk2>'
    '<a:lt2><a:srgbClr val="EEECE1"/></a:lt2><a:accent1><a:srgbClr val="4F81BD"/></a:accent1>'
    '<a:accent2><a:srgbClr val="C0504D"/></a:accent2><a:accent3><a:srgbClr val="9BBB59"/></a:accent3>'
    '<a:accent4><a:srgbClr val="8064A2"/></a:accent4><a:accent5><a:srgbClr val="4BACC6"/></a:accent5>'
    '<a:accent6><a:srgbClr val="F79646"/></a:accent6><a:hlink><a:srgbClr val="0000FF"/></a:hlink>'
    '<a:folHlink><a:srgbClr val="800080"/></a:folHlink></a:clrScheme>'
    '<a:fontScheme name="T"><a:majorFont><a:latin typeface="Cambria"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>'
    '<a:minorFont><a:latin typeface="Cambria"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme>'
    '<a:fmtScheme name="T"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'
    '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>'
    '<a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>'
    '<a:ln w="25400"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>'
    '<a:ln w="38100"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>'
    '<a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle>'
    '<a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst>'
    '<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"/></a:solidFill>'
    '<a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>'
)


def core_props(title):
    return (
        f'{DECL}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" '
        'xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" '
        'xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">'
        f"<dc:title>{title}</dc:title><dc:subject>Marmalade logistics</dc:subject>"
        "<dc:creator>Test Author</dc:creator><cp:keywords>pelican, lighthouse</cp:keywords>"
        "<dc:description>Synthetic sample for automated tests.</dc:description>"
        '<dcterms:created xsi:type="dcterms:W3CDTF">2026-01-01T00:00:00Z</dcterms:created>'
        '<dcterms:modified xsi:type="dcterms:W3CDTF">2026-01-01T00:00:00Z</dcterms:modified>'
        "</cp:coreProperties>"
    )


def app_props(title):
    return (
        f'{DECL}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" '
        'xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes">'
        "<Application>Inkveil test generator</Application>"
        '<TitlesOfParts><vt:vector size="1" baseType="lpstr">'
        f"<vt:lpstr>{title}</vt:lpstr></vt:vector></TitlesOfParts></Properties>"
    )


def build(name, document, extra_parts=None, extra_rels="", extra_overrides="", rfonts=CALIBRI, theme=False):
    parts = {
        "word/document.xml": document,
        "word/styles.xml": styles(rfonts),
        "word/settings.xml": settings("word/footnotes.xml" in (extra_parts or {})),
        "word/fontTable.xml": FONT_TABLE,
        "word/numbering.xml": NUMBERING,
        "docProps/core.xml": core_props("Zanzibar orchard memo"),
        "docProps/app.xml": app_props("Zanzibar orchard memo"),
    }
    rels = (
        f'<Relationship Id="rId1" Type="{REL}/styles" Target="styles.xml"/>'
        f'<Relationship Id="rId2" Type="{REL}/settings" Target="settings.xml"/>'
        f'<Relationship Id="rId3" Type="{REL}/fontTable" Target="fontTable.xml"/>'
        f'<Relationship Id="rId4" Type="{REL}/numbering" Target="numbering.xml"/>'
    )
    overrides = (
        f'<Override PartName="/word/document.xml" ContentType="{CT}.document.main+xml"/>'
        f'<Override PartName="/word/styles.xml" ContentType="{CT}.styles+xml"/>'
        f'<Override PartName="/word/settings.xml" ContentType="{CT}.settings+xml"/>'
        f'<Override PartName="/word/fontTable.xml" ContentType="{CT}.fontTable+xml"/>'
        f'<Override PartName="/word/numbering.xml" ContentType="{CT}.numbering+xml"/>'
        '<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>'
        '<Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>'
    )
    if theme:
        parts["word/theme/theme1.xml"] = THEME
        rels += f'<Relationship Id="rId5" Type="{REL}/theme" Target="theme/theme1.xml"/>'
        overrides += '<Override PartName="/word/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>'
    parts.update(extra_parts or {})
    rels += extra_rels
    overrides += extra_overrides
    parts["word/_rels/document.xml.rels"] = (
        f'{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}</Relationships>'
    )
    parts["_rels/.rels"] = (
        f'{DECL}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rId1" Type="{REL}/officeDocument" Target="word/document.xml"/>'
        '<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/>'
        f'<Relationship Id="rId3" Type="{REL}/extended-properties" Target="docProps/app.xml"/>'
        "</Relationships>"
    )
    content_types = (
        f'{DECL}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        f"{overrides}</Types>"
    )
    path = os.path.join(OUT, name)
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        info = zipfile.ZipInfo("[Content_Types].xml", date_time=(2026, 1, 1, 0, 0, 0))
        z.writestr(info, content_types, zipfile.ZIP_DEFLATED)
        for part in sorted(parts):
            info = zipfile.ZipInfo(part, date_time=(2026, 1, 1, 0, 0, 0))
            z.writestr(info, parts[part], zipfile.ZIP_DEFLATED)
    print("wrote", path)


def basic():
    content = (
        p("Zanzibar Orchard Memo", "Heading1")
        + p("The pelicans gathered near the lighthouse before breakfast.")
        + "<w:p>"
        + r("Some words are ")
        + r("bold", "<w:b/>")
        + r(", some are ")
        + r("italic", "<w:i/>")
        + r(", and some are ")
        + r("both at once", "<w:b/><w:i/>")
        + r(". Quotes: “marmalade” — ‘quince’.")
        + "</w:p>"
        + '<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>'
        + r("Buy apricots")
        + "</w:p>"
        + '<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr>'
        + r("Polish the telescope")
        + "</w:p>"
        + '<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr>'
        + r("First numbered step")
        + "</w:p>"
        + '<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr></w:pPr>'
        + r("Second numbered step")
        + "</w:p>"
        + '<w:p><w:hyperlink r:id="rId10" w:history="1">'
        + r("Visit the harbour website", '<w:rStyle w:val="Hyperlink"/>')
        + "</w:hyperlink></w:p>"
        + "<w:p>"
        + r("Ampersands &amp; angle brackets &lt;like this&gt; survive.")
        + "</w:p>"
    )
    build(
        "basic.docx",
        body(content),
        extra_rels=f'<Relationship Id="rId10" Type="{REL}/hyperlink" Target="https://example.org/harbour" TargetMode="External"/>',
    )


def headers_footers():
    hdr = (
        f"{DECL}<w:hdr {NS}>" + p("Confidential walrus briefing") + "</w:hdr>"
    )
    first = f"{DECL}<w:hdr {NS}>" + p("Cover page heading for the walrus file") + "</w:hdr>"
    ftr = (
        f"{DECL}<w:ftr {NS}><w:p>"
        + r("Page ")
        + '<w:r><w:fldChar w:fldCharType="begin"/></w:r>'
        + '<w:r><w:instrText xml:space="preserve"> PAGE </w:instrText></w:r>'
        + '<w:r><w:fldChar w:fldCharType="separate"/></w:r>'
        + r("1")
        + '<w:r><w:fldChar w:fldCharType="end"/></w:r>'
        + r(" of the turnip ledger")
        + "</w:p></w:ftr>"
    )
    content = (
        p("Turnip Ledger", "Heading1")
        + p("This page has a header on top and a page number below.")
        + '<w:p><w:r><w:br w:type="page"/></w:r></w:p>'
        + p("Second page text about rutabagas.")
    )
    sect = (
        '<w:headerReference w:type="default" r:id="rId20"/>'
        '<w:headerReference w:type="first" r:id="rId21"/>'
        '<w:footerReference w:type="default" r:id="rId22"/>'
    )
    # titlePg comes after pgMar in CT_SectPr, so add it just before </w:sectPr>.
    doc = body(content, sect).replace("</w:sectPr></w:body>", "<w:titlePg/></w:sectPr></w:body>")
    build(
        "headers_footers.docx",
        doc,
        extra_parts={"word/header1.xml": hdr, "word/header2.xml": first, "word/footer1.xml": ftr},
        extra_rels=(
            f'<Relationship Id="rId20" Type="{REL}/header" Target="header1.xml"/>'
            f'<Relationship Id="rId21" Type="{REL}/header" Target="header2.xml"/>'
            f'<Relationship Id="rId22" Type="{REL}/footer" Target="footer1.xml"/>'
        ),
        extra_overrides=(
            f'<Override PartName="/word/header1.xml" ContentType="{CT}.header+xml"/>'
            f'<Override PartName="/word/header2.xml" ContentType="{CT}.header+xml"/>'
            f'<Override PartName="/word/footer1.xml" ContentType="{CT}.footer+xml"/>'
        ),
        rfonts=THEMED,
        theme=True,
    )


def tc(text, width=3000, extra=""):
    return f'<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/>{extra}</w:tcPr>{text}</w:tc>'


def tables():
    borders = (
        '<w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
        '<w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
        '<w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
        '<w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
        '<w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
        '<w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders>'
    )
    inner = (
        f'<w:tbl><w:tblPr><w:tblW w:w="2500" w:type="dxa"/>{borders}</w:tblPr>'
        '<w:tblGrid><w:gridCol w:w="1250"/><w:gridCol w:w="1250"/></w:tblGrid>'
        f'<w:tr>{tc(p("Nested kiwi"), 1250)}{tc(p("Nested fig"), 1250)}</w:tr></w:tbl>'
    )
    table = (
        f'<w:tbl><w:tblPr><w:tblW w:w="9000" w:type="dxa"/>{borders}</w:tblPr>'
        '<w:tblGrid><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/><w:gridCol w:w="3000"/></w:tblGrid>'
        "<w:tr><w:trPr><w:tblHeader/></w:trPr>"
        + tc(p("Fruit", rpr="<w:b/>"))
        + tc(p("Quantity", rpr="<w:b/>"))
        + tc(p("Notes", rpr="<w:b/>"))
        + "</w:tr><w:tr>"
        + tc(p("Mango"))
        + tc(p("42"))
        + tc(p("Ripe by Thursday"))
        + "</w:tr><w:tr>"
        + tc(p("Papaya and guava, merged across two columns"), 6000, '<w:gridSpan w:val="2"/>')
        + tc(inner + p(""))
        + "</w:tr></w:tbl>"
    )
    content = p("Inventory of Tropical Fruit", "Heading1") + table + p("Text after the table.")
    build("tables.docx", body(content))


def notes_comments():
    footnotes = (
        f"{DECL}<w:footnotes {NS}>"
        '<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>'
        '<w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>'
        '<w:footnote w:id="1"><w:p><w:pPr><w:pStyle w:val="FootnoteText"/></w:pPr>'
        '<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r>'
        + r(" A footnote about migrating hedgehogs.")
        + "</w:p></w:footnote></w:footnotes>"
    )
    endnotes = (
        f"{DECL}<w:endnotes {NS}>"
        '<w:endnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:endnote>'
        '<w:endnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:endnote>'
        '<w:endnote w:id="1"><w:p><w:pPr><w:pStyle w:val="EndnoteText"/></w:pPr>'
        '<w:r><w:rPr><w:rStyle w:val="EndnoteReference"/></w:rPr><w:endnoteRef/></w:r>'
        + r(" An endnote citing the badger almanac.")
        + "</w:p></w:endnote></w:endnotes>"
    )
    comments = (
        f"{DECL}<w:comments {NS}>"
        '<w:comment w:id="0" w:author="Reviewer" w:date="2026-01-01T00:00:00Z" w:initials="R">'
        '<w:p><w:pPr><w:pStyle w:val="CommentText"/></w:pPr>'
        '<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:annotationRef/></w:r>'
        + r("Please double-check the otter census.")
        + "</w:p></w:comment></w:comments>"
    )
    content = (
        p("Wildlife Survey", "Heading1")
        + "<w:p>"
        + r("Hedgehogs were counted")
        + '<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="1"/></w:r>'
        + r(" and badgers were noted")
        + '<w:r><w:rPr><w:rStyle w:val="EndnoteReference"/></w:rPr><w:endnoteReference w:id="1"/></w:r>'
        + r(".")
        + "</w:p><w:p>"
        + '<w:commentRangeStart w:id="0"/>'
        + r("The otter census needs review.")
        + '<w:commentRangeEnd w:id="0"/>'
        + '<w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="0"/></w:r>'
        + "</w:p><w:p>"
        + r("Tracked changes: ")
        + '<w:ins w:id="10" w:author="Reviewer" w:date="2026-01-01T00:00:00Z">'
        + r("inserted heron sighting")
        + "</w:ins>"
        + '<w:del w:id="11" w:author="Reviewer" w:date="2026-01-01T00:00:00Z">'
        + '<w:r><w:delText xml:space="preserve"> deleted stork rumour</w:delText></w:r>'
        + "</w:del></w:p>"
    )
    build(
        "notes_comments.docx",
        body(content),
        extra_parts={
            "word/footnotes.xml": footnotes,
            "word/endnotes.xml": endnotes,
            "word/comments.xml": comments,
        },
        extra_rels=(
            f'<Relationship Id="rId30" Type="{REL}/footnotes" Target="footnotes.xml"/>'
            f'<Relationship Id="rId31" Type="{REL}/endnotes" Target="endnotes.xml"/>'
            f'<Relationship Id="rId32" Type="{REL}/comments" Target="comments.xml"/>'
        ),
        extra_overrides=(
            f'<Override PartName="/word/footnotes.xml" ContentType="{CT}.footnotes+xml"/>'
            f'<Override PartName="/word/endnotes.xml" ContentType="{CT}.endnotes+xml"/>'
            f'<Override PartName="/word/comments.xml" ContentType="{CT}.comments+xml"/>'
        ),
    )


def textbox_math():
    box_text = p("Text inside a floating box about comets.")
    textbox = (
        "<w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"wps\">"
        '<w:drawing><wp:anchor distT="0" distB="0" distL="114300" distR="114300" simplePos="0" relativeHeight="1" '
        'behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1">'
        '<wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="column"><wp:posOffset>0</wp:posOffset></wp:positionH>'
        '<wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV>'
        '<wp:extent cx="2743200" cy="685800"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapSquare wrapText="bothSides"/>'
        '<wp:docPr id="1" name="Text Box 1" descr="A box describing comets"/><wp:cNvGraphicFramePr/>'
        '<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape">'
        '<wps:wsp><wps:cNvSpPr txBox="1"/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="2743200" cy="685800"/></a:xfrm>'
        '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill>'
        '<a:ln w="6350"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></wps:spPr>'
        f"<wps:txbx><w:txbxContent>{box_text}</w:txbxContent></wps:txbx>"
        '<wps:bodyPr rot="0" vert="horz" wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720" anchor="t"><a:noAutofit/></wps:bodyPr>'
        "</wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice>"
        '<mc:Fallback><w:pict><v:shape id="Text Box 1" o:spid="_x0000_s1026" type="#_x0000_t202" '
        'xmlns:o="urn:schemas-microsoft-com:office:office" '
        'style="position:absolute;margin-left:0;margin-top:0;width:3in;height:54pt;z-index:1" fillcolor="white" strokeweight=".5pt">'
        f"<v:textbox><w:txbxContent>{box_text}</w:txbxContent></v:textbox></v:shape></w:pict>"
        "</mc:Fallback></mc:AlternateContent></w:r></w:p>"
    )
    math = (
        "<w:p>"
        + r("The famous equation is ")
        + '<m:oMath><m:r><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr><m:t>E=m</m:t></m:r>'
        '<m:sSup><m:sSupPr><m:ctrlPr><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/><w:i/></w:rPr></m:ctrlPr></m:sSupPr>'
        '<m:e><m:r><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr><m:t>c</m:t></m:r></m:e>'
        '<m:sup><m:r><w:rPr><w:rFonts w:ascii="Cambria Math" w:hAnsi="Cambria Math"/></w:rPr><m:t>2</m:t></m:r></m:sup></m:sSup></m:oMath>'
        + r(" and it stays readable.")
        + "</w:p>"
    )
    simple_field = (
        '<w:p><w:fldSimple w:instr=" DATE \\@ &quot;yyyy&quot; ">' + r("2026") + "</w:fldSimple></w:p>"
    )
    content = (
        p("Comets and Equations", "Heading1")
        + textbox
        + p("Body text next to the box mentions nebulae.")
        + math
        + simple_field
    )
    build("textbox_math.docx", body(content))


def unicode_text():
    content = (
        p("Diacritics and Scripts", "Heading1")
        + p("Café, naïve, façade, jalapeño, Zürich, Ærøskøbing, ŁÓDŹ.")
        + p("Greek: Καλημέρα κόσμε. Cyrillic: Привет, мир.")
        + p("Symbols: € £ ¥ © ® ™ ± × ÷ → ½ ¾ … • § ¶ °")
        + p("Unsupported: 漢字 かな 한국어 😀 שלום مرحبا")
        + p("   Leading and trailing spaces   ")
        + "<w:p>"
        + r("Tab")
        + "<w:r><w:tab/></w:r>"
        + r("separated")
        + "<w:r><w:br/></w:r>"
        + r("line break, non breaking space, and soft­hyphen.")
        + "</w:p>"
        + p("Character references: &#x41;&#66;C and &quot;quoted&quot;.")
    )
    build("unicode.docx", body(content))


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    basic()
    headers_footers()
    tables()
    notes_comments()
    textbox_math()
    unicode_text()
