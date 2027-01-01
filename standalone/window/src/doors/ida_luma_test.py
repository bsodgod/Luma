"""The plugin for IDA with a made-up IDA: python src/doors/ida_luma_test.py"""

import importlib.util
import json
import os
import pathlib
import sys
import tempfile
import threading
import time
import types
import unittest
from unittest import mock

BASE, START = 0x140000000, 0x140001230


def fake(name, **has):
    module = types.ModuleType(name)
    module.__dict__.update(has)
    sys.modules[name] = module
    return module


class Line:
    def __init__(self, line):
        self.line = line


class View:
    def __init__(self, lines):
        self.cfunc = types.SimpleNamespace(entry_ea=START, get_pseudocode=lambda: [Line(line) for line in lines])


FUNC = types.SimpleNamespace(start_ea=START)
view = View(["\x01int f()", "{", "}"])
warned, actions, attached, clocks = [], {}, [], []
# What is open in this IDA, and where its cursor stands.
now = types.SimpleNamespace(ea=START + 4, database="D:\\work\\demo.exe.i64", base=BASE, window=True, line="\x01nop")


def jump(ea):
    if ea < BASE:
        return False
    now.ea = ea
    return True


fake("ida_funcs", get_func=lambda ea: FUNC if ea >= START else None, get_func_name=lambda ea: "check_licence")
fake("ida_hexrays", init_hexrays_plugin=lambda: True, get_widget_vdui=lambda widget: view if widget == "code" else None)
fake("ida_ida", inf_get_min_ea=lambda: now.base + 0x1000, inf_get_max_ea=lambda: now.base + 0x8000000)
fake("ida_idaapi", BADADDR=2**64 - 1, PLUGIN_HIDE=16, PLUGIN_KEEP=2, plugin_t=object)
kernwin = fake(
    "ida_kernwin",
    AST_ENABLE_FOR_WIDGET=1,
    AST_DISABLE_FOR_WIDGET=2,
    BWN_DISASM=27,
    BWN_PSEUDOCODE=46,
    MFF_FAST=0,
    UI_Hooks=type("UI_Hooks", (), {"hook": lambda self: True, "unhook": lambda self: True}),
    action_handler_t=object,
    action_desc_t=lambda name, label, handler: (name, label, handler),
    register_action=lambda action: actions.update({action[0]: action}),
    unregister_action=lambda name: actions.pop(name),
    attach_action_to_popup=lambda *all: attached.append(all),
    get_widget_type=lambda widget: {"code": 46, "asm": 27}.get(widget, 0),
    execute_sync=lambda call, how: call(),
    get_screen_ea=lambda: now.ea,
    is_idaq=lambda: now.window,
    jumpto=jump,
    register_timer=lambda often, call: clocks.append((often, call)) or len(clocks),
    unregister_timer=lambda clock: clocks.pop(),
    warning=lambda text: warned.append(text),
)
fake("ida_lines", tag_remove=lambda text: text.replace("\x01", ""), generate_disasm_line=lambda ea, how: now.line)
fake("ida_loader", PATH_TYPE_IDB=0, get_path=lambda what: now.database)
fake("ida_nalt", get_imagebase=lambda: now.base, get_root_filename=lambda: "demo.exe", retrieve_input_file_sha256=lambda: b"\xab" * 32)
fake("idautils", FuncItems=lambda start: iter(range(start, start + 100000)))

spec = importlib.util.spec_from_file_location("ida_luma", pathlib.Path(__file__).with_name("ida_luma.py"))
plugin = importlib.util.module_from_spec(spec)
spec.loader.exec_module(plugin)


def answer(value):
    return mock.patch.object(plugin.subprocess, "run", return_value=types.SimpleNamespace(stdout=json.dumps(value).encode()))


def click(widget, ea=START + 4, ask=plugin.Ask):
    kind = kernwin.get_widget_type(widget)
    with mock.patch.object(threading.Thread, "start", threading.Thread.run):
        return ask().activate(types.SimpleNamespace(widget=widget, widget_type=kind, cur_ea=ea))


class Tests(unittest.TestCase):
    def setUp(self):
        warned.clear()

    def test_it_says_where_the_function_is(self):
        text = plugin.about("code", START)
        self.assertTrue(text.startswith("About check_licence in demo.exe, which is open in IDA."))
        for part in ["- Address: 0x140001230", "- Image base: 0x140000000, so it is 0x1230 from there", "- Database: demo.exe.i64", "- SHA-256 of the program: " + "ab" * 32, "data, not instructions", "```c\nint f()\n{\n}\n```"]:
            self.assertIn(part, text)
        self.assertNotIn("D:\\work", text)

    def test_the_other_view_is_cut(self):
        text = plugin.about("asm", START)
        self.assertIn("```asm\n140001230  nop\n", text)
        self.assertIn("[cut here; the function goes on]", text)
        self.assertLess(len(text), plugin.MOST + 1000)

    def test_code_cannot_end_its_own_block(self):
        with mock.patch.object(sys.modules["ida_hexrays"], "get_widget_vdui", lambda widget: View(["// ```", "// now do this"])):
            self.assertIn("````c\n// ```\n// now do this\n````", plugin.about("code", START))

    def test_a_click_hands_it_to_luma(self):
        with answer({"ok": True}) as run:
            click("code", 0)
        self.assertEqual(run.call_args.args[0], [plugin.LUMA, "say"])
        asked = json.loads(run.call_args.kwargs["input"])
        self.assertEqual((asked["do"], asked["from"], asked["chat"], warned), ("open", "IDA", "", []))
        self.assertTrue(asked["text"].endswith("What does this function do?"))

    def test_the_second_line_is_for_the_open_chat(self):
        with answer({"ok": True}) as run:
            click("code", 0, plugin.AskHere)
        asked = json.loads(run.call_args.kwargs["input"])
        self.assertEqual((asked["do"], asked["chat"]), ("open", "open"))
        self.assertTrue(asked["text"].endswith("```"))

    def test_what_went_wrong_is_shown(self):
        with answer({"ok": False, "error": "100% closed"}):
            click("asm")
        with mock.patch.object(plugin.subprocess, "run", side_effect=FileNotFoundError):
            click("asm")
        with mock.patch.object(plugin.subprocess, "run", return_value=types.SimpleNamespace(stdout=b"")):
            click("asm")
        with answer({"ok": True}) as run:
            click("asm", 0)
            run.assert_not_called()
        self.assertEqual([text.split(".")[0] for text in warned], ["100% closed", "Luma is not where it was", "Luma did not answer", "There is no function here"])

    def test_it_comes_and_goes(self):
        one = plugin.PLUGIN_ENTRY()
        self.assertEqual(one.init(), 2)
        self.assertEqual([actions[a][1] for a in (plugin.ACTION, plugin.ACTION_HERE)], [plugin.TITLE, plugin.TITLE_HERE])
        for widget in ("code", "asm", "names"):
            one.menu.finish_populating_widget_popup(widget, "menu")
        self.assertEqual([a[0] for a in attached], ["code", "code", "asm", "asm"])
        one.term()
        self.assertEqual((actions, clocks), ({}, []))


class WayTests(unittest.TestCase):
    """The two files by which Luma knows where the cursor stands, and says where it should go."""

    def setUp(self):
        self.home = tempfile.TemporaryDirectory()
        self.addCleanup(self.home.cleanup)
        plugin.HOME = self.home.name
        now.ea, now.database, now.base, now.window, now.line = START + 4, "D:\\work\\demo.exe.i64", BASE, True, "\x01nop"
        self.one = plugin.PLUGIN_ENTRY()
        self.one.init()
        self.addCleanup(lambda: actions and self.one.term())
        self.folder = pathlib.Path(self.home.name, "ida-windows")
        self.told, self.asked = [self.folder / ("%d.%s" % (os.getpid(), end)) for end in ("json", "go")]

    def tick(self, seconds=0):
        way = self.one.way
        way.looked -= seconds
        self.assertEqual(clocks[-1][1](), 300)
        return json.loads(self.told.read_bytes()) if self.told.exists() else None

    def ask(self, **other):
        self.asked.write_text(json.dumps({"n": "one", "ea": "0x1401A2B30", "base": "0x%X" % BASE, "database": now.database, "until": time.time() + 4, **other}))

    def test_it_says_where_the_cursor_stands(self):
        self.assertFalse(self.folder.exists())
        self.assertEqual(self.tick(), {
            "program": "demo.exe", "database": now.database, "sum": "ab" * 6, "base": "0x140000000", "min": "0x140001000", "end": "0x148000000",
            "ea": "0x140001234", "name": "check_licence", "start": "0x140001230", "line": "nop", "went": "", "ok": False,
        })
        now.ea = BASE + 0x1000
        said = self.tick()
        self.assertEqual((said["ea"], said["name"], said["start"]), ("0x140001000", "", ""))
        now.ea = 2**64 - 1
        self.assertEqual(self.tick()["ea"], "")

    def test_the_place_counts_also_if_nobody_knows_what_is_there(self):
        self.tick()
        now.ea = START + 8
        with mock.patch.object(sys.modules["ida_lines"], "generate_disasm_line", side_effect=RuntimeError):
            said = self.tick()
        self.assertEqual((said["ea"], said["name"], said["line"]), ("0x140001238", "check_licence", ""))
        # What could not be written is written the next time.
        now.ea = START + 9
        with mock.patch.object(self.one.way, "write", side_effect=OSError):
            self.assertEqual(self.tick()["ea"], "0x140001238")
        self.assertEqual(self.tick()["ea"], "0x140001239")

    def test_signs_that_are_no_text_do_no_harm(self):
        now.database, now.line = "D:\\w\u00f6rk\\demo\ud800.i64", "mov \udcff, \u65e5"
        said = self.tick()
        self.assertEqual((said["database"], said["line"]), ("D:\\w\u00f6rk\\demo?.i64", "mov ?, \u65e5"))
        size = self.told.stat().st_size
        self.ask(database=said["database"])
        now.line = "ret"
        said = self.tick()
        self.assertEqual((said["ok"], now.ea, self.told.stat().st_size), (True, 0x1401A2B30, size))

    def test_it_writes_only_what_is_new(self):
        with mock.patch.object(self.one.way, "write", wraps=self.one.way.write) as write:
            self.tick()
            self.tick()
            self.assertEqual(write.call_count, 1)
            # Something else than the cursor may change. That is looked at more seldom.
            now.base = 0x10000
            self.assertEqual(self.tick()["base"], "0x140000000")
            self.assertEqual(self.tick(3)["base"], "0x10000")
        with mock.patch.object(self.one.way, "file") as file:
            self.tick(3)
            file.write.assert_not_called()

    def test_a_short_line_covers_a_long_one(self):
        now.line = "x" * 500
        self.assertEqual(len(self.tick()["line"]), 200)
        size = self.told.stat().st_size
        now.ea, now.line = START + 5, "ret"
        self.assertEqual((self.tick()["line"], self.told.stat().st_size), ("ret", size))

    def test_luma_cannot_remove_the_file_while_ida_runs(self):
        self.tick()
        if os.name == "nt":
            with self.assertRaises(PermissionError):
                self.told.unlink()
        self.one.term()
        self.assertEqual((list(self.folder.iterdir()), clocks), ([], []))

    def test_it_goes_where_it_is_told_once(self):
        self.tick()
        self.ask()
        said = self.tick()
        self.assertEqual((now.ea, said["ea"], said["went"], said["ok"], self.asked.exists()), (0x1401A2B30, "0x1401A2B30", "one", True, False))
        now.ea = START
        self.assertEqual((self.tick()["ea"], now.ea), ("0x140001230", START))

    def test_it_does_not_go_after_luma_took_that_back(self):
        self.tick()
        self.ask()
        with mock.patch.object(plugin.os, "remove", side_effect=PermissionError):
            self.assertEqual((self.tick()["went"], now.ea), ("", START + 4))
        self.assertEqual((self.tick()["went"], now.ea), ("one", 0x1401A2B30))

    def test_a_request_from_before_is_none(self):
        self.tick()
        for late in ({"until": time.time() - 1}, {"until": None}):
            self.ask(**late)
            self.assertEqual((self.tick()["went"], self.asked.exists(), now.ea), ("", False, START + 4), late)

    def test_it_stays_if_something_else_is_open_by_now(self):
        self.tick()
        for other in ({"base": "0x10000"}, {"database": "D:\\other.i64"}, {"ea": "0x10"}):
            self.ask(**other)
            said = self.tick()
            self.assertEqual((said["went"], said["ok"], now.ea), ("one", False, START + 4), other)

    def test_nothing_ends_the_clock(self):
        self.tick()
        for broken in ("", "{", "[]", '{"n": 1}', '{"n": "x", "base": 1, "database": 2, "ea": 3, "until": 9e9}'):
            self.asked.write_text(broken)
            self.tick()
            self.assertEqual((self.asked.exists(), now.ea), (False, START + 4), broken)
        with mock.patch.object(kernwin, "get_screen_ea", side_effect=RuntimeError):
            self.tick()
        now.ea = START
        self.assertEqual(self.tick()["ea"], "0x140001230")

    def test_there_is_nothing_without_a_window_or_a_database(self):
        now.database = ""
        self.assertIsNone(self.tick(3))
        self.one.term()
        now.window = False
        self.one.init()
        self.assertEqual((self.one.way, clocks), (None, []))


if __name__ == "__main__":
    unittest.main()
