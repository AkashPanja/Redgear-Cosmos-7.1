"""Render docs/USER_GUIDE.md to a self-contained-looking HTML page (docs/USER_GUIDE.html).
Handles the subset the guide uses: headings, paragraphs, lists, tables, images, code
blocks, block quotes, links, bold/italic/code. No third-party packages needed."""
import html, re, sys, pathlib

root = pathlib.Path(__file__).resolve().parent.parent
src = (root / "docs" / "USER_GUIDE.md").read_text(encoding="utf-8")

def inline(t):
    t = html.escape(t, quote=False)
    t = re.sub(r"`([^`]+)`", r"<code>\1</code>", t)
    t = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", t)
    t = re.sub(r"(?<![\w*])\*([^*]+)\*(?![\w*])", r"<em>\1</em>", t)
    t = re.sub(r"&lt;(https?://[^&]+)&gt;", r'<a href="\1">\1</a>', t)
    t = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', t)
    return t

out, lines, i = [], src.splitlines(), 0
while i < len(lines):
    l = lines[i]
    if l.startswith("```"):
        j = i + 1
        while not lines[j].startswith("```"):
            j += 1
        out.append("<pre>" + html.escape("\n".join(lines[i + 1:j])) + "</pre>")
        i = j + 1
        continue
    m = re.match(r"(#{1,4}) (.*)", l)
    if m:
        n = len(m.group(1))
        out.append(f"<h{n}>{inline(m.group(2))}</h{n}>")
    elif l.startswith("!["):
        m = re.match(r"!\[([^\]]*)\]\(([^)]+)\)", l)
        out.append(f'<p class="shot"><img src="{m.group(2)}" alt="{html.escape(m.group(1))}"></p>')
    elif l.startswith("---"):
        out.append("<hr>")
    elif l.startswith(">"):
        buf = []
        while i < len(lines) and lines[i].startswith(">"):
            buf.append(lines[i].lstrip("> ").rstrip())
            i += 1
        out.append("<blockquote>" + inline(" ".join(buf)) + "</blockquote>")
        continue
    elif l.startswith("|"):
        rows = []
        while i < len(lines) and lines[i].startswith("|"):
            rows.append([c.strip() for c in lines[i].strip("|").split("|")])
            i += 1
        h = "".join(f"<th>{inline(c)}</th>" for c in rows[0])
        b = "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in r) + "</tr>" for r in rows[2:])
        out.append(f"<table><thead><tr>{h}</tr></thead><tbody>{b}</tbody></table>")
        continue
    elif re.match(r"\s*([*-]|\d+\.) ", l):
        ordered = bool(re.match(r"\d+\.", l.strip()))
        items, cur = [], None
        while i < len(lines) and (re.match(r"\s*([*-]|\d+\.) ", lines[i]) or (lines[i].startswith("  ") and lines[i].strip())):
            s = lines[i]
            m = re.match(r"(\s*)([*-]|\d+\.) (.*)", s)
            if m:
                cur = [len(m.group(1)), m.group(3)]
                items.append(cur)
            else:
                cur[1] += " " + s.strip()
            i += 1
        tag = "ol" if ordered else "ul"
        html_items, depth = [], 0
        for ind, text in items:
            d = 1 if ind >= 2 else 0
            if d > depth:
                html_items.append("<ul>")
            elif d < depth:
                html_items.append("</ul>")
            depth = d
            html_items.append(f"<li>{inline(text)}</li>")
        if depth:
            html_items.append("</ul>")
        out.append(f"<{tag}>" + "".join(html_items) + f"</{tag}>")
        continue
    elif l.strip():
        buf = []
        while i < len(lines) and lines[i].strip() and not re.match(r"(#|!\[|\||>|```|---|\s*([*-]|\d+\.) )", lines[i]):
            buf.append(lines[i].strip())
            i += 1
        out.append("<p>" + inline(" ".join(buf)) + "</p>")
        continue
    i += 1

css = """body{font-family:'Segoe UI',system-ui,sans-serif;background:#f2f2f2;color:#1a1a1a;margin:0}
main{max-width:920px;margin:0 auto;padding:32px 40px 64px;background:#fff;min-height:100vh}
h1{font-size:34px;margin:8px 0 16px}h2{font-size:24px;margin-top:36px}h3{font-size:19px;margin-top:28px}
p,li,td{line-height:1.55;font-size:15.5px}pre{background:#1e1e1e;color:#f2f2f2;padding:14px 18px;border-radius:10px;overflow:auto}
code{background:#f0f0f0;padding:1px 5px;border-radius:4px}pre code{background:none}
blockquote{margin:16px 0;padding:12px 18px;background:#f6f6f6;border-left:4px solid #e8263c;border-radius:6px}
table{border-collapse:collapse;width:100%;margin:12px 0}th,td{border-bottom:1px solid #e2e2e2;padding:9px 10px;text-align:left;vertical-align:top}
th{background:#f6f6f6}.shot img{max-width:100%;border-radius:12px;box-shadow:0 2px 14px rgba(0,0,0,.12)}
hr{border:none;border-top:1px solid #e2e2e2;margin:32px 0}a{color:#c41f33}"""
page = f"""<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Cosmos 7.1 — User Guide</title><style>{css}</style></head><body><main>
{chr(10).join(out)}
</main></body></html>"""
dst = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else root / "docs" / "USER_GUIDE.html"
dst.write_text(page, encoding="utf-8")
print("wrote", dst)
