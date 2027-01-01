"""python ida_hand_test.py : the plugin that writes into IDA, with a made-up IDA. What the real one does is not tried here."""
import collections
import importlib.util
import json
import os
import shutil
import sys
import time
import unittest

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from fake_ida import BASE, Ida

# Three functions, and data.
A, B, C, D = BASE + 0x1000, BASE + 0x2000, BASE + 0x3000, BASE + 0x5000


def loaded(path=os.path.join(HERE, "ida_hand.py")):
    spec = importlib.util.spec_from_file_location("ida_hand", path)
    plugin = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(plugin)
    return plugin


class Tests(unittest.TestCase):
    def setUp(self):
        self.ida = Ida().modules()
        hand = loaded()
        hand.HOME = self.ida.tmp
        self.plugin = hand.PLUGIN_ENTRY()
        self.assertEqual(self.plugin.init(), 2)
        self.at, self.db = self.plugin.hand.path, self.ida.path
        self.ida.clocks[0]()

    def tearDown(self):
        self.plugin.term()
        self.assertEqual((os.listdir(os.path.dirname(self.at)), self.ida.hooks, self.ida.acts), ([], [], []))
        shutil.rmtree(self.ida.tmp)

    def ask(self, do, places=(), left=5, **more):
        with open(self.at + ".part", "w") as file:
            json.dump({"n": "1", "do": do, "sum": "ab" * 6, "base": hex(BASE), "database": self.db, "until": time.time() * 1000 + left * 1000, "places": list(places), **more}, file)
        os.replace(self.at + ".part", self.at + ".do")

    def told(self, *args, **more):
        self.ask(*args, **more)
        self.assertTrue(self.ida.rest())
        with open(self.at + ".did") as file:
            told = json.load(file)
        os.remove(self.at + ".did")
        return told

    def said(self, *args, **more):
        told = self.told(*args, **more)
        return told.get("places", told.get("why"))

    def put(self, kind, ea, was, new, **more):
        return self.said("put", [{"kind": kind, "ea": hex(ea), "was": was, "new": new}], **more)

    def test_each_outcome(self):
        self.ida.set_name(B, "Mine")
        all = [("name", A, "", "Good"), ("name", B, "", "Z"), ("name", C, "", "Good"), ("rfcmt", A, "", "does\nit"), ("cmt", A + 16, "", "c"), ("name", A, "", "Good"), ("name", C, "", "a b"), ("what", C, "", "x")]
        got = self.said("put", [{"kind": kind, "ea": hex(ea), "was": was, "new": new} for kind, ea, was, new in all], first=True)
        self.assertEqual([one[0] for one in got], ["done", "other", "no", "done", "done", "same", "no", "no"])
        self.assertEqual([self.put("name", A, "Good", ""), self.put("rfcmt", A, "does\nit", "")], [[["done", ""]], [["done", ""]]])
        self.assertEqual(self.ida.shown(A), "sub_140001000")

    def test_a_comment_goes_where_the_person_saw_it(self):
        self.put("rfcmt", A, "", "of the function")
        self.put("fcmt", B, "", "the other one")
        self.put("cmt", A + 16, "", "of the line")
        self.put("rcmt", A + 32, "", "of the line too")
        self.assertEqual((self.ida.fcmts, self.ida.cmts), ({(A, True): "of the function", (B, False): "the other one"}, {(A + 16, False): "of the line", (A + 32, True): "of the line too"}))

    def test_idas_own_undo_goes_back_to_before_the_first_part(self):
        self.put("name", A, "", "One", first=True)
        self.put("name", B, "", "Two")
        self.assertEqual(self.ida.undo, [({}, {}, {})])

    def test_a_text_that_ida_changes_is_told(self):
        set_cmt = self.ida.set_cmt
        sys.modules["ida_bytes"].set_cmt = lambda ea, text, again: set_cmt(ea, text.strip(), again)
        self.assertEqual(self.put("cmt", A + 16, "", "c "), [["changed", "c"]])

    def test_a_name_of_idas_own_making_keeps_its_mark_only_when_it_comes_back(self):
        self.ida.names[C + 0x500] = "aHello", True
        self.assertEqual(self.put("name", C + 0x500, "auto aHello", "Greeting"), [["done", "Greeting"]])
        self.assertEqual(self.ida.names[C + 0x500], ("Greeting", False))
        self.assertEqual(self.put("name", C + 0x500, "Greeting", "auto aHello"), [["done", "auto aHello"]])
        self.assertEqual(self.ida.names[C + 0x500], ("aHello", True))

    def test_nothing_is_done_while_a_question_is_open_and_luma_can_take_it_back(self):
        self.ida.dialog = True
        self.ask("put", [{"kind": "name", "ea": hex(A), "was": "", "new": "Q"}])
        time.sleep(0.5)
        self.assertFalse(self.ida.rest())
        self.ida.clocks[0]()
        self.assertEqual(self.ida.names, {})
        os.remove(self.at + ".do")
        self.ida.dialog = False
        self.assertTrue(self.ida.rest())
        self.assertEqual((self.ida.names, os.path.exists(self.at + ".did")), ({}, False))

    def test_an_old_request_is_not_done(self):
        self.assertEqual(self.put("name", A, "", "Q", left=-1), "late")
        self.assertEqual(self.ida.names, {})

    def test_never_another_database(self):
        for name, value in [("path", self.ida.path + "x"), ("sum", b"\xcd" * 32), ("sum", None), ("base", BASE + 0x10000)]:
            was = getattr(self.ida, name)
            setattr(self.ida, name, value)
            self.assertEqual(self.put("name", A, "", "Q"), "other")
            setattr(self.ida, name, was)
        self.assertEqual(self.ida.names, {})

    def test_busy_only_while_it_analyses(self):
        self.ida.auto_left = True
        self.assertEqual(self.put("name", A, "", "Q"), "busy")
        self.ida.auto_on = False
        self.assertEqual(self.put("name", A, "", "Q"), [["done", "Q"]])

    def test_look_and_read(self):
        self.ida.set_name(B, "Mine")
        got = self.said("look", [{"ea": hex(A), "name": "Mine"}, {"ea": hex(B)}, {"ea": hex(A + 16)}, {"ea": "0x1"}, {"ea": "zz"}])
        told = [(one["ea"], one.get("func"), one.get("name"), one.get("taken")) for one in got]
        self.assertEqual(told, [(hex(A), "start", "", hex(B)), (hex(B), "start", "Mine", ""), (hex(A + 16), "sub_140001000", "", ""), ("", None, None, None), ("", None, None, None)])
        self.assertEqual(self.said("read", [{"kind": "name", "ea": hex(B)}, {"kind": "no", "ea": hex(B)}, {"kind": "name", "ea": "0x1"}]), ["Mine", None, None])
        self.assertEqual(self.said("read", [{"kind": "func", "ea": hex(ea)} for ea in (A, A + 16, D)]), ["start", "inside", ""])

    def test_look_says_which_comment_is_there_and_what_the_eye_sees(self):
        self.ida.names[C + 0x500] = "aHello", True
        self.ida.fcmts.update({(B, False): "plain", (C, True): "shown", (C, False): "hidden"})
        self.ida.cmts.update({(A + 16, True): "again"})
        got = self.said("look", [{"ea": hex(ea)} for ea in (A, B, C, A + 16, A + 32, C + 0x500)])
        self.assertEqual([(one["how"], one["cmt"], one["shown"]) for one in got], [("rfcmt", "", "sub_140001000"), ("fcmt", "plain", "sub_140002000"), ("rfcmt", "shown", "sub_140003000"), ("rcmt", "again", ""), ("cmt", "", ""), ("cmt", "", "aHello")])
        self.assertEqual(got[-1]["name"], "auto aHello")

    def test_a_broken_request_is_gone_and_the_next_one_works(self):
        with open(self.at + ".do", "w") as file:
            file.write("{")
        self.assertTrue(self.ida.rest())
        self.assertEqual((os.path.exists(self.at + ".do"), os.path.exists(self.at + ".did")), (False, False))
        self.assertEqual(self.put("name", A, "", "Q"), [["done", "Q"]])

    def test_the_state_is_one_line_and_held(self):
        with self.assertRaises(PermissionError):
            os.remove(self.at + ".hand")
        self.ida.path = self.ida.path[:-8]
        self.ida.clocks[0]()
        with open(self.at + ".hand") as file:
            self.assertEqual(json.loads(file.read())["database"], self.ida.path)

    def got(self):
        return [(it["kind"], int(it["at"], 16), it["was"], it["now"], it["person"]) for it in self.plugin.hand.watch.between(0, 9e15)["changes"]]

    def test_each_kind_has_old_and_new(self):
        self.ida.names[B], self.ida.types[A] = ("Mine", False), "int(int)"
        for ea, name in ((A, "One"), (A, "Two"), (B, "Other")):
            self.ida.set_name(ea, name)
        self.ida.set_cmt(A + 16, "c", False)
        self.ida.set_func_cmt(self.ida.func(A), "f", True)
        self.ida.set_type(A, "int(char)")
        for at in (0, 1, 5):
            self.ida.patch(D + at, 0xCC)
        self.assertEqual(self.got(), [("bytes", D, "9090", "cccc", False), ("bytes", D + 5, "90", "cc", False), ("cmt", A + 16, "", "c", False), ("name", A, "", "Two", False),
                                      ("name", B, "Mine", "Other", False), ("rfcmt", A, "", "f", False), ("type", A, "int f(int)", "int f(char)", False)])

    def test_the_past_is_told_for_a_time_only(self):
        start = time.time() * 1000
        self.ida.set_name(A, "One")
        self.ida.set_cmt(A + 16, "c", False)
        told = self.told("past", **{"from": start - 5, "to": start + 5000})
        self.assertEqual([told["lost"], told["more"], told["since"] <= start], [False, 0, True])
        self.assertEqual([(it["at"], it["func"], it["end"]) for it in told["changes"]], [(hex(A + 16), True, ""), (hex(A), True, hex(A + 0x100))])
        self.assertEqual(self.told("past", **{"from": start - 5000, "to": start - 1000})["changes"], [])

    def test_the_past_comes_in_parts_and_its_oldest_time_is_forgotten(self):
        watch = self.plugin.hand.watch
        for at in range(5002):
            watch.note("cmt", D + at, lambda: "x")
        whole = watch.between(0, 9e15)
        self.assertEqual((len(whole["changes"]), whole["more"]), (5000, 2))
        self.assertEqual([it["at"] for it in watch.between(0, 9e15, 5000)["changes"]], [hex(D + 5000), hex(D + 5001)])
        watch.past = collections.deque(watch.past, maxlen=5002)
        since = watch.since
        self.ida.set_name(A, "One")
        self.assertTrue(watch.between(0, 9e15)["since"] > since * 1000)

    def test_back_to_what_it_was_is_none(self):
        self.ida.set_name(A, "One")
        self.ida.set_name(A, "")
        self.assertEqual(self.got(), [])

    def test_a_given_name_may_end_in_its_address(self):
        self.ida.names[A] = "Reader_Update_140001000", False
        self.ida.set_name(A, "Nonsense")
        self.assertEqual(self.got(), [("name", A, "Reader_Update_140001000", "Nonsense", False)])

    def test_the_persons_own_action_is_told_apart_even_at_once_after_a_script(self):
        self.ida.set_name(A, "ByScript")
        self.ida.person(self.ida.set_name, B, "ByPerson")
        self.ida.set_name(C, "ByScript2")
        self.assertEqual([(at, person) for _, at, _, _, person in self.got()], [(A, False), (B, True), (C, False)])
        self.assertEqual(len({it["turn"] for it in self.plugin.hand.watch.between(0, 9e15)["changes"]}), 3)

    def test_the_same_place_by_both(self):
        self.ida.set_name(A, "ByScript")
        self.ida.person(self.ida.set_name, A, "ByPerson")
        self.assertEqual([it[2:] for it in self.got()], [("", "ByScript", False), ("ByScript", "ByPerson", True)])

    def test_lumas_own_writing_and_idas_own_names_are_not_noted(self):
        self.put("name", A, "", "FromLuma")
        self.ida.set_name(D, "aHello", 4)
        self.assertEqual((self.ida.shown(A), self.got()), ("FromLuma", []))

    def test_too_many_are_said(self):
        for at in range(20_001):
            self.plugin.hand.watch.note("cmt", D + at, lambda: "x")
        self.assertTrue(self.plugin.hand.watch.between(0, 9e15)["lost"])

    def test_an_error_in_a_hook_does_not_reach_ida(self):
        sys.modules["ida_bytes"].get_cmt = None
        self.ida.set_cmt(A, "c", False)
        self.assertEqual((self.ida.cmts, self.got()), ({(A, False): "c"}, []))

    def test_types_and_bytes_go_back(self):
        self.ida.types[A] = "int __fastcall(CReader *)"
        self.ida.set_type(A, "void __fastcall(int)")
        for at in (D, D + 1):
            self.ida.patch(at, 0xCC)
        self.assertEqual([(kind, was, now) for kind, _, was, now, _ in self.got()], [("bytes", "9090", "cccc"), ("type", "int __fastcall f(CReader *)", "void __fastcall f(int)")])
        self.assertEqual(self.said("read", [{"kind": "bytes", "ea": hex(D), "was": "cccccc"}, {"kind": "type", "ea": hex(A)}]), ["cccc90", "void __fastcall f(int)"])
        # A new name does not make it another type.
        self.ida.set_name(A, "Renamed")
        self.assertEqual(self.put("type", A, "void __fastcall f(int)", "int __fastcall f(CReader *)"), [["done", "int __fastcall f(CReader *)"]])
        self.assertEqual(self.put("bytes", D, "cccc", "9090"), [["done", "9090"]])
        self.assertEqual((len(self.got()), bytes(self.ida.bytes) == self.ida.org), (3, True))

    def test_a_type_that_needs_one_that_is_gone_is_left_alone(self):
        self.ida.types[A] = "void __fastcall(int)"
        self.ida.local.clear()
        self.assertEqual(self.put("type", A, "void __fastcall f(int)", "int __fastcall f(CReader *)"), [["no", "type"]])
        self.assertEqual(self.put("type", A + 16, "", "int __fastcall f(int)"), [["no", "function"]])
        self.assertEqual(self.ida.types, {A: "void __fastcall(int)"})
        self.assertEqual(self.put("type", A, "void __fastcall f(int)", ""), [["done", ""]])

    def test_the_first_analysis_is_nobodys_work(self):
        self.plugin.term()
        self.ida.auto_left = True
        self.plugin.init()
        self.ida.clocks[0]()
        self.ida.set_name(A, "One")
        self.ida.auto_left = False
        self.ida.clocks[0]()
        self.ida.set_name(B, "Two")
        self.assertEqual([it[3] for it in self.got()], ["Two"])

    def test_what_was_before_the_base_moved_is_forgotten(self):
        self.ida.set_name(A, "One")
        self.ida.clocks[0]()
        self.assertEqual(len(self.got()), 1)
        self.ida.base += 0x10000
        self.ida.clocks[0]()
        self.assertEqual(self.got(), [])


if __name__ == "__main__":
    unittest.main()
