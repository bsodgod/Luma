"""Reads one program or database with IDA's library, without its window, for Luma's page "Code".

ida.py <file> <list>: opens the file, writes all functions into the list, and then answers questions. Both are a line of
JSON each. The file is Luma's own copy or a second name of the person's database, and a database is never saved: what IDA
unpacks lies beside the file it was given, and goes when the input ends.
"""

import json
import os
import re
import sys
import warnings

# Newer versions have other names for some calls. These work from 9.0 on.
warnings.simplefilter("ignore")
# IDA and its plugins print. Their words must not get between the answers.
OUT = os.fdopen(os.dup(1), "w", encoding="utf-8", newline="\n")
os.dup2(2, 1)
sys.stdout = sys.stderr

# So many lines of assembly are shown of one function.
MOST = 20_000
# So many letters of a function's code go to a model, and of the types it uses.
CODE, TYPES = 60_000, 12_000
# A mark in a line of IDA: a color begins or ends, the next sign is meant as it is, colors are swapped, or a place.
ON, OFF, ESC, INV, PLACE = "\x01", "\x02", "\x03", "\x04", "\x28"
# Since 9.5 a word can also say what it is, with one more sign after this one. The first of those is a function.
MEANS, FUNCTION = "\x36", "\x01"


def tell(what):
    OUT.write(json.dumps(what, ensure_ascii=False) + "\n")
    OUT.flush()


def pieces(line, kinds, places):
    """The words of a line with marks: the text, what it is, and the address it stands for or 0.

    `places` says which address a mark means. It holds for the next word only.
    """
    out, colors, at, i = [], [], 0, 0

    def add(text):
        nonlocal at
        kind = next((kinds[c] for c in reversed(colors) if c in kinds), "")
        if text.startswith("//"):
            kind = "c"
        elif kind == "k" and re.match(r"-?\d", text):
            kind = "n"
        named = at if re.search(r"\w", text) else 0
        if named:
            at = 0
        if out and not named and not out[-1][2] and out[-1][1] == kind:
            out[-1][0] += text
        else:
            out.append([text, kind, named])

    start = 0
    while i <= len(line):
        sign = line[i] if i < len(line) else OFF
        if sign not in (ON, OFF, ESC, INV):
            i += 1
            continue
        if i > start:
            add(line[start:i])
        if sign == ON and line[i + 1 : i + 2] == PLACE:
            try:
                at = places(int(line[i + 2 : i + 18], 16))
            except ValueError:
                at = 0
            i += 18
        elif sign == ON and line[i + 1 : i + 2] == MEANS:
            colors.append(line[i + 1 : i + 3])
            i += 3
        elif sign == ON:
            colors.append(line[i + 1 : i + 2])
            i += 2
        elif sign == OFF:
            if colors:
                colors.pop()
            i += 2
        elif sign == ESC:
            if i + 1 < len(line):
                add(line[i + 1])
            i += 2
        else:
            i += 1
        start = i
    return out


def folds(lines):
    """How many lines of notes stand at the top, and which lines only declare variables: the first, and how many."""
    texts = ["".join(p[0] for p in line) for line in lines]
    notes = next((i for i, t in enumerate(texts) if t.strip() and not t.startswith("//")), 0)
    brace = next((i for i, t in enumerate(texts) if t == "{"), None)
    if brace is None:
        return notes, [0, 0]
    end = next((i for i in range(brace + 1, len(texts)) if not texts[i].strip()), brace + 1)
    return notes, [brace + 1, end - brace - 1]


def grouped(uses):
    """Uses by the function they are in, the ones with most first and what is in none last: `uses` has the place, whether it is code, and the function."""
    groups = {}
    for place, code, (start, name) in uses:
        group = groups.setdefault((start, name), {"ea": start, "name": name, "uses": []})
        group["uses"].append([place, code])
    return sorted(groups.values(), key=lambda g: (not g["ea"], -len(g["uses"]), g["ea"]))


def fits(base, first, program):
    """Whether the base of a Windows program can be right when its first part begins there."""
    return not program or base != 0 or first < 1 << 24


def agree(calls):
    """Whether IDA's targets of calls are those that the bytes say: `calls` has the address, the five bytes and IDA's target."""
    right = sum((ea + 5 + int.from_bytes(code[1:], "little", signed=True) - to) & 0xFFFFFFFF == 0 for ea, code, to in calls)
    return right * 2 >= len(calls)


# IDA can now and then open a database wrongly. The base is 0 then, and every call points a little beside its target, so it shows
# the name of another function. Nothing else tells, and wrong names are worse than none.
WRONG = "IDA opened this wrongly: names in it would be those of other functions. Open it again in a moment."


def cut(text, most):
    """The first lines of a text that fit, and a word on what is missing."""
    if len(text) <= most:
        return text
    kept = text[:most].rpartition("\n")[0] or text[:most]
    return f"{kept}\n[... cut here: {len(text) - len(kept)} more letters ...]"


def listed(title, lines, total):
    """A part of what a model is told, or nothing if there is nothing in it."""
    more = f"\n- and {total - len(lines)} more" if total > len(lines) else ""
    return f"\n\n{title}:\n" + "\n".join(f"- {line}" for line in lines) + more if lines else ""


class Ida:
    def __init__(self, file):
        import idapro

        # A new program is taken apart first, which takes a while. A database has that behind it.
        fresh = os.path.splitext(file)[1].lower() not in (".i64", ".idb")
        code = idapro.open_database(file, fresh)
        if code:
            raise RuntimeError(f"IDA could not open it (code {code}). Its license may be in use or missing, or it does not know this kind of file.")
        self.close = idapro.close_database
        import ida_funcs, ida_hexrays, ida_loader, ida_lines, ida_nalt, ida_name, ida_segment, ida_ua, ida_xref, idautils, idc

        self.funcs, self.hexrays, self.lines, self.nalt, self.name = ida_funcs, ida_hexrays, ida_lines, ida_nalt, ida_name
        self.segment, self.ua, self.xref, self.utils, self.idc = ida_segment, ida_ua, ida_xref, idautils, idc
        import ida_ida

        self.program = ida_ida.inf_get_filetype() == ida_ida.f_PE
        self.check()
        if not agree(self.calls(40)):
            raise RuntimeError(WRONG)
        # This is Luma's own copy, and the next time it need not be taken apart again.
        if fresh:
            ida_loader.save_database(file + ".i64", 0)
        self.can = bool(ida_hexrays.init_hexrays_plugin())
        color = lambda *names: {getattr(ida_lines, n) for n in names if hasattr(ida_lines, n)}
        by_sign = lambda table: {sign: kind for kind, signs in table.items() for sign in signs}
        names = color("SCOLOR_CNAME", "SCOLOR_CODNAME", "SCOLOR_IMPNAME", "SCOLOR_DEMNAME", "SCOLOR_CREF") | {MEANS + FUNCTION}
        data = color("SCOLOR_DNAME", "SCOLOR_DATNAME", "SCOLOR_DREF", "SCOLOR_UNAME")
        # The decompiler uses some of the colors for other things.
        self.in_c = by_sign({
            "c": color("SCOLOR_AUTOCMT", "SCOLOR_RPTCMT"),
            "t": color("SCOLOR_TYPE") or {"\x17"},
            "k": color("SCOLOR_KEYWORD"),
            "s": color("SCOLOR_LOCNAME", "SCOLOR_DSTR"),
            "v": color("SCOLOR_LIBNAME"),
            "f": names,
            "d": data,
        })
        self.in_asm = by_sign({
            "c": color("SCOLOR_REGCMT", "SCOLOR_RPTCMT", "SCOLOR_AUTOCMT"),
            "k": color("SCOLOR_KEYWORD", "SCOLOR_INSN"),
            "n": color("SCOLOR_NUMBER", "SCOLOR_DNUM"),
            "s": color("SCOLOR_STRING", "SCOLOR_DSTR", "SCOLOR_CHAR", "SCOLOR_DCHAR"),
            "v": color("SCOLOR_LOCNAME", "SCOLOR_REG"),
            "f": names | color("SCOLOR_LIBNAME"),
            "d": data,
        })

    def calls(self, most):
        """Some calls of an x86 program, for a comparison. Other programs have none of this kind."""
        import ida_bytes, ida_ida

        found = []
        if ida_ida.inf_get_procname().lower() != "metapc":
            return found
        for i in range(min(self.funcs.get_func_qty(), 5000)):
            for ea in self.utils.FuncItems(self.funcs.getn_func(i).start_ea):
                if ida_bytes.get_item_size(ea) == 5 and ida_bytes.get_byte(ea) == 0xE8:
                    found.append((ea, ida_bytes.get_bytes(ea, 5), self.idc.get_operand_value(ea, 0)))
                    if len(found) == most:
                        return found
        return found

    def check(self):
        first = self.segment.get_first_seg()
        if first and not fits(self.nalt.get_imagebase(), first.start_ea, self.program):
            raise RuntimeError(WRONG)

    def shown(self, ea):
        name = self.name.get_name(ea)
        if name[:1] == "?" or name[:2] == "_Z":
            return self.idc.demangle_name(name, self.idc.get_inf_attr(self.idc.INF_SHORT_DN)) or name
        return name

    def about(self):
        segments = [self.segment.getnseg(i) for i in range(self.segment.get_segm_qty())]
        return {
            "base": self.nalt.get_imagebase(),
            "decompiler": self.can,
            "segments": [{"name": self.segment.get_segm_name(s), "start": s.start_ea, "end": s.end_ea} for s in segments],
        }

    def list(self, file):
        """One line for each function: its address, its size and its name."""
        count = self.funcs.get_func_qty()
        with open(file + ".new", "w", encoding="utf-8", newline="\n") as out:
            for i in range(count):
                f = self.funcs.getn_func(i)
                name = (self.shown(f.start_ea) or f"sub_{f.start_ea:X}").replace("\t", " ").replace("\n", " ")
                out.write(f"{f.start_ea:x}\t{f.end_ea - f.start_ea:x}\t{name}\n")
        os.replace(file + ".new", file)
        return count

    def of(self, ea):
        f = self.funcs.get_func(ea)
        if not f:
            raise ValueError(f"IDA has no function at 0x{ea:X}.")
        return f

    def code(self, ask):
        ea, how = ask["ea"], ask.get("how", "c")
        f = self.of(ea)
        said = {"ea": f.start_ea, "how": how, "why": ""}
        if how == "c":
            why = "This IDA has no decompiler for this kind of program." if not self.can else ""
            if not why:
                try:
                    return said | self.pseudocode(f, ea)
                except self.hexrays.DecompilationFailure as error:
                    why = f"IDA could not decompile it: {error}"
            said |= {"how": "asm", "why": why}
        return said | self.assembly(f, ea)

    def pseudocode(self, f, ea):
        failed = self.hexrays.hexrays_failure_t()
        done = self.hexrays.decompile(f, failed)
        if not done:
            raise self.hexrays.DecompilationFailure(failed.desc() or "no reason given")

        def place(value):
            anchor = self.hexrays.ctree_anchor_t()
            anchor.value = value
            if not anchor.is_citem_anchor() or anchor.get_index() >= len(done.treeitems):
                return 0
            item = done.treeitems[anchor.get_index()]
            return item.cexpr.obj_ea if item.op == self.hexrays.cot_obj else 0

        lines = [pieces(line.line, self.in_c, place) for line in done.get_pseudocode()]
        notes, vars = folds(lines)
        return {"lines": lines, "notes": notes, "vars": vars, "at": self.line_of(done, ea) if ea != f.start_ea else None, "more": 0}

    def line_of(self, done, ea):
        """The line with what this instruction became, or None."""
        best = None
        for item in done.treeitems:
            if item.ea == self.idc.BADADDR or item.ea > ea or (best and item.ea < best.ea):
                continue
            best = item
        try:
            return done.find_item_coords(best)[1] if best else None
        except Exception:
            return None

    def assembly(self, f, ea):
        lines, at, more = [], None, 0
        for item in self.utils.FuncItems(f.start_ea):
            if len(lines) >= MOST:
                more += 1
                continue
            if item <= ea:
                at = len(lines)
            text = self.lines.generate_disasm_line(item, 0) or ""
            here = pieces(text, self.in_asm, lambda value, item=item: 0 if value == item else value)
            lines.append([[f"{item:X}  ", "p", 0]] + here)
        return {"lines": lines, "notes": 0, "vars": [0, 0], "at": at if ea != f.start_ea else None, "more": more}

    def uses(self, ask):
        ea, all, names = ask["ea"], [], {}
        for x in self.utils.XrefsTo(ea, self.xref.XREF_FAR):
            f = self.funcs.get_func(x.frm)
            if f:
                home = names.setdefault(f.start_ea, (f.start_ea, self.shown(f.start_ea)))
            else:
                segment = self.segment.getseg(x.frm)
                home = (0, self.segment.get_segm_name(segment) if segment else "")
            all.append((x.frm, bool(x.iscode), home))
        return {"ea": ea, "name": self.shown(ea) or f"0x{ea:X}", "total": len(all), "code": sum(u[1] for u in all), "groups": grouped(all)}

    def told(self, ask):
        """A function in words for a model: its code, who uses it, what it uses, and its types. `names` says where those are."""
        said = self.code(ask)
        start = said["ea"]
        f, own = self.of(start), self.shown(start) or f"sub_{start:X}"
        names, seen, calls, data = {own: start}, set(), [], []
        for piece in (p for line in said["lines"] for p in line if p[2]):
            ea, name = piece[2], self.shown(piece[2])
            # The decompiler can call it otherwise, such as something from another program.
            names.setdefault(piece[0], ea)
            if not name or ea in seen or start <= ea < f.end_ea:
                continue
            seen.add(ea)
            names[name] = ea
            begins = self.funcs.get_func(ea)
            kind = self.idc.get_type(ea) or ""
            (calls if begins and begins.start_ea == ea else data).append(f"{name} at 0x{ea:X}" + (f": {kind}" if kind else ""))
        uses = self.uses({"ea": start})
        callers = [g for g in uses["groups"] if g["ea"]]
        for g in callers[:30]:
            names.setdefault(g["name"], g["ea"])
        # Every function stands in .pdata, so that says nothing.
        apart = [f"0x{place:X} {g['name']}" for g in uses["groups"] if not g["ea"] and g["name"] != ".pdata" for place, _ in g["uses"]]
        text = "\n".join("".join(p[0] for p in line) for line in said["lines"])
        what = "Pseudocode" if said["how"] == "c" else "Assembly"
        parts = [
            f"Function: {own}\nAddress: 0x{start:X} (image base 0x{self.nalt.get_imagebase():X}), {f.end_ea - start} bytes",
            f"\n{said['why']}" if said["why"] else "",
            f"\n\n{what}:\n{cut(text, CODE)}",
            listed("Functions it uses", calls[:60], len(calls)),
            listed("Data it uses", data[:40], len(data)),
            listed(f"Used {sum(len(g['uses']) for g in callers)} times by functions", [f"{g['name']} at 0x{g['ea']:X}, {len(g['uses'])} times" for g in callers[:30]], len(callers)),
            listed("Also named in data, such as a table", apart[:10], len(apart)),
            "" if callers or apart else "\n\nIDA knows of nothing that uses it.",
        ]
        types = self.types(f) if said["how"] == "c" else ""
        if types:
            parts.append(f"\n\nTypes of its variables:\n{cut(types, TYPES)}")
        return {"ea": start, "text": "".join(parts), "names": list(names.items())}

    def types(self, f):
        """The structures and enums that its variables have, as they are written in C."""
        import ida_typeinf as t

        done, found = self.hexrays.decompile(f), {}
        for var in done.get_lvars() if done else []:
            kind = t.tinfo_t(var.type())
            while kind.is_ptr_or_array():
                kind = kind.get_ptrarr_object()
            name = kind.get_type_name()
            if name and name not in found and (kind.is_udt() or kind.is_enum()):
                found[name] = kind._print(name, t.PRTYPE_MULTI | t.PRTYPE_TYPE | t.PRTYPE_SEMI | t.PRTYPE_DEF) or ""
        return "\n".join(text.strip() for text in found.values() if text.strip())

    def named(self, ask):
        ea = self.name.get_name_ea(self.idc.BADADDR, ask["name"])
        if ea == self.idc.BADADDR:
            raise ValueError(f"Nothing in this program is called {ask['name']}.")
        return {"ea": ea}


def main(file, list):
    # One line at a time, for reading ahead would hold back a question.
    read = os.fdopen(os.dup(0), "r", encoding="utf-8")
    try:
        ida = Ida(file)
        about = ida.about()
        about["functions"] = ida.list(list)
    except Exception as error:
        return tell({"type": "failed", "why": str(error)})
    tell({"type": "ready", **about})
    does = {"code": ida.code, "uses": ida.uses, "named": ida.named, "told": ida.told}
    try:
        while line := read.readline():
            ask = json.loads(line)
            try:
                ida.check()
                tell({"id": ask["id"], "ok": True, "data": does[ask["op"]](ask)})
            except Exception as error:
                tell({"id": ask["id"], "ok": False, "error": str(error) or type(error).__name__})
    finally:
        ida.close(False)


if __name__ == "__main__":
    main(*sys.argv[1:3])
