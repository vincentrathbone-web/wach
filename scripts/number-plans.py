"""Build src-tauri/src/plans.rs (phone number lengths by country) from Google's
libphonenumber metadata.

    curl -sSfLo PhoneNumberMetadata.xml https://raw.githubusercontent.com/google/libphonenumber/master/resources/PhoneNumberMetadata.xml
    python -I scripts/number-plans.py PhoneNumberMetadata.xml "<source note>" > src-tauri/src/plans.rs

Per country (ISO code): its calling code; where several countries share a
calling code, the number starts that pick this one (libphonenumber's
leadingDigits, or for countries without them, the starts where its own number
patterns match and the main country's don't, found by seeded sampling);
the lengths a number may have after the calling code (fixed line, mobile and
VoIP); and the usual ones (the example numbers' lengths, plus the mobile
lengths when there are at most two). Needs only the Python standard library.
"""
import random
import re
import sys
import xml.etree.ElementTree as ET


def lengths(spec):
    out = set()
    if not spec or spec == "-1":
        return out
    for part in re.findall(r"\[[^\]]+\]|\d+", spec):
        if part.startswith("["):
            for a, b in re.findall(r"(\d+)-(\d+)", part):
                out.update(range(int(a), int(b) + 1))
            out.update(int(x) for x in re.findall(r"\d+", re.sub(r"\d+-\d+", "", part[1:-1])))
        else:
            out.add(int(part))
    return out


def type_lengths(terr, name, general):
    el = terr.find(name)
    if el is None:
        return set()
    pl = el.find("possibleLengths")
    return set(general) if pl is None else lengths(pl.get("national"))


def example_len(terr, name):
    el = terr.find(name)
    ex = None if el is None else el.find("exampleNumber")
    return len(ex.text.strip()) if ex is not None and ex.text else None


def expand(pat):
    """A leadingDigits pattern (digits, [classes], (?:groups), |) as its
    literal number starts; None if it uses anything else."""
    pat = re.sub(r"\s+", "", pat)
    pos = 0

    def alt():
        nonlocal pos
        res = seq()
        while pos < len(pat) and pat[pos] == "|":
            pos += 1
            res += seq()
        return res

    def seq():
        nonlocal pos
        res = [""]
        while pos < len(pat) and pat[pos] not in "|)":
            c = pat[pos]
            if c == "(":
                if not pat.startswith("(?:", pos):
                    raise ValueError(pat)
                pos += 3
                opts = alt()
                if pat[pos] != ")":
                    raise ValueError(pat)
                pos += 1
            elif c == "[":
                end = pat.index("]", pos)
                body, pos, opts, i = pat[pos + 1:end], end + 1, [], 0
                while i < len(body):
                    if i + 2 < len(body) and body[i + 1] == "-":
                        opts += [str(d) for d in range(int(body[i]), int(body[i + 2]) + 1)]
                        i += 3
                    else:
                        opts.append(body[i])
                        i += 1
            elif c.isdigit():
                pos, opts = pos + 1, [c]
            else:
                raise ValueError(pat)
            if pos < len(pat) and pat[pos] in "?{*+":
                raise ValueError(pat)
            res = [a + b for a in res for b in opts]
        return res

    try:
        out = alt()
        return out if pos == len(pat) else None
    except (ValueError, IndexError):
        return None


def patterns(terr):
    out = []
    for name in ("fixedLine", "mobile"):
        el = terr.find(name)
        if el is not None and el.find("nationalNumberPattern") is not None:
            out.append(re.compile(re.sub(r"\s+", "", el.find("nationalNumberPattern").text)))
    return out


def derive(terr, main, possible, plen):
    rnd = random.Random(7)
    mine, theirs = patterns(terr), patterns(main)
    found = []
    for n in range(10 ** (plen - 1), 10 ** plen):
        p = str(n)
        for L in (x for x in possible if x > plen):
            if any(
                any(r.fullmatch(num) for r in mine) and not any(r.fullmatch(num) for r in theirs)
                for num in (p + "".join(rnd.choice("0123456789") for _ in range(L - plen)) for _ in range(150))
            ):
                found.append(p)
                break
    return found


def collapse(prefixes):
    s = set(prefixes)
    changed = True
    while changed:
        changed = False
        for q in sorted({p[:-1] for p in s if len(p) > 1}, key=len, reverse=True):
            kids = {q + d for d in "0123456789"}
            if kids <= s:
                s = (s - kids) | {q}
                changed = True
    return sorted(s)


def plans(path):
    terrs = [t for t in ET.parse(path).getroot().iter("territory") if re.fullmatch(r"[A-Z]{2}", t.get("id"))]
    by_code = {}
    for t in terrs:
        by_code.setdefault(t.get("countryCode"), []).append(t)
    out = []
    for t in terrs:
        cc = t.get("countryCode")
        shared = len(by_code[cc]) > 1
        main = not shared or t.get("mainCountryForCode") == "true"
        gd = t.find("generalDesc")
        gpl = None if gd is None else gd.find("possibleLengths")
        general = lengths(gpl.get("national")) if gpl is not None else set()
        possible = set()
        for name in ("fixedLine", "mobile", "voip"):
            possible |= type_lengths(t, name, general)
        mobile = type_lengths(t, "mobile", general)
        usual = {x for x in (example_len(t, "mobile"), example_len(t, "fixedLine")) if x}
        if 0 < len(mobile) <= 2:
            usual |= mobile
        usual &= possible
        starts = []
        if shared and not main:
            ld = t.get("leadingDigits")
            if ld:
                starts = expand(ld)
                if starts is None:
                    raise SystemExit(f"Can't read leadingDigits of {t.get('id')}: {ld}")
            else:
                m = next(x for x in by_code[cc] if x.get("mainCountryForCode") == "true")
                starts = collapse(derive(t, m, sorted(possible), 3 if cc == "1" else 4))
        out.append(dict(iso=t.get("id"), cc=cc, main=main, starts=starts, possible=sorted(possible), usual=sorted(usual)))
    # A start claimed by two smaller countries of one code says nothing: leave it to the main one.
    for cc, ts in by_code.items():
        rows = [r for r in out if r["cc"] == cc and not r["main"]]
        seen = {}
        for r in rows:
            for s in r["starts"]:
                seen[s] = seen.get(s, 0) + 1
        for r in rows:
            r["starts"] = [s for s in r["starts"] if seen[s] == 1]
    return out


def main():
    path, source = sys.argv[1], sys.argv[2]
    rows = plans(path)
    w = sys.stdout.write
    w("//! Phone number lengths by country. Generated by scripts/number-plans.py from\n")
    w("//! Google's libphonenumber metadata (PhoneNumberMetadata.xml, Apache-2.0):\n")
    w(f"//! {source}. Don't edit by hand: run the script again.\n\n")
    w("/// One country's numbers.\n")
    w("pub struct Plan {\n")
    w("    /// ISO 3166 code (\"ZA\").\n    pub iso: &'static str,\n")
    w("    /// Calling code (\"27\").\n    pub code: &'static str,\n")
    w("    /// The country WACH picks for this calling code when no `starts` match.\n    pub main: bool,\n")
    w("    /// Where countries share a calling code: number starts (after the code) that pick this one.\n")
    w("    pub starts: &'static [&'static str],\n")
    w("    /// Lengths a number may have after the calling code.\n    pub lengths: &'static [u8],\n")
    w("    /// The usual lengths (most numbers have one of these).\n    pub usual: &'static [u8],\n")
    w("}\n\n")
    w("pub const PLANS: &[Plan] = &[\n")
    for r in sorted(rows, key=lambda r: r["iso"]):
        starts = ", ".join(f'"{s}"' for s in r["starts"])
        w(f'    Plan {{ iso: "{r["iso"]}", code: "{r["cc"]}", main: {str(r["main"]).lower()}, starts: &[{starts}], '
          f'lengths: &[{", ".join(map(str, r["possible"]))}], usual: &[{", ".join(map(str, r["usual"]))}] }},\n')
    w("];\n")


main()
