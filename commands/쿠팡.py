"""쿠팡에서 검색해 1매 · 1개 · 100g당 값이 싼 순서로 추림: pc 쿠팡 <검색어> [--pages 3] [--top 10] [--sheet 표이름]

낮은가격순으로 앞의 몇 쪽을 뒤에서 열어 읽고 닫는다. 배송비가 적혀 있으면 더해서 나눈다. --sheet를 주면 링크까지 「결과」 표에 넣는다.
"""
import argparse
import re
import sys
from collections import Counter
from urllib.parse import parse_qs, quote, urlsplit

from _pc import PcError, do, sheet, tables

UNIT = re.compile(r"\((\d*)\s*([^\d\s()]+)당\s*([\d,]+)원\)")  # (1매당 7원), (100g당 1,200원)
PRICE = re.compile(r"(?:(?:\d+%|[\d,]+원)\s*)*[\d,]+원(?!\s*캐시)")  # 12,000원 45% 6,600원: 마지막이 지금 값
SALE = re.compile(r"\s*(?:쿠폰)?할인(?:\s*·\s*\S+ 남음)?\s*$")
STAR = re.compile(r"★([\d.]+)\s*\(([\d,]+)\)")
COMES = re.compile(r"(?:오늘|내일|모레|\d+/\d+)(?:\(.\))?(?: 새벽)? 도착(?: 예정)?")
SHIP = re.compile(r"배송비 ([\d,]+)원")
COUNT = re.compile(r"(\d+)\s*(?:매|개|팩|세트|입|롤|봉|병|캔|포|정)")
SIZE = re.compile(r"([\d.]*\d)\s*(ml|l|kg|g)(?![a-z])", re.I)

num = lambda s: int(s.replace(",", ""))


def exact(name, price, per, unit, each):
    """쿠팡은 「1매당 7원」처럼 반올림해서 적는다. 이름의 개수나 용량으로 나눈 값이 그것과 맞으면 그쪽을 쓴다"""
    n = [int(x) for x in COUNT.findall(name)]
    if unit.lower() in ("ml", "g"):
        n = [float(x) * (1000 if u.lower() in ("l", "kg") else 1) for x, u in SIZE.findall(name)] + n
    for total in [a * b for i, a in enumerate(n) for b in n[i + 1:]] + n:
        if total and abs(price * per / total - each) <= 0.5:
            return price * per / total
    return each


def goods(text, link):
    """목록의 한 줄에서 상품을 읽는다. 상품이 아니거나 품절이면 None"""
    p = PRICE.search(text)
    if "/vp/products/" not in link or not p or "일시품절" in text:
        return None
    name = SALE.sub("", re.sub(r"^와우 [\d,]+원 캐시 적립 ", "", text[:p.start()])).strip()
    price = num(re.findall(r"([\d,]+)원", p[0])[-1])
    u, star, comes, ship = UNIT.search(text), STAR.search(text), COMES.search(text), SHIP.search(text)
    per, unit, each = (int(u[1] or 1), u[2], num(u[3])) if u else (1, "", 0)
    fee = num(ship[1]) if ship else 0
    at = urlsplit(link)
    q = parse_qs(at.query)
    ids = "&".join(f"{k}={q[k][0]}" for k in ("itemId", "vendorItemId") if k in q)
    return {
        "id": q.get("vendorItemId", [link])[0], "name": name, "price": price, "fee": fee, "per": per, "unit": unit,
        "each": exact(name, price, per, unit, each) * (price + fee) / price if u else price + fee,
        "star": star[1] if star else "", "said": num(star[2]) if star else 0,
        "comes": comes[0] if comes else "", "link": f"https://{at.netloc}{at.path}" + (f"?{ids}" if ids else ""),
    }


def main():
    p = argparse.ArgumentParser(prog="pc 쿠팡", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("word", nargs="+", help="검색어")
    p.add_argument("--pages", type=int, default=3, choices=range(1, 11), metavar="1~10")
    p.add_argument("--top", type=int, default=10)
    p.add_argument("--sheet", help="넣을 표 이름")
    p.add_argument("--site", default="https://www.coupang.com", help=argparse.SUPPRESS)  # 시험용
    a = p.parse_args()
    word = " ".join(a.word)

    # 한 번에 열면 화면이 멎었는지는 마지막에 한 번만 본다
    said, failed = "", None
    try:
        said = do(*({"open": f"{a.site}/np/search?q={quote(word)}&sorter=salePriceAsc&page={n}"} for n in range(1, a.pages + 1)))
    except PcError as e:
        said, failed = str(e), e
    tabs = re.findall(r"^\d+ open: (t\d+)", said, re.M)
    try:
        if failed:
            raise failed
        # 검색 결과가 가장 긴 목록이다. 나머지는 추천과 광고
        lists = [[one["rows"][1:] for one in tables(t) if one.get("list")] for t in tabs]
        rows = [r for v in lists for r in max(v, key=len, default=[])]
    finally:
        if tabs:
            do(*({"close": t} for t in tabs))

    found = [g for g in (goods(*r) for r in rows) if g]
    if not found:
        sys.exit("상품을 못 찾음. 쿠팡이 막았거나 화면이 바뀌었는지 열어 보세요")
    once = {g["id"]: g for g in found}.values()  # 쪽을 넘기는 사이 밀려 두 번 나온 것
    unit = Counter(g["unit"] for g in once if g["unit"]).most_common(1)
    unit = unit[0][0] if unit else ""
    per = Counter(g["per"] for g in once if g["unit"] == unit).most_common(1)[0][0]
    kept = [g | {"each": g["each"] * per / g["per"]} for g in once if g["unit"] == unit]
    kept.sort(key=lambda g: (g["each"], g["price"] + g["fee"]))
    label = f"{per}{unit}당" if unit else "값"
    out = f" (단위가 다른 {len(once) - len(kept)}개는 뺌)" if len(kept) < len(once) else ""
    print(f"{word}: {len(tabs)}쪽에서 {len(once)}개, {label} 싼 순서{out}")
    top = kept[:a.top]
    for i, g in enumerate(top, 1):
        each = f"{g['each']:,.{int(g['each'] < 100)}f}원 | " if unit else ""
        fee = f" + 배송비 {g['fee']:,}원" if g["fee"] else ""
        star = f" | ★{g['star']} ({g['said']:,})" if g["star"] else ""
        comes = f" | {g['comes']}" if g["comes"] else ""
        print(f"{i}. {each}{g['price']:,}원{fee} | {g['name']}{star}{comes}" + ("" if a.sheet else f"\n   {g['link']}"))
    if a.sheet:
        cols = ["상품", "가격", label if unit else "단위당", "평점", "리뷰", "링크"]
        print(sheet(a.sheet, cols, [[g["name"], g["price"] + g["fee"], round(g["each"], 1) if unit else None, float(g["star"] or 0) or None, g["said"], g["link"]] for g in top]))


try:
    main()
except PcError as e:
    sys.exit(str(e))
