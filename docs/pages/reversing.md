---
title: Read programs without their source
short: Reversing
about: Look into a program with IDA, Ghidra or Binary Ninja, and ask a model what its functions do.
words: ida ghidra binary ninja disassembler decompile reverse engineering pseudocode functions findings rename names x64dbg
more: disassembler, code, findings, ida-changes, put-into-ida, show-in-ida
---
Open **Reversing** on the left. It has four tabs.

| Tab | What it is for |
|---|---|
| Code | Read functions in Luma, as pseudocode or assembly, and ask about what is on screen |
| Disassembler | Start an agent on a program in the open folder |
| Findings | What models found out, as a guess until you or another model checks it |
| IDA changes | What agents renamed or commented in IDA, with **Take back…** |

## Read a program

1. Open **Code** and pick a program or an IDA database. It needs IDA Pro 9.0 or newer on your PC.
2. Search for a function, or press [[G]] and type an address.
3. Press [[X]] on a name to see who uses it, and [[Esc]] to go back.
4. Press **Ask** and write your question. The model gets the function you look at.

This only reads. Nothing in your database changes.

## Work with IDA side by side

Settings, Other programs, **IDA** installs a small plugin. Start IDA again once. Then:

- addresses in answers are links that open in your IDA window
- a right click in IDA has "Ask Luma about this function"
- `@ida` in a message stands for the place where your cursor is

To put names from Luma into IDA, install the second plugin there, **Put names into IDA**. You see each name before it is written.

> Make a copy of a database before agents change it. Luma can take back names, comments and patched bytes, but not everything.
