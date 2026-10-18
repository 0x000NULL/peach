"""Extracts each PDF under tools/ref into a text file beside it (<name>.txt), one
"=== page N ===" header per page, for searching. Run with tools/venv's python (pypdf).
The texts stay in tools/ (gitignored) like the PDFs."""
import pathlib
import sys

import pypdf

root = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "tools/ref")
for pdf in sorted(root.rglob("*.pdf")):
    out = pdf.with_suffix(".txt")
    if out.exists() and out.stat().st_mtime >= pdf.stat().st_mtime:
        continue
    reader = pypdf.PdfReader(str(pdf))
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for i, page in enumerate(reader.pages, 1):
            try:
                text = page.extract_text() or ""
            except Exception as e:  # a broken page must not stop the rest
                text = f"[extract failed: {e}]"
            f.write(f"=== page {i} ===\n{text}\n")
    print(out, len(reader.pages))
