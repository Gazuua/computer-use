"""웹 표를 엑셀로 저장: pc table <탭> [파일.xlsx | 파일.csv] [--n 표번호] [--force]

파일을 안 적으면 어떤 표가 있는지만 보여 준다. 표가 여럿이면 시트 하나에 표 하나.
상품처럼 되풀이되는 목록은 「글, 주소」 두 칸으로 담는다. 표가 있는 페이지에서는 번호로 골라야 담긴다.
"""
import argparse
import csv
import os
import re
import sys

from _pc import PcError, tables

NUM = re.compile(r"[+-]?(\d{1,3}(,\d{3})+|\d+)(\.\d+)?")


def cell(t):
    """(값, 표시 형식). 숫자로만 된 칸과 「1,200원」, 「3.5%」는 숫자로 바꾼다"""
    body, unit = (t[:-1].strip(), t[-1]) if t[-1:] in ("원", "%") else (t, "")
    digits = body.lstrip("+-").replace(",", "")
    # 0으로 시작하는 번호와 열다섯 자리가 넘는 수는 숫자로 바꾸면 달라진다
    if not NUM.fullmatch(body) or re.match(r"0\d", digits) or len(digits.replace(".", "")) > 15:
        return t, None
    v = float(body.replace(",", "")) if "." in body else int(body.replace(",", ""))
    if unit == "%":
        places = len(body.partition(".")[2])
        return round(v / 100, places + 2), "0" + ("." + "0" * places if places else "") + "%"
    if unit:
        return v, '#,##0"원"'
    # 12.10이 12.1로 보이지 않게 소수 자릿수를 지킨다
    form = ("#,##0" if "," in body else "0") + ("." + "0" * len(body.partition(".")[2]) if "." in body else "")
    return v, None if form == "0" else form


def save_csv(path, t):
    # 엑셀이 식으로 읽을 글은 앞에 작은따옴표를 붙인다
    safe = lambda c: "'" + c if c[:1] in "=@+-" and c[:1] and cell(c)[0] == c else c
    with open(path, "w", newline="", encoding="utf-8-sig") as f:
        csv.writer(f).writerows([safe(c) for c in r] for r in t["rows"])


def save_xlsx(path, picked):
    from openpyxl import Workbook
    from openpyxl.cell.cell import ILLEGAL_CHARACTERS_RE
    from openpyxl.styles import Font
    from openpyxl.utils import get_column_letter

    book, used = Workbook(), set()
    book.remove(book.active)
    for i, t in picked:
        name = base = re.sub(r"[\\/*?:\[\]]", " ", t["title"]).strip(" '")[:28] or f"표{i}"
        n = 2
        while name.lower() in used:
            name, n = f"{base[:25]} {n}", n + 1
        used.add(name.lower())
        s = book.create_sheet(name)
        for y, row in enumerate(t["rows"], 1):
            for x, text in enumerate(row, 1):
                v, form = cell(text) if y > 1 else (text, None)
                c = s.cell(y, x, ILLEGAL_CHARACTERS_RE.sub("", v) if isinstance(v, str) else v)
                if isinstance(v, str):
                    c.data_type = "s"  # 웹의 글이 식으로 돌지 않게
                if form:
                    c.number_format = form
        for c in s[1]:
            c.font = Font(bold=True)
        s.freeze_panes = "A2"
        # 한글은 두 칸을 차지한다
        for x, col in enumerate(zip(*t["rows"][:200]), 1):
            wide = max(sum(2 if ord(k) > 0x1100 else 1 for k in c) for c in col)
            s.column_dimensions[get_column_letter(x)].width = min(max(wide + 2, 6), 60)
    book.save(path)


def main():
    p = argparse.ArgumentParser(prog="pc table", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("tab", help="t번호, 제목이나 주소 일부")
    p.add_argument("file", nargs="?")
    p.add_argument("--n", type=int, help="표 번호")
    p.add_argument("--force", action="store_true", help="있는 파일을 덮어씀")
    a = p.parse_args()

    found = list(enumerate(tables(a.tab), 1))
    if not found:
        sys.exit("표가 없음")
    picked = [f for f in found if a.n in (None, f[0])]
    if a.file and a.n is None:
        picked = [f for f in found if not f[1].get("list")] or found
    if not picked:
        sys.exit(f"{a.n}번 표가 없음. 표는 {len(found)}개")
    if not a.file:
        for i, t in picked:
            r = t["rows"]
            first = r[1][:1] if t.get("list") else r[0][:8]
            print(f"{i}. {t['title'] or '(제목 없음)'}: {'목록 ' if t.get('list') else ''}{len(r)}줄 {len(r[0])}칸 | " + " · ".join(c[:20] for c in first))
        return
    path = os.path.abspath(a.file)
    if os.path.exists(path) and not a.force:
        sys.exit(f"이미 있는 파일: {path}. 덮어쓰려면 --force")
    if path.lower().endswith(".csv"):
        if len(picked) > 1:
            sys.exit(f"csv에는 표 하나만 담김. --n 으로 고르세요 (1~{len(found)})")
        save_csv(path, picked[0][1])
    elif path.lower().endswith(".xlsx"):
        save_xlsx(path, picked)
    else:
        sys.exit("파일 이름은 .xlsx나 .csv로 끝나야 함")
    print(f"{path}: 표 {len(picked)}개, {sum(len(t['rows']) for _, t in picked)}줄")


try:
    main()
except PcError as e:
    sys.exit(str(e))
