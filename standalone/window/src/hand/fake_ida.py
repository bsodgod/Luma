"""A made-up IDA. It keeps names, comments, declarations, bytes and the marks of names as IDA's documentation tells it, and runs
what is sent with MFF_WRITE only when it rests and shows no question, as its documentation says too. It proves nothing about the real one."""
import os
import queue
import re
import sys
import tempfile
import threading
import types

BASE = 0x140000000
NONE = 2 ** 64 - 1
# What IDA has them as: SN_AUTO and SN_NON_AUTO.
AUTO, OWN = 4, 8
# Names that begin so are IDA's own.
MADE = ("sub_", "loc_", "off_", "unk_", "byte_", "dword_", "qword_")


class Ida:
    def __init__(self):
        self.tmp = tempfile.mkdtemp(prefix="luma-hand-")
        self.path = os.path.join(self.tmp, "demo.exe.i64")
        open(self.path, "w").close()
        self.program, self.sum, self.base, self.size = "demo.exe", b"\xab" * 32, BASE, 0x10000
        self.main = threading.get_ident()
        self.auto_on, self.auto_left, self.dialog = True, False, False
        # Names by address, each with whether IDA made it itself. Comments by address and whether they are repeatable.
        self.names, self.cmts, self.fcmts, self.types = {}, {}, {}, {}
        # The types that this database knows.
        self.local = {"CReader"}
        self.org = bytes([0x90]) * self.size
        self.bytes = bytearray(self.org)
        # Who hears of changes, and who of the person's own actions.
        self.hooks, self.acts = [], []
        self.funcs = {BASE + 0x1000, BASE + 0x2000, BASE + 0x3000}
        self.jobs, self.clocks = queue.Queue(), []
        # What the names and comments were at each point that IDA's own Undo goes back to.
        self.undo = []

    def here(self):
        assert threading.get_ident() == self.main, "IDA was called from another thread"

    def tell(self, what, *args):
        """The hooks hear of a change that a person, a tool or a script makes, as IDA's do."""
        self.here()
        for hook in self.hooks:
            getattr(hook, what)(*args)

    def person(self, act, *args):
        """An action of the person's, such as N in the listing."""
        for hook in self.acts:
            assert hook.preprocess_action("MakeName") == 0
        act(*args)
        for hook in self.acts:
            hook.postprocess_action()

    def shown(self, ea):
        return self.names[ea][0] if ea in self.names else f"sub_{ea:X}" if ea in self.funcs else ""

    def where(self, _, name):
        return next((ea for ea, (own, _) in self.names.items() if own == name), NONE)

    def set_name(self, ea, name, flags=0):
        self.here()
        old = self.shown(ea)
        sound = name.replace("_", "").replace(":", "").isalnum() and not name.startswith("sub_") and self.where(0, name) in (NONE, ea)
        if name and not sound:
            return False
        before = self.names.pop(ea, ("", False))[1]
        if name:
            self.names[ea] = name, False if flags & OWN else True if flags & AUTO else before
        self.tell("renamed", ea, name, False, old)
        return True

    def set_cmt(self, ea, text, again):
        self.tell("changing_cmt", ea, again, text)
        self.cmts[ea, bool(again)] = text
        return True

    def set_func_cmt(self, func, text, again):
        self.tell("changing_range_cmt", 1, func, text, again)
        self.fcmts[func.start_ea, bool(again)] = text
        return True

    def set_type(self, ea, text):
        self.tell("changing_ti", ea, None, None)
        self.types[ea] = text
        return True

    def del_type(self, ea):
        self.tell("changing_ti", ea, None, None)
        self.types.pop(ea, None)

    def patch(self, ea, value):
        old, self.bytes[ea - self.base] = self.bytes[ea - self.base], value
        self.tell("byte_patched", ea, old)
        return True

    def get_type(self, tif, ea):
        tif.text = self.types.get(ea, "")
        return ea in self.types

    def parse_decl(self, tif, til, text, how):
        """Knows a type by its name only, as IDA does. Gives back None if one of them is gone, or if the function has no name."""
        text, named = re.subn(r" \w+\(", "(", text, count=1)
        words = set(re.findall(r"[A-Za-z_]\w*", text)) - {"int", "char", "void", "const", "__fastcall", "__int64"}
        if words - self.local or not named or not text.endswith(";"):
            return None
        tif.text = text[:-1]
        return ""

    def create_undo_point(self, *_):
        self.here()
        self.undo.append((dict(self.names), dict(self.cmts), dict(self.fcmts)))
        return True

    def func(self, ea):
        start = next((start for start in range(ea, ea - 0x100, -1) if start in self.funcs), None)
        return None if start is None else types.SimpleNamespace(start_ea=start, end_ea=start + 0x100)

    def execute_sync(self, call, how):
        done = threading.Event()
        self.jobs.put((call, done))
        done.wait()
        return 1

    def rest(self):
        """IDA gets to where it waits for the person. True if something had waited for that."""
        if self.dialog:
            return False
        try:
            call, done = self.jobs.get(timeout=0.5)
        except queue.Empty:
            return False
        call()
        done.set()
        return True

    def modules(self):
        """Puts itself where Python looks for IDA's own."""
        auto = lambda ea: self.names.get(ea, ("", None))[1]
        hooks = lambda all: type("Hooks", (), {"hook": lambda hook: all.append(hook) or True, "unhook": lambda hook: all.remove(hook) or True})
        at = lambda ea: ea - self.base
        all = {
            "ida_auto": dict(auto_is_ok=lambda: not self.auto_left, is_auto_enabled=lambda: self.auto_on),
            # An address stands for the flags that IDA keeps for it.
            "ida_bytes": dict(get_flags=lambda ea: ea, has_user_name=lambda ea: auto(ea) is False, has_auto_name=lambda ea: auto(ea) is True, is_mapped=lambda ea: self.base <= ea < self.base + self.size,
                              get_cmt=lambda ea, again: self.cmts.get((ea, bool(again))), set_cmt=self.set_cmt, get_byte=lambda ea: self.bytes[at(ea)], get_bytes=lambda ea, many: bytes(self.bytes[at(ea):at(ea) + many]),
                              get_original_byte=lambda ea: self.org[at(ea)], patch_byte=self.patch, revert_byte=lambda ea: self.patch(ea, self.org[at(ea)])),
            "ida_funcs": dict(get_func=self.func, get_func_cmt=lambda func, again: self.fcmts.get((func.start_ea, bool(again))), set_func_cmt=self.set_func_cmt),
            "ida_ida": dict(inf_get_min_ea=lambda: self.base, inf_get_max_ea=lambda: self.base + self.size),
            "ida_idaapi": dict(BADADDR=NONE, PLUGIN_HIDE=16, PLUGIN_KEEP=2, PLUGIN_SKIP=0, plugin_t=object),
            "ida_idp": dict(IDB_Hooks=hooks(self.hooks)),
            "ida_kernwin": dict(is_idaq=lambda: True, register_timer=lambda ms, call: self.clocks.append(call) or call, unregister_timer=self.clocks.remove, refresh_idaview_anyway=lambda: None,
                                execute_sync=self.execute_sync, MFF_WRITE=2, UI_Hooks=hooks(self.acts)),
            "ida_loader": dict(PATH_TYPE_IDB=0, get_path=lambda _: self.path),
            "ida_name": dict(get_name=self.shown, get_name_ea=self.where, set_name=self.set_name, SN_CHECK=0, SN_NOWARN=0x100, SN_AUTO=AUTO, SN_NON_AUTO=OWN,
                             is_uname=lambda name: bool(name) and not name.startswith(MADE)),
            "ida_nalt": dict(get_root_filename=lambda: self.program, get_imagebase=lambda: self.base, retrieve_input_file_sha256=lambda: self.sum, get_tinfo=self.get_type, del_tinfo=self.del_type),
            "ida_range": dict(RANGE_KIND_FUNC=1),
            "ida_typeinf": dict(print_tinfo=lambda a, b, c, how, tif, name, d: tif.text.replace("(", f" {name}(", 1), PRTYPE_1LINE=0, PT_SIL=1, TINFO_DEFINITE=1, tinfo_t=lambda: types.SimpleNamespace(text="", is_func=lambda: True), get_idati=lambda: None,
                                parse_decl=self.parse_decl, apply_tinfo=lambda ea, tif, how: self.set_type(ea, tif.text)),
            "ida_undo": dict(create_undo_point=self.create_undo_point),
        }
        for name, has in all.items():
            sys.modules[name] = types.ModuleType(name)
            sys.modules[name].__dict__.update(has)
        return self
