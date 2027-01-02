---
title: See and undo changes
about: After every answer you see which files changed, and you can put them back.
words: undo restore revert diff lines changed files history back recover try it tests run commands git
more: what-an-answer-changed, what-was-really-run
---
![Under an answer: one file changed, with Undo, and Try it](pictures/changed.png)

## Look at a change

Click "1 file changed" under the answer, then a file. Red lines were taken out, green ones were added. **Explain in plain words** has the model tell you what it did.

## Undo it

1. Press **Undo** under the answer.
2. Untick what should stay as it is now.
3. Press the button at the bottom.

**Undo that** brings the change back. Both work for 14 days, also after a restart.

## What Undo cannot bring back

- what a command did outside the folder, such as installed programs
- files that Git ignores, files over 20 MB, and files that are only in the cloud
- anything in folders with more than 20,000 files or 300 MB

Undo needs Git on your PC. If there is no copy to go back to, a line under the answer says so.

## Check that it works

The line below the changes says what was really run, such as "Ran 4 commands, 1 failed". No model writes that line. It turns amber if the answer claims to be tested, but nothing was run after the last change.

**Try it** runs a command that you choose once for the folder, such as `npm test`.
