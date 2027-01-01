"""Tests what ida.py does without IDA: python src/code/ida_test.py"""

import unittest

import ida

KINDS = {"\x05": "k", "\x20": "k", "\x18": "v", ida.MEANS + ida.FUNCTION: "f"}


def mark(place):
    return f"\x01({place:016X}"


class Reads(unittest.TestCase):
    def test_a_line_with_marks(self):
        line = "  " + mark(3) + "\x01\x18v1\x02\x18\x01\t =\x02\t " + mark(7) + "\x016\x01\x01\x08run\x02\x08\x026" + mark(9) + "(\x01 12\x02 , \x01 nullptr\x02 );"
        self.assertEqual(
            ida.pieces(line, KINDS, lambda value: value * 16 if value == 7 else 0),
            [["  ", "", 0], ["v1", "v", 0], [" = ", "", 0], ["run", "f", 112], ["(", "", 0], ["12", "n", 0], [", ", "", 0], ["nullptr", "k", 0], [");", "", 0]],
        )

    def test_a_place_holds_for_one_word(self):
        self.assertEqual(ida.pieces(mark(1) + "* a b\x01\x18c\x02\x18", KINDS, lambda value: 5), [["* a b", "", 5], ["c", "v", 0]])

    def test_broken_marks(self):
        self.assertEqual(ida.pieces("\x01(zz", KINDS, lambda value: 1), [])
        self.assertEqual(ida.pieces("a\x02\x18b\x03\x01c", KINDS, lambda value: 1), [["ab\x01c", "", 0]])

    def test_folds(self):
        line = lambda text: [[text, "", 0]]
        lines = [line(t) for t in ["// one", "// two", "int f()", "{", "  int a;", "  int b;", "", "  return a;", "}"]]
        self.assertEqual(ida.folds(lines), (2, [4, 2]))
        self.assertEqual(ida.folds([line("int f()"), line("{"), [], line("}")]), (0, [2, 0]))
        self.assertEqual(ida.folds([line("mov")]), (0, [0, 0]))

    def test_uses_by_function(self):
        uses = [(1, True, (16, "a")), (2, False, (0, ".rdata")), (3, True, (32, "b")), (4, True, (32, "b"))]
        self.assertEqual([(g["name"], g["uses"]) for g in ida.grouped(uses)], [("b", [[3, True], [4, True]]), ("a", [[1, True]]), (".rdata", [[2, False]])])

    def test_a_base_that_does_not_fit(self):
        self.assertFalse(ida.fits(0, 0x140001000, True))
        self.assertTrue(ida.fits(0x140000000, 0x140001000, True))
        self.assertTrue(ida.fits(0, 0x1000, True))
        self.assertTrue(ida.fits(0, 0x8000000, False))

    def test_calls_that_point_elsewhere(self):
        back = b"\xe8" + (-0x105).to_bytes(4, "little", signed=True)
        self.assertTrue(ida.agree([(0x1000, b"\xe8\x10\0\0\0", 0x1015), (0x1100, back, 0x1000)]))
        self.assertFalse(ida.agree([(0x1000, b"\xe8\x10\0\0\0", 0x1005), (0x1100, back, 0xFF0)]))
        self.assertTrue(ida.agree([]))

    def test_what_a_model_is_told_has_an_end(self):
        self.assertEqual(ida.cut("one\ntwo", 7), "one\ntwo")
        self.assertEqual(ida.cut("one\ntwo\nthree", 9), "one\ntwo\n[... cut here: 6 more letters ...]")
        self.assertEqual(ida.listed("Uses", ["a"], 3), "\n\nUses:\n- a\n- and 2 more")
        self.assertEqual(ida.listed("Uses", [], 0), "")


if __name__ == "__main__":
    unittest.main()
