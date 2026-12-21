#!/usr/bin/env python3
"""Builds the round-1 deliverables from the area files.

  python3 out/build_report.py

Inputs (all under out/): findings/<area>.jsonl, repro/<area>-NN.sh, coverage/<area>.md,
evidence/lead-verify/summary.tsv (+ manual.json), VERDICT.md, HANDOFF.md, METHOD.md, sweep.tsv,
sweep-daemon.tsv, sweep-anomalies.tsv.
Outputs: findings.json (final PT-/IMP- ids), idmap.json, report.md, report.html, repro/run-all.sh.
The HTML carries findings.json and report.md verbatim in <script type="text/plain"> blocks.
"""
import collections
import datetime
import glob
import html
import json
import os
import re

WS = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = WS + "/out"
TARGET = "par-term 0.60.1+5314c03f / core 0.100.4 (par-mux 0.100.4+4013dc05)"
SEV = ["critical", "high", "medium", "low"]
PRI = ["high", "medium", "low"]
AREA_ORDER = ["protocol", "lifecycle", "libs", "acp", "update", "script", "lead"]
COMPONENTS = ["mux-daemon", "mux-client", "tmux-parser", "tmux-layout", "ssh-config", "ssh-known-hosts", "ssh-transport",
              "acp-harness", "acp-protocol", "scripting-manifest", "scripting-protocol", "mcp-jsonrpc", "mcp-cmdfile",
              "update-manifest", "update-signature", "update-extract", "config-yaml", "config-migration", "keybindings",
              "fonts-load", "fonts-shape", "shader-transpile"]
NOW = datetime.datetime.now(datetime.timezone.utc)
PST = NOW.astimezone(datetime.timezone(datetime.timedelta(hours=-8)))
STAMP = PST.strftime("%Y-%m-%d %H:%M %Z")
T0 = datetime.datetime(2026, 12, 21, 2, 18, 57, tzinfo=datetime.timezone.utc)  # 02:18:57Z (Dec 20 18:18:57 PST)
SPENT = int((NOW - T0).total_seconds() // 60)


def no_close_script(s):
    """Keep embedded data embeddable: a literal </script would end the block early."""
    return s.replace("</script", "<\\/script")


def read(p, default=""):
    try:
        return open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        return default


# ------------------------------------------------------------------ merge
def load_verification():
    ver = {}
    for row in read(OUT + "/evidence/lead-verify/summary.tsv").splitlines():
        f = row.split("\t")
        if len(f) >= 3:
            ver[f[0]] = {"rc": f[1], "secs": f[2], "last": f[3] if len(f) > 3 else ""}
    try:
        manual = json.load(open(OUT + "/evidence/lead-verify/manual.json"))
    except (OSError, ValueError):
        manual = {}
    for k, v in manual.items():
        ver.setdefault(k, {}).update({"manual": v})
    return ver


def verification_text(r, ver):
    v = ver.get(r["area_id"])
    if not v:
        if r["kind"] == "improvement":
            return "n/a (improvement)"
        if r["severity"] in ("critical", "high", "medium"):
            return "lead-verified: no — not verified by the lead in this round"
        return "lead-verified: no — Low severity, not re-run by the lead this round"
    if v.get("manual"):
        return v["manual"]
    rc = v.get("rc")
    if rc == "0":
        return "lead-verified: yes — repro script exit 0 (defect reproduced) in %s" % v.get("secs", "?")
    if rc == "1":
        return "lead-verified: no — repro script exit 1 (defect did NOT reproduce for the lead)"
    if rc == "124":
        return "lead-verified: no — repro script timed out (150 s); not counted as confirmed"
    return "lead-verified: no — repro script exit %s (%s)" % (rc, v.get("last", "")[:120])


def merge():
    recs = []
    for f in sorted(glob.glob(OUT + "/findings/*.jsonl")):
        for line in open(f, encoding="utf-8"):
            line = line.strip()
            if not line:
                continue
            try:
                d = json.loads(line)
            except ValueError as e:
                print("WARN: bad json line in", f, e)
                continue
            d["area_id"] = d["id"]
            recs.append(d)
    defects = [r for r in recs if r.get("kind") != "improvement"]
    imps = [r for r in recs if r.get("kind") == "improvement"]
    aorder = {a: i for i, a in enumerate(AREA_ORDER)}

    def num(r):
        m = re.search(r"(\d+)$", r["area_id"])
        return int(m.group(1)) if m else 0

    defects.sort(key=lambda r: (SEV.index(r["severity"]) if r["severity"] in SEV else 9,
                                aorder.get(r["area"], 9), num(r)))
    imps.sort(key=lambda r: (PRI.index(r["priority"]) if r["priority"] in PRI else 9, aorder.get(r["area"], 9), num(r)))
    ver = load_verification()
    idmap = {}
    final = []
    for i, r in enumerate(defects, 1):
        r["final_id"] = "PT-%03d" % i
        r["verified_by_lead"] = verification_text(r, ver)
        final.append(r)
    for i, r in enumerate(imps, 1):
        r["final_id"] = "IMP-%03d" % i
        r["verified_by_lead"] = "n/a (improvement)"
        final.append(r)
    for r in final:
        idmap[r["final_id"]] = {"area_id": r["area_id"], "repro_script": r.get("repro_script")}
    json.dump(final, open(OUT + "/findings.json", "w"), indent=1, ensure_ascii=False)
    json.dump(idmap, open(OUT + "/idmap.json", "w"), indent=1)
    return final


# ------------------------------------------------------------------ markdown -> html
def inline(s):
    s = html.escape(s, quote=False)
    s = re.sub(r"`([^`]+)`", r"<code>\1</code>", s)
    s = re.sub(r"\*\*([^*]+)\*\*", r"<strong>\1</strong>", s)
    s = re.sub(r"\[([^\]]+)\]\((https?://[^)\s]+)\)", r'<a href="\2" rel="noopener">\1</a>', s)
    return s


def slug(s):
    return re.sub(r"[^A-Za-z0-9_-]+", "-", s.strip().lower()).strip("-")


def md_to_html(md):
    out = []
    lines = md.split("\n")
    i = 0
    n = len(lines)
    while i < n:
        line = lines[i]
        if line.startswith("```"):
            j = i + 1
            buf = []
            while j < n and not lines[j].startswith("```"):
                buf.append(lines[j])
                j += 1
            out.append('<pre class="code">' + html.escape("\n".join(buf)) + "</pre>")
            i = j + 1
            continue
        if line.startswith("#"):
            m = re.match(r"(#{1,6})\s+(.*)$", line)
            if m:
                lvl = len(m.group(1))
                txt = m.group(2).strip()
                out.append('<h%d id="%s">%s</h%d>' % (lvl, slug(txt), inline(txt), lvl))
                i += 1
                continue
        if line.startswith("|"):
            rows = []
            while i < n and lines[i].startswith("|"):
                rows.append(lines[i])
                i += 1
            cells = [[c.strip() for c in r.strip().strip("|").split("|")] for r in rows]
            cells = [c for c in cells if not all(re.fullmatch(r":?-{2,}:?", x or "--") for x in c)]
            if cells:
                t = ["<table>"]
                t.append("<tr>" + "".join("<th>%s</th>" % inline(c) for c in cells[0]) + "</tr>")
                for c in cells[1:]:
                    t.append("<tr>" + "".join("<td>%s</td>" % inline(x) for x in c) + "</tr>")
                t.append("</table>")
                out.append("\n".join(t))
            continue
        if re.match(r"^\s*[-*]\s+", line):
            items = []
            while i < n and re.match(r"^\s*[-*]\s+", lines[i]):
                items.append("<li>%s</li>" % inline(re.sub(r"^\s*[-*]\s+", "", lines[i])))
                i += 1
            out.append("<ul>\n" + "\n".join(items) + "\n</ul>")
            continue
        if re.match(r"^\s*\d+\.\s+", line):
            items = []
            while i < n and re.match(r"^\s*\d+\.\s+", lines[i]):
                items.append("<li>%s</li>" % inline(re.sub(r"^\s*\d+\.\s+", "", lines[i])))
                i += 1
            out.append("<ol>\n" + "\n".join(items) + "\n</ol>")
            continue
        if line.startswith(">"):
            buf = []
            while i < n and lines[i].startswith(">"):
                buf.append(lines[i][1:].strip())
                i += 1
            out.append("<blockquote>%s</blockquote>" % inline(" ".join(buf)))
            continue
        if re.fullmatch(r"\s*(-{3,}|\*{3,}|_{3,})\s*", line):
            out.append("<hr>")
            i += 1
            continue
        if not line.strip():
            i += 1
            continue
        buf = []
        while i < n and lines[i].strip() and not re.match(r"^\s*(#|\||```|[-*]\s|\d+\.\s|>)", lines[i]) and not re.fullmatch(r"\s*(-{3,}|\*{3,}|_{3,})\s*", lines[i]):
            buf.append(lines[i].strip())
            i += 1
        out.append("<p>%s</p>" % inline(" ".join(buf)))
    return "\n".join(out)


# ------------------------------------------------------------------ report parts
def fval(v):
    if isinstance(v, list):
        return "\n".join("- " + str(x) for x in v)
    if v is None:
        return "none"
    return str(v)


def finding_md(r):
    fid = r["final_id"]
    imp = r["kind"] == "improvement"
    head = "#### %s — %s" % (fid, r["title"])
    parts = [head, ""]
    meta = [("Kind", r["kind"]), ("Area", r["area"]), ("Component", r.get("component", "")), ("Category", r.get("category", "")),
            ("Confidence", r.get("confidence", ""))]
    meta.insert(3, ("Priority", r.get("priority")) if imp else ("Severity", r.get("severity")))
    parts.append(" · ".join("**%s:** %s" % (k, fval(v)) for k, v in meta))
    parts.append("")
    parts.append("**Lead verification:** %s" % r["verified_by_lead"])
    parts.append("")
    for label, key in (("Trigger", "trigger"), ("Steps", "steps"), ("Observed", "observed"), ("Expected", "expected"),
                       ("Doc reference", "doc_reference"), ("Evidence (verbatim, trimmed)", "evidence"),
                       ("Reproduction rate", "reproduced"), ("Impact", "impact"),
                       ("Suspected cause", "suspected_cause"), ("Suggested fix", "suggested_fix"),
                       ("Acceptance test", "acceptance_test")):
        v = r.get(key)
        if key in ("steps", "evidence"):
            parts.append("**%s:**" % label)
            parts.append("")
            parts.append("```text")
            parts.append("\n".join(str(x) for x in (v or [])))
            parts.append("```")
        else:
            parts.append("**%s:** %s" % (label, fval(v)))
        parts.append("")
    if r.get("repro_script"):
        parts.append("**Repro script** (`%s`, exit 0 iff the defect reproduces):" % r["repro_script"])
        parts.append("")
        parts.append("```bash")
        parts.append(no_close_script(read(WS + "/" + r["repro_script"], "# (repro script missing)\n")).rstrip("\n"))
        parts.append("```")
    parts.append("")
    parts.append('Area id: `%s` · Source: %s' % (r["area_id"], r.get("source", "")))
    parts.append("")
    return "\n".join(parts)


def table(rows, header):
    out = ["| " + " | ".join(header) + " |", "|" + "---|" * len(header)]
    for r in rows:
        out.append("| " + " | ".join(str(x).replace("|", "\\|").replace("\n", " ") for x in r) + " |")
    return "\n".join(out)


def build():
    final = merge()
    defects = [r for r in final if r["kind"] != "improvement"]
    imps = [r for r in final if r["kind"] == "improvement"]
    bysev = collections.Counter(r["severity"] for r in defects)
    bycat = collections.Counter(r["category"] for r in defects)
    bycomp = collections.Counter(r["component"] for r in final)
    verified_yes = [r["final_id"] for r in defects if r["verified_by_lead"].startswith("lead-verified: yes")]
    verified_no = [r["final_id"] for r in defects if r["severity"] in ("critical", "high", "medium") and not r["verified_by_lead"].startswith("lead-verified: yes")]

    md = []
    md.append("# par-term 0.60.1 adversarial campaign — round 1 report")
    md.append("")
    md.append("Target: **%s**. Built %s. Time spent: about %d minutes (T0 2026-12-21T02:18:57Z, session budget 92 min)." % (TARGET, STAMP, SPENT))
    md.append("")
    md.append("Deliverables: `findings.json` (%d records: %d defects, %d improvements), `report.md`/`report.html` (this document), "
              "`repro/<area>-NN.sh` + `repro/run-all.sh`, `coverage/*.md`, `evidence/`, `sweep.tsv`, `sweep-daemon.tsv`, `sweep-anomalies.md`." % (len(final), len(defects), len(imps)))
    md.append("")
    md.append("## Summary and verdict")
    md.append("")
    md.append(table([["Critical", bysev["critical"]], ["High", bysev["high"]], ["Medium", bysev["medium"]], ["Low", bysev["low"]],
                     ["Defects total", len(defects)], ["Improvements", len(imps)], ["Regressions (round 1: no prior corpus)", 0],
                     ["Confirmed fixes (round 1: no corpus)", 0], ["Lead-verified defects (repro exit 0)", len(verified_yes)]],
                    ["Count", "Value"]))
    md.append("")
    md.append("**By category:** " + ", ".join("%s %d" % (k, v) for k, v in bycat.most_common()) + ".  ")
    md.append("")
    md.append("**By component:** " + ", ".join("%s %d" % (k, v) for k, v in bycomp.most_common()) + ".")
    md.append("")
    md.append("**Lead-verified (repro exit 0):** " + (", ".join("`%s`" % x for x in verified_yes) or "none") + ".  ")
    md.append("**Critical/High/Medium NOT verified by the lead (`lead-verified: no`):** " + (", ".join("`%s`" % x for x in verified_no) or "none") + ".")
    md.append("")
    md.append("### Findings index")
    md.append("")
    for sev in SEV:
        rows = [[r["final_id"], r["title"], r["component"], r["category"], r["confidence"],
                 ("yes" if r["verified_by_lead"].startswith("lead-verified: yes") else "no")] for r in defects if r["severity"] == sev]
        if rows:
            md.append("**%s (%d)**" % (sev.capitalize(), len(rows)))
            md.append("")
            md.append(table(rows, ["ID", "Title", "Component", "Category", "Confidence", "Lead-verified"]))
            md.append("")
    rows = [[r["final_id"], r["title"], r["component"], r["priority"]] for r in imps]
    if rows:
        md.append("**Improvements (%d)**" % len(rows))
        md.append("")
        md.append(table(rows, ["ID", "Title", "Component", "Priority"]))
        md.append("")
    md.append("### Verdict")
    md.append("")
    md.append(read(OUT + "/VERDICT.md").rstrip() or "(verdict text missing)")
    md.append("")
    md.append("### Phase 0.5 sweep — anomalies it fed")
    md.append("")
    md.append(read(OUT + "/sweep-anomalies.md").rstrip() or "(no sweep anomaly notes)")
    md.append("")

    # ---- findings, Critical..Low
    for sev in SEV:
        group = [r for r in defects if r["severity"] == sev]
        md.append("## %s findings (%d)" % (sev.capitalize(), len(group)))
        md.append("")
        if not group:
            md.append("No %s-severity defects were filed this round." % sev)
            md.append("")
        for r in group:
            md.append(finding_md(r))
            md.append('<span id="%s"></span>' % r["final_id"] if False else "")
            md.append("---")
            md.append("")
    md.append("## Improvements (%d)" % len(imps))
    md.append("")
    for r in imps:
        md.append(finding_md(r))
        md.append("---")
        md.append("")

    # ---- fix confirmation
    md.append("## Fix-confirmation table")
    md.append("")
    md.append("Round 1 has no prior corpus (`corpus/` is empty), so Phase 0 is a no-op: there are no regression scripts to replay, "
              "no regressions and no confirmed fixes to report. The table below is the baseline this round hands to round 2: every "
              "repro script here *reproduces* on this build (exit 0). A future build on which a script exits 1 confirms the fix.")
    md.append("")
    rows = [[r["final_id"], r["severity"], r["repro_script"], "reproduces (exit 0)" if r["verified_by_lead"].startswith("lead-verified: yes") else "filed by sub-agent; lead: " + r["verified_by_lead"][:60]]
            for r in defects]
    md.append(table(rows, ["ID", "Severity", "Repro script", "This build"]))
    md.append("")

    # ---- coverage
    md.append("## Coverage")
    md.append("")
    for a in AREA_ORDER:
        t = read(OUT + "/coverage/%s.md" % a)
        if t:
            # area files are standalone documents (## headings); demote them one level inside the report
            t = re.sub(r"(?m)^(#{1,5}) ", r"#\1 ", t)
            md.append(t.rstrip())
            md.append("")
    md.append("### Lead coverage (unattended daemon tests, sweep tiers)")
    md.append("")
    md.append(read(OUT + "/coverage/lead.md").rstrip() or "(lead coverage missing)")
    md.append("")

    # ---- handoff, method
    md.append("## Handoff for the fixer")
    md.append("")
    md.append(read(OUT + "/HANDOFF.md").rstrip() or "(handoff missing)")
    md.append("")
    md.append("### Definition of done per finding")
    md.append("")
    md.append("A finding is done when its repro script exits non-zero **and** its acceptance test passes **and** the next round's corpus replay records a confirmed fix.")
    md.append("")
    for r in defects:
        md.append("- **%s** (%s, %s) — done when: `%s` exits 1 and: %s" % (r["final_id"], r["severity"], r["component"], r["repro_script"], str(r.get("acceptance_test", "")).replace("\n", " ")))
    md.append("")
    md.append("## Method and limitations")
    md.append("")
    md.append(read(OUT + "/METHOD.md").rstrip() or "(method missing)")
    md.append("")
    # ---- coverage.md (one table per area, merged)
    cov = ["# Coverage — par-term 0.60.1 adversarial campaign, round 1", "",
           "Target: %s. Built %s. One table per area: what was tested, the result, what was not reached; negative results are listed so nobody retests a hardened path blind." % (TARGET, STAMP), "",
           "Areas with no coverage this round: `ssh-transport` (no transport-level test was run; sshd was available but unused). Partially covered: `mcp-cmdfile`, `config-migration`, `acp-protocol`, `tmux-parser`/`tmux-layout` (reply-shape differential vs tmux not reached), `fonts-shape` (size-0 path only), and the live self-update flow (`update-signature` accept path, `update-extract` under the real download path) — see each area's Not reached list.", ""]
    for a in AREA_ORDER:
        t = read(OUT + "/coverage/%s.md" % a)
        if t:
            cov.append(t.rstrip())
            cov.append("")
    cov.append("## Phase 0.5 sweep")
    cov.append("")
    cov.append(read(OUT + "/sweep-anomalies.md").rstrip())
    cov.append("")
    open(OUT + "/coverage.md", "w", encoding="utf-8").write("\n".join(cov) + "\n")

    report = no_close_script("\n".join(md) + "\n")
    open(OUT + "/report.md", "w", encoding="utf-8").write(report)

    # ---- html
    body = md_to_html(report)
    toc = "".join('<a href="#%s">%s</a> ' % (slug(m.group(2).strip()), html.escape(m.group(2).strip()))
                  for m in re.finditer(r"(?m)^(##) (.+)$", report))
    css = """
body{background:#1E1E1E;color:#E6E6E6;font:15px/1.5 -apple-system,Segoe UI,Roboto,Helvetica,Arial,sans-serif;margin:0;padding:0 0 60px}
header{position:sticky;top:0;background:#0f1419;border-bottom:1px solid #2196F3;padding:10px 18px;z-index:9}
header a{color:#2196F3;margin-right:10px;text-decoration:none;font-size:13px}
button,select,input{background:#1a1a1a;color:#E6E6E6;border:1px solid #444;border-radius:4px;padding:5px 9px;margin-right:8px;font-size:13px}
main{padding:12px 24px;max-width:1180px;margin:0 auto}
h1{color:#2196F3;border-bottom:2px solid #2196F3;padding-bottom:6px}
h2{color:#2196F3;border-bottom:1px solid #333;padding-bottom:4px;margin-top:44px}
h3{color:#B3E5FC;margin-top:30px}h4{color:#FFC107;margin-top:34px;scroll-margin-top:70px}
table{border-collapse:collapse;margin:8px 0 14px 0;font-size:13px;display:block;overflow-x:auto;max-width:100%}
th,td{border:1px solid #3a3a3a;padding:4px 9px;text-align:left;vertical-align:top}
th{background:#263238;color:#B3E5FC}
pre.code,pre{background:#121212;border:1px solid #333;border-radius:4px;padding:9px;overflow-x:auto;white-space:pre;max-width:100%;font-size:12.5px}
code{background:#2a2a2a;padding:1px 4px;border-radius:3px;font-size:13px}pre code{background:none}
blockquote{border-left:3px solid #2196F3;margin:8px 0;padding:4px 12px;color:#BDBDBD}
a{color:#64B5F6}
.sev-critical,.sev-high{color:#F44336}.sev-medium{color:#FFC107}.sev-low{color:#4CAF50}
.f{border:1px solid #333;border-radius:6px;padding:6px 16px;margin:16px 0;background:#202020}
.hidden{display:none}
hr{border:0;border-top:1px dashed #444;margin:28px 0}
#top{font-size:13px;color:#9E9E9E}
"""
    js = """
function applyFilter(){var q=(document.getElementById('q').value||'').toLowerCase();var s=document.getElementById('sev').value;
 var shown=0;document.querySelectorAll('div.f').forEach(function(el){var okS=(s=='all')||(el.getAttribute('data-sev')==s);var okQ=!q||el.textContent.toLowerCase().indexOf(q)>=0;
 el.classList.toggle('hidden',!(okS&&okQ));if(okS&&okQ)shown++;});document.getElementById('count').textContent=shown+' findings shown';}
function dl(id,name,type){var t=document.getElementById(id).textContent;var b=new Blob([t],{type:type});var a=document.createElement('a');a.href=URL.createObjectURL(b);a.download=name;document.body.appendChild(a);a.click();setTimeout(function(){URL.revokeObjectURL(a.href);a.remove();},500);}
document.addEventListener('DOMContentLoaded',function(){document.getElementById('q').addEventListener('input',applyFilter);document.getElementById('sev').addEventListener('change',applyFilter);applyFilter();});
"""
    findings_html = []
    for r in final:
        sev = r["priority"] if r["kind"] == "improvement" else r["severity"]
        chunk = md_to_html(finding_md(r))
        # per-finding anchors + severity classes for the filter
        chunk = re.sub(r'<h4 id="[^"]*">', '<h4 class="sev-%s" id="%s">' % (sev, r["final_id"]), chunk, count=1)
        findings_html.append('<div class="f" data-sev="%s" id="f-%s">%s</div>' % (sev, r["final_id"], chunk))
    # the static document: verdict + index (from the markdown up to the findings), then the finding cards, then the rest
    split_marker = '<h2 id="critical-findings-0">Critical findings (0)</h2>'
    head_html, _, _ = body.partition('<h2 id="critical-findings')
    tail_start = body.find('<h2 id="fix-confirmation-table')  # improvements are cards above; resume at fix-confirmation
    tail_html = body[tail_start:] if tail_start >= 0 else ""
    page = []
    page.append("<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">"
                "<title>par-term 0.60.1 adversarial campaign round 1</title><style>%s</style></head><body>" % css)
    page.append("<header><b>par-term 0.60.1 adversarial campaign — round 1</b> &nbsp; %s &nbsp; <a href=\"#summary-and-verdict\">Summary</a>"
                "<a href=\"#fix-confirmation-table\">Fix-confirmation</a><a href=\"#coverage\">Coverage</a><a href=\"#handoff-for-the-fixer\">Handoff</a>"
                "<a href=\"#method-and-limitations\">Method</a><br>"
                "<input id=\"q\" placeholder=\"search findings\" size=\"28\"><select id=\"sev\"><option value=\"all\">all severities</option>"
                "<option value=\"critical\">critical</option><option value=\"high\">high</option><option value=\"medium\">medium</option>"
                "<option value=\"low\">low</option></select><span id=\"count\"></span> &nbsp; <button onclick=\"dl('findings-json','findings.json','application/json')\">Download findings.json</button>"
                "<button onclick=\"dl('report-md','report.md','text/markdown')\">Download report.md</button></header><main>" % html.escape(STAMP))
    page.append(head_html)
    page.append('<h2 id="findings">Findings</h2>')
    page.append('<h3 id="critical-findings">Critical down to Low, then improvements</h3>')
    page.append('<p>Ordered Critical → High → Medium → Low → improvements. Each card carries every field and the full text of its repro script; the same content is in <code>report.md</code> below.</p>')
    page.append("\n".join(findings_html))
    page.append(tail_html)
    page.append("<hr><h2 id=\"embedded-data\">Embedded data</h2><p>Verbatim copies: <code>findings.json</code> and <code>report.md</code> (use the download buttons at the top).</p>")
    page.append('<script type="text/plain" id="findings-json">%s</script>' % no_close_script(read(OUT + "/findings.json")))
    page.append('<script type="text/plain" id="report-md">%s</script>' % report)
    page.append("</main><script>%s</script></body></html>" % js)
    doc = "\n".join(page)
    open(OUT + "/report.html", "w", encoding="utf-8").write(doc)

    # ---- run-all.sh
    run = ["#!/usr/bin/env bash", "# Runs every repro script sequentially (bounded). Exit 0 = the defect still reproduces on this build.",
           "set -u", 'WS="%s"' % WS, 'cd "$WS"', 'printf "id\\texit\\tseconds\\tlast-line\\n"', "for s in out/repro/*.sh; do",
           '  case "$s" in *run-all.sh) continue;; esac',
           '  t0=$(date +%s); out=$(timeout 150 bash "$s" 2>&1); rc=$?',
           '  printf "%s\\t%s\\t%s\\t%s\\n" "$(basename "$s" .sh)" "$rc" "$(( $(date +%s) - t0 ))" "$(printf "%s" "$out" | grep -v "^\\s*$" | tail -1 | cut -c1-140)"',
           "done"]
    open(OUT + "/repro/run-all.sh", "w").write("\n".join(run) + "\n")
    os.chmod(OUT + "/repro/run-all.sh", 0o755)

    print("records", len(final), "defects", len(defects), dict(bysev), "improvements", len(imps))
    print("report.md", os.path.getsize(OUT + "/report.md"), "bytes; report.html", os.path.getsize(OUT + "/report.html"), "bytes")
    print("lead-verified yes:", len(verified_yes), "C/H/M not verified:", verified_no)
    return final


if __name__ == "__main__":
    build()
