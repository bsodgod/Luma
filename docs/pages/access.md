---
title: Choose what a model may do
short: What a model may do
about: Each chat is set to Read only, Ask, or Full access. New chats start with Ask.
words: permission approve allow deny safe safety read only ask full access modes stop asking always commands dangerous secrets keys .env
more: access-modes, what-runs-unasked
---
Pick it in the message box, in the last word before the buttons.

| | It may |
|---|---|
| Read only | Look at files and search the web. It changes nothing |
| Ask | The same, and it asks you before it changes a file or runs a command |
| Full access | Change files and run commands without asking |

> Careful: Full access means any command, with your rights. Use it in folders where you can undo things, and for tasks you could check afterwards.

## Be asked less often

You can stay in Ask and still have peace:

- **Approve this tool in this chat** covers the rest of this chat.
- **Always approve in this folder** lets exactly that command run there from now on. It is missing for commands that delete, install or reach another computer.
- **Settings, Permissions** lists what you approved for good. Press **Remove** to take it back.

## Before you press Approve

The line "The model says" is only what it claims. What will really run stands below it, always in full. If you do not understand it, press **Deny** and ask what it would do.

## What is always closed

- Files with keys and passwords, such as `.env`, are never read without a question, also with Full access. This works by their names, so do not rely on it alone.
- A folder cannot start programs by itself when you open it.
- Helpers and agents have nobody to ask. Outside Full access they can only look.
