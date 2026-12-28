# Luma's hand, a plugin for IDA. Luma put this file here and takes it away again, on its page "Doors".
# It writes what you ticked in Luma, each only if what you saw there still stands there, and remembers what stood
# somewhere before it was changed, as long as IDA runs.
# It runs nothing that it is sent, starts no program, removes no function and never saves.
import collections
import json
import os
import threading
import time

import ida_auto
import ida_bytes
import ida_funcs
import ida_ida
import ida_idaapi
import ida_idp
import ida_kernwin
import ida_loader
import ida_name
import ida_nalt
import ida_range
import ida_typeinf
import ida_undo

# Luma writes its folder here.
HOME = ""
MOST = 1000
# So many places in one turn, and so many changes in all, are remembered. A run of bytes is this long at most.
FULL, KEPT, RUN = 20_000, 50_000, 4096
NONE = ida_idaapi.BADADDR
# Stands before a name that IDA made itself from what it found there, such as aHello. No name has a space in it.
AUTO = "auto "


def who():
    path, sum = ida_loader.get_path(ida_loader.PATH_TYPE_IDB) or "", ida_nalt.retrieve_input_file_sha256()
    try:
        saved = int(os.path.getmtime(path) * 1000)
    except OSError:
        saved = 0
    # A file name can hold signs that no text can, and the same path has to come back.
    path = path.encode("utf-8", "replace").decode("utf-8")
    return {"v": 2, "program": ida_nalt.get_root_filename() or "", "database": path, "sum": sum.hex()[:12] if sum else "", "base": hex(ida_nalt.get_imagebase()),
            "min": hex(ida_ida.inf_get_min_ea()), "end": hex(ida_ida.inf_get_max_ea()), "saved": saved}


def busy():
    """IDA analyses now. Switched off with something left to do, it never says that it is done."""
    return ida_auto.is_auto_enabled() and not ida_auto.auto_is_ok()


def read(kind, ea, like=""):
    """What stands there now. IDA's own sub_140001000 is no name. Of bytes as many as in `like`."""
    if kind == "name":
        flags, name = ida_bytes.get_flags(ea), ida_name.get_name(ea) or ""
        return name if ida_bytes.has_user_name(flags) else AUTO + name if ida_bytes.has_auto_name(flags) else ""
    if kind in ("fcmt", "rfcmt"):
        func = ida_funcs.get_func(ea)
        return (ida_funcs.get_func_cmt(func, kind == "rfcmt") if func else "") or ""
    if kind in ("cmt", "rcmt"):
        return ida_bytes.get_cmt(ea, kind == "rcmt") or ""
    if kind == "type":
        # Under its own name, the declaration of a function would be another one as soon as the function is renamed.
        tif = ida_typeinf.tinfo_t()
        has = ida_nalt.get_tinfo(tif, ea)
        return ida_typeinf.print_tinfo("", 0, 0, ida_typeinf.PRTYPE_1LINE, tif, "f" if tif.is_func() else "", "") or "" if has else ""
    if kind == "bytes":
        return (ida_bytes.get_bytes(ea, len(like) // 2) or b"").hex()
    if kind == "func":
        func = ida_funcs.get_func(ea)
        return "" if not func else "start" if func.start_ea == ea else "inside"
    raise ValueError(kind)


def write(kind, ea, new):
    if kind == "name":
        own = new.startswith(AUTO)
        how = ida_name.SN_AUTO if own else ida_name.SN_NON_AUTO if new else 0
        ida_name.set_name(ea, new[len(AUTO):] if own else new, ida_name.SN_CHECK | ida_name.SN_NOWARN | how)
    elif kind in ("fcmt", "rfcmt"):
        func = ida_funcs.get_func(ea)
        if func:
            ida_funcs.set_func_cmt(func, new, kind == "rfcmt")
    elif kind == "type":
        declare(ea, new)
    elif kind == "bytes":
        for at, byte in enumerate(bytes.fromhex(new), ea):
            if ida_bytes.get_original_byte(at) == byte:
                ida_bytes.revert_byte(at)
            else:
                ida_bytes.patch_byte(at, byte)
    else:
        ida_bytes.set_cmt(ea, new, kind == "rcmt")


def declare(ea, text):
    """The declaration of a function, as `read` gives it. If IDA cannot read it any more, a type in it is gone."""
    func, tif = ida_funcs.get_func(ea), ida_typeinf.tinfo_t()
    if not func or func.start_ea != ea:
        raise ValueError("function")
    if not text:
        ida_nalt.del_tinfo(ea)
    elif ida_typeinf.parse_decl(tif, ida_typeinf.get_idati(), text + ";", ida_typeinf.PT_SIL) is None or not tif.is_func():
        raise ValueError("type")
    else:
        ida_typeinf.apply_tinfo(ea, tif, ida_typeinf.TINFO_DEFINITE)


def look(place):
    ea = int(place["ea"], 16)
    if not ida_bytes.is_mapped(ea):
        return {"ea": ""}
    func, new = ida_funcs.get_func(ea), place.get("name", "")
    start = bool(func and func.start_ea == ea)
    # The server ida-pro-mcp writes the repeatable one too, for that one shows in decompiled code.
    kinds = ("rfcmt", "fcmt") if start else ("cmt", "rcmt")
    how = next((kind for kind in kinds if read(kind, ea)), kinds[0])
    other = ida_name.get_name_ea(NONE, new) if new else NONE
    return {"ea": hex(ea), "name": read("name", ea), "shown": ida_name.get_name(ea) or "", "func": "start" if start else ida_name.get_name(func.start_ea) or "?" if func else "",
            "how": how, "cmt": read(how, ea), "taken": hex(other) if other not in (NONE, ea) else ""}


def has(place):
    """What stands there now, or nothing if the program has no such place."""
    ea = int(place["ea"], 16)
    return read(place["kind"], ea, place.get("was", "")) if ida_bytes.is_mapped(ea) else None


def put(place):
    """Sets it only if what is there is what the person saw."""
    kind, ea, was, new = place["kind"], int(place["ea"], 16), place["was"], place["new"]
    now = read(kind, ea, was)
    if now == new:
        return ["same", now]
    if now != was:
        return ["other", now]
    write(kind, ea, new)
    now = read(kind, ea, was)
    # IDA may take a text and change it. That is in the database then, and has to be known.
    return ["done" if now == new else "no" if now == was else "changed", now]


def each(act, places, wrong):
    for place in places[:MOST]:
        try:
            yield act(place)
        except Exception as error:
            yield wrong(str(error)[:200])


def answer(ask, watch):
    # Luma does not wait any more, and has said so.
    if time.time() * 1000 > ask["until"]:
        return {"why": "late"}
    now = who()
    # Asked again here, for between two requests another file may have been opened in this window.
    if any(now[key] != ask[key] for key in ("sum", "base", "database")):
        return {"why": "other"}
    if ask["do"] == "look":
        return {"places": list(each(look, ask["places"], lambda _: {"ea": ""}))}
    if ask["do"] == "read":
        return {"places": list(each(has, ask["places"], lambda _: None))}
    if ask["do"] == "past":
        return watch.between(ask["from"], ask["to"], ask.get("skip", 0))
    if ask["do"] != "put" or busy():
        return {"why": "busy"}
    if ask.get("first"):
        try:
            ida_undo.create_undo_point("luma:put", "Luma")
        except Exception:
            pass
    watch.step()
    watch.own = True
    try:
        done = list(each(put, ask["places"], lambda why: ["no", why]))
    finally:
        watch.own = False
    ida_kernwin.refresh_idaview_anyway()
    return {"places": done}


class Watch(ida_idp.IDB_Hooks):
    """Remembers what stood somewhere before it changed. It writes nothing, asks nothing and forgets when IDA ends."""

    def __init__(self):
        super().__init__()
        # Each run of something in IDA has its number. What the person does by an action of IDA's is told apart, and what Luma writes itself is not noted.
        self.turn, self.person, self.own = 0, False, False
        self.forget()

    def forget(self):
        self.since, self.first, self.lost, self.past = time.time(), {}, [], collections.deque(maxlen=KEPT)

    def step(self, person=False):
        """Something else begins."""
        self.settle()
        self.turn, self.person = self.turn + 1, person

    def note(self, kind, at, old):
        """What was there before the first change of this turn. An error must not reach IDA, which calls this in the middle of its work."""
        try:
            if self.own or (kind, at) in self.first or not ida_bytes.is_mapped(at):
                return
            if len(self.first) < FULL:
                self.first[kind, at] = time.time(), old()
            else:
                self.lost = [*self.lost[-99:], time.time()]
        except Exception:
            pass

    def renamed(self, ea, new, local, old):
        # IDA's own sub_140001000 ends in its address, and so can a name that somebody gave.
        if not local:
            self.note("name", ea, lambda: "" if not old or old.upper().endswith(f"_{ea:X}") and not ida_name.is_uname(old) else old)

    def changing_cmt(self, ea, again, new):
        kind = "rcmt" if again else "cmt"
        self.note(kind, ea, lambda: read(kind, ea))

    def changing_range_cmt(self, sort, range, cmt, again):
        kind, ea = "rfcmt" if again else "fcmt", range.start_ea
        if sort == ida_range.RANGE_KIND_FUNC:
            self.note(kind, ea, lambda: read(kind, ea))

    def changing_ti(self, ea, new, names):
        self.note("type", ea, lambda: read("type", ea))

    def byte_patched(self, ea, old):
        self.note("byte", ea, lambda: old & 0xFF)

    def settle(self):
        """Compares what was with what is. Several changes at one place in one turn are one."""
        first, self.first, run = self.first, {}, None
        for (kind, at), (when, old) in sorted(first.items(), key=lambda it: it[0]):
            now = ida_bytes.get_byte(at) if kind == "byte" else read(kind, at)
            if now == old or kind == "name" and now.startswith(AUTO) and not old:
                continue
            row = {"t": int(when * 1000), "turn": self.turn, "person": self.person, "kind": kind, "at": at, "was": old, "now": now}
            if kind == "byte":
                if run and run["at"] + len(run["was"]) == at and len(run["was"]) < RUN:
                    run["was"].append(old)
                    run["now"].append(now)
                    continue
                row = run = {**row, "kind": "bytes", "was": bytearray([old]), "now": bytearray([now])}
            # The oldest one goes, and with it all that is known of its time.
            if len(self.past) == self.past.maxlen:
                self.since = self.past[0]["t"] / 1000 + 0.001
            self.past.append(row)

    def between(self, start, end, skip=0):
        self.settle()
        found = [it for it in self.past if start <= it["t"] <= end][skip:]
        return {"since": int(self.since * 1000), "lost": any(start <= when * 1000 <= end for when in self.lost), "more": max(0, len(found) - 5000), "changes": [told(it) for it in found[:5000]]}


def told(change):
    """A change as Luma gets it. A tool may have been given an address inside the function whose declaration it set, so its end goes too."""
    ea, func = change["at"], ida_funcs.get_func(change["at"])
    return {**change, **{key: change[key].hex() for key in ("was", "now") if isinstance(change[key], bytearray)}, "at": hex(ea), "func": bool(func), "end": hex(func.end_ea) if func and func.start_ea == ea else ""}


class Acts(ida_kernwin.UI_Hooks):
    """An action that the person started in IDA: a key, a menu, and the question that belongs to it."""

    def __init__(self, watch):
        super().__init__()
        self.watch = watch

    def preprocess_action(self, name):
        try:
            self.watch.step(person=True)
        except Exception:
            pass
        return 0

    def postprocess_action(self):
        try:
            self.watch.step()
        except Exception:
            pass


class Hand:
    def __init__(self):
        self.path = os.path.join(HOME, "ida-windows", str(os.getpid()))
        self.file, self.said, self.long, self.over = None, "", 0, False
        self.watch = Watch()
        self.acts = Acts(self.watch)
        self.hooked, self.at, self.next = False, None, 0

    def tick(self):
        """IDA's clock, which also goes on under an open question. So it only looks. An error must not end it."""
        try:
            self.beat()
        except Exception:
            pass
        return 250

    def beat(self):
        # While IDA analyses a new file everything changes. What comes after that is somebody's work.
        if not self.hooked and not busy():
            self.hooked = True
            self.watch.hook()
            self.acts.hook()
            self.watch.forget()
        # Another file in this window, or the same one moved: the addresses from before mean nothing any more.
        at = ida_loader.get_path(ida_loader.PATH_TYPE_IDB), ida_nalt.get_imagebase()
        moved = at != self.at
        if moved:
            self.at = at
            self.watch.forget()
        if not self.watch.person:
            self.watch.step()
        if moved or time.monotonic() >= self.next:
            self.next = time.monotonic() + 2
            self.say()

    def say(self):
        now = who()
        if not now["database"]:
            return
        line = json.dumps(now)
        if self.file is None:
            os.makedirs(os.path.dirname(self.path), exist_ok=True)
            # As long as it is open nobody can delete it. By that Luma knows that this IDA is there.
            self.file = open(self.path + ".hand", "wb", buffering=0)
        if line != self.said:
            text = line.encode()
            self.long = max(self.long, len(text))
            self.file.seek(0)
            self.file.write(text.ljust(self.long))
            self.said = line

    def wait(self):
        """Runs beside IDA and asks it for nothing but to call `take` when it rests and shows no question."""
        while not self.over:
            if os.path.exists(self.path + ".do"):
                ida_kernwin.execute_sync(self.take, ida_kernwin.MFF_WRITE)
            time.sleep(0.2)

    def take(self):
        try:
            with open(self.path + ".do", "rb") as file:
                text = file.read()
            # If that fails, Luma has taken it back, and nothing may happen.
            os.remove(self.path + ".do")
            ask = json.loads(text)
            told = json.dumps({"n": ask["n"], **answer(ask, self.watch)}).encode()
            with open(self.path + ".did.part", "wb") as file:
                file.write(told)
            os.replace(self.path + ".did.part", self.path + ".did")
        except Exception:
            pass
        return 1

    def end(self):
        self.over = True
        if self.hooked:
            self.watch.unhook()
            self.acts.unhook()
        if self.file:
            self.file.close()
        for left in (".hand", ".do", ".did.part", ".did"):
            try:
                os.remove(self.path + left)
            except OSError:
                pass


# IDA refuses a plugin whose class has the same name as one of another plugin, and its own have plain names.
class LumaHandPlugin(ida_idaapi.plugin_t):
    flags = ida_idaapi.PLUGIN_HIDE
    comment = "Writes into the database what you ticked in Luma"
    help = wanted_hotkey = ""
    wanted_name = "Luma's hand"

    def init(self):
        # Not in an IDA without a window: those belong to scripts and servers.
        if not ida_kernwin.is_idaq():
            return ida_idaapi.PLUGIN_SKIP
        self.hand = Hand()
        self.clock = ida_kernwin.register_timer(250, self.hand.tick)
        threading.Thread(target=self.hand.wait, daemon=True, name="luma_hand").start()
        return ida_idaapi.PLUGIN_KEEP

    def run(self, _):
        pass

    def term(self):
        if hasattr(self, "clock"):
            ida_kernwin.unregister_timer(self.clock)
            self.hand.end()


def PLUGIN_ENTRY():
    return LumaHandPlugin()
