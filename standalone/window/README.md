# Luma in its own window

Luma is a window in which you chat with AI models and let several of them work together.
[OMP](https://github.com/can1357/oh-my-pi) is the program that talks to the models.

Luma is under the [MIT license](../../LICENSE). It grew out of a project by Ice Cubes, see [Credit](../../README.md#credit).

![A new chat: Wisp, and one ray for each account](../docs/window.png)

- **Begin:** [A few words](#a-few-words), [With a release](#with-a-release),
  [What you need](#what-you-need), [Install](#install), [Closing the window](#closing-the-window)
- **Chats:** [Writing to a model](#writing-to-a-model), [After a restart](#after-a-restart),
  [Access modes](#access-modes), [Plan first](#plan-first), [Computer use](#computer-use), [Needs you](#needs-you),
  [Ask several models](#ask-several-models), [Second look](#second-look),
  [Work until it is really done](#work-until-it-is-really-done),
  [What an answer changed](#what-an-answer-changed), [Shelf](#shelf),
  [Helpers and long commands](#helpers-and-long-commands)
- **What models are told:** [Memory](#memory), [Vault](#vault), [Notes](#notes),
  [Recipes](#recipes), [Skills and plugins](#skills-and-plugins)
- **Many at once:** [Swarm with a lead model](#swarm-with-a-lead-model),
  [A swarm in hand](#a-swarm-in-hand), [Chief](#chief), [Long list](#long-list), [Jobs](#jobs)
- **Models and tools:** [Routes](#routes), [MCP servers](#mcp-servers), [Usage](#usage),
  [Refusals](#refusals)
- **Taking programs apart:** [Disassembler](#disassembler), [Code](#code),
  [Findings](#findings), [IDA changes](#ida-changes), [Put into IDA](#put-into-ida), [Show in IDA](#show-in-ida)
- **Other ways in:** [From your phone](#from-your-phone),
  [Ask from any program](#ask-from-any-program),
  [Talking instead of typing](#talking-instead-of-typing),
  [Starting chats from other programs](#starting-chats-from-other-programs),
  [Old chats from other programs](#old-chats-from-other-programs), [Share](#share),
  [Shortcuts](#shortcuts)
- **Your data:** [Where your data is](#where-your-data-is), [Update](#update),
  [Uninstall](#uninstall), [When something stops](#when-something-stops)
- **Building:** [For people who build Luma](#for-people-who-build-luma)

## A few words

- **OMP:** the program that talks to the models. Luma starts one for each open chat.
- **Provider:** a company whose models you use. You sign in there with a plan, which is a
  subscription, or with an API key, which is paid by use.
- **Swarm:** several models that work on one goal at the same time.
- **Agent:** one model of a swarm, or one that works on a task in the background. One that a chat
  starts for a part of its own work is called a helper.
- **Route:** which model does one kind of task.
- **Vault:** the documents that Luma keeps about a folder.
- **MCP server:** a program or a web address that gives models more tools.

## With a release

Unpack the zip and follow `START.txt` in it. Skip "What you need" and "Install", and go on with
"Closing the window". The last part, "For people who build Luma", is not for you either.

### Updating

If there is a newer release, "Relaunch to update" stands at the bottom left, above "Documentation". A
press loads it from GitHub, ends Luma, puts the new version in the place of the old one and starts
it. If something is still at work or not saved, Luma asks before it ends.

- Before anything is replaced, the file is compared with the sum that GitHub took of it. If the
  loading, the check or the exchange fails, the old version stays and Luma says why.
- Only what comes with Luma is replaced. Other files in the folder stay.
- Luma asks GitHub at the start and every hour whether there is a newer one. GitHub sees your
  internet address, and nothing else about you. To switch it off: Settings, "Updates and about",
  "Look for updates". To look at once: "Check now" below it, or Ctrl+K, "Look for a newer Luma".
- Luma has to be allowed to write in its own folder. In `C:\Program Files` it is not.

Luma 0.3.0 and older do not have the button. **By hand** it goes like this: quit Luma first: Ctrl+K, type `quit`, Enter. Closing the window is not enough. Then copy the new
folder `Luma` over the old one, let Windows replace the files, and start `Luma.exe`.

Your sign-ins, chats, swarms, jobs, notes, routes and settings do not lie in that folder but in your
Windows user folder, in `.omp`, `.luma` and `.ai-orchestrator`. An update does not touch the
sign-ins, and the new Luma goes on with the rest. So do not delete those three. They belong to one
PC; an update never moves them to another.

## What you need

- Windows 10 or 11, 64-bit.
- Visual Studio Build Tools with the workload "Desktop development with C++"
  (it includes the Windows SDK). Only for building.
- Rust, installed with rustup. Only for building.
- Node.js 24 or newer.
- OMP (tested with 19.8). You sign in to a provider later, in Luma.
- [Git](https://git-scm.com) (tested with 2.x), if you want to see and undo what an answer
  changed. Everything else works without it.

## Install

Commands go into PowerShell. Open a new PowerShell window after each installer,
so that it finds what was installed.

1. Install the Build Tools from
   <https://visualstudio.microsoft.com/visual-cpp-build-tools/>. Tick "Desktop
   development with C++".
2. Install Rust: run `rustup-init.exe` from <https://rustup.rs> and keep the
   default choices.
3. Install Node.js (the LTS version) from <https://nodejs.org>.
4. Install OMP as its page says for Windows:
   <https://github.com/can1357/oh-my-pi>.
5. Put the whole Luma folder where it should stay. The program needs the
   folder's `core` and finds it from where it lies, so do not copy `Luma.exe`
   out on its own.
6. Build. In the Luma folder:

       cd standalone\window
       cargo build --release

   The first build downloads the Rust version named in `rust-toolchain.toml` and
   the libraries, and takes several minutes. The program is
   `target\release\Luma.exe`.

   Building leaves files that Luma does not need to run. You can delete `target\release\build`:
   that gives back 1.5 GB or more, Luma.exe stays, and the next build takes as long as the first.
   Do not delete all of `target`, for the program lies in it.
7. Put it in the Start menu:

       powershell -ExecutionPolicy Bypass -File .\shortcut.ps1

8. Start Luma. On the Providers page, press a provider under "Add an account": OMP's
   own sign-in opens in a console window, and you type your key or code there.
   Then open a folder, pick a model below the message box, and send a message.

## Closing the window

Closing the window does not end Luma. It stays next to the clock, perhaps behind the small arrow
there, and chats, swarms and phone access go on. Luma's sign there is Wisp, a small comet with two eyes. A click on
it brings the window back, and so does starting Luma again. The number on it is how many chats,
swarms and lists are at work or wait for you; it turns amber when one needs your answer. A right click shows them, starts a
new chat, or ends Luma with "Quit Luma", which is also in the list that Ctrl+K opens.

To have the sign always in sight, drag it from behind the arrow onto the taskbar. If you want
closing to end Luma, switch off "Keep running in the background" in Settings, under
"General". Out of sight Luma takes about 140 MB of memory. Each open chat takes more on
top, see "Agents at once" under "A swarm in hand". Quitting gives that back.

Before Luma ends, it names what would stop or be lost, such as a chat at work or a form you did not
save, and asks. The goal of a new swarm that you did not start yet goes without a question. What you
wrote in a chat is kept, see "After a restart".

Windows tells you when a chat needs you and you are not looking at it. The notice goes away when the
question is answered, and when you quit Luma. "Show the question in the notification", in
Settings under "General", puts the question in it, and lets you allow or deny a short command right there. It is
off at first, because anyone who sees your screen can read it.

## Writing to a model

While it answers, you can go on writing. **Enter** puts your message in line for when the answer is
done. **Ctrl+Enter** gives it to the model at its next step, without stopping it. The line above the
message box shows what waits; there you can send it now, edit it or take it out. Messages that wait
go out one after the other. After Stop, and after a restart of Luma, they are on hold: nothing goes
out by itself until you press "Send it" or "Send them".

- **Quote and reply:** highlight words in the chat, then press "Reply" or "Quote" next to
  them. Each is a row above the message box until you send. Click a row to change your reply,
  or its X to take it out. Up to 8 go along with one message. A right click on highlighted
  words offers the same.
- **What it is doing** stands above the answer, such as "Checking where the offset is used". Words in
  quotes are the model's own, the others are what Luma can tell from the step itself. Click the
  line to see every step with its real command and what came out.
- **Find in a chat:** Ctrl+F shows how often your words stand in this chat and jumps from one place
  to the next, also while the model writes. With nothing typed, the arrows go through your own
  messages. Unfolded steps, plans and words you quoted are not looked through.
- **Prompts**, at the top of a chat, lists the first line of everything you asked in it. Click one to
  go back to its answer. In a wide window the strokes at the right edge open the same list.
- **Up arrow** in an empty box brings back what you sent last. Up again goes further back, Down comes
  forward.
- **Pictures:** paste one, drop it on the chat, or use the paper clip. Large ones are
  made smaller. Of any other file, only its path is put in the message. If the model cannot see
  pictures, Luma says so and sends nothing; your text and the picture stay.
- **Effort:** how long the model thinks, for this chat. "Automatic" leaves it to OMP.
- **Fast:** the same model answers sooner, for this chat. It shows only for models that have it: most
  GPT models, and Claude Fable 5.2, Opus 5.5 and Opus 5. It is off in every new chat, because it costs
  more. GPT uses up more of your plan. Claude's plans do not cover it: Anthropic takes it from paid
  usage credits, so Luma asks you first. Helpers that use the same account are fast too. If you change to a
  model of another account, it is off there until you turn it on.
- **Task list:** for a longer task a model often writes itself a list of steps, like a goal, and ticks
  them off. The answer says so when that happens, the list shows above the message box, and its count
  is next to the chat's name. Click it to see all steps. The icons beside it say what they do when you
  point at them: **Pause** stops the model and keeps the list, and **Resume** goes on with it. **Stop**
  ends it and crosses off what is left. **Delete** takes the list away. Your phone has the same buttons.
- **Compact**, next to the access mode, makes room in the chat. The ring in it shows how full the
  chat is. See "When a chat gets full".
- **Fork** (the branch in the head of an answer) goes on from there in a new chat, which has all that
  was said up to that answer. The first chat stays as it is. At one of your own messages, "Fork" puts
  its words into the new chat's box, so that you can ask it in another way. A fork keeps the model and
  the access mode. It works once the answer has ended, and it does not copy files: both chats work in
  the same folder. Ctrl+K, "Fork this chat", takes all of it along.
- **Go back:** point at one of your messages and press Edit. The chat is then as it was before that
  message, and "Return" undoes that until you send something. What you wrote since stays in the box.
  Files stay as they are, unless you press "Put 3 files back too" there. The number is that of the
  files those answers changed, and the button is only there if there are any.
- **Ask on the side** (the dashed bubble, in place of Send): the model that is picked answers from
  what it knows of the chat, also while it works. The question does not become part of the chat. If
  no answer comes, or you close it before, your question is back in the box.
- **Stop** ends the answer. It also ends the shortening of a chat, which is then as it was. If a
  command still ran in that chat meanwhile, it ends too, and Luma tells you which one.
- **When an answer fails**, "Try again" asks the same once more, also with another model. It is
  there too for a message that the model never got, because you stopped it at once or the PC went
  off. It is not there if the model refused. If something is missing from the message, such as a key
  that was taken out and not saved, the button is "Edit the message". If the chat's model is gone,
  only another model is offered.
- **A chat keeps its model.** If that model is gone, for example because you signed out, the chat
  asks you to pick another one. Luma never moves a chat to an API key by itself, and a button that
  leads to one says so. "Go on by itself then", which waits for a plan that is used up, ends if you
  pick another model, and Luma tells you.
- **An API key beside your plan:** if one is on at the same maker, OMP itself can use it when the
  plan's sign-in fails. Such a model says "(API key)". To rule that out, turn the key off, see
  "Plans and API keys".

Each chat in the list has a light, and the open one has it beside its name too:

| Light | What it says |
| --- | --- |
| Turning wheel | The model works, in the color of who made it |
| Yellow dot | It needs your answer |
| Green dot | Finished, and you have not looked yet |
| Green ring | Finished |
| Red dot or ring | The last answer failed |
| Gray ring | Stopped, or nothing ran there since Luma started |

A chat that finished, failed or asks something while you were elsewhere is bold too. Windows tells you too, without saying what the chat is about beyond its
name. The computer does not go to sleep while a model works, or while something waits to go on by
itself within a day. Both can be changed on the Settings page. Phone access keeps it awake too, also
with that switched off.

A right-click on a chat in the list renames it, keeps it at the top, or deletes it, see "Where your
data is".

If you moved or renamed a folder, or its drive has another letter now, open one of its chats and
press "Pick the folder". All its chats go on there, and its history, refusals, findings, old chats,
jobs and what is on the Shelf go along. A job with full access does not run there until you open it
and save it again. If earlier messages cannot be read for another reason, the chat says why, and
"Try again" reads them once more.

## When a chat gets full

The model reads the whole chat each time, so a full one gets slow and forgetful. "Compact" next to
the access mode makes room. You still see everything on screen either way.

- **Clear out old tool output** asks no model and takes a moment. What tools gave back, long blocks of
  code, older thinking, and long texts between tags leave the model's view, except the newest. Such a
  text can be a skill you asked for, or rules you pasted: say those again if they still count. Your
  other words stay, and the model can look up most of what went.
- **Compact now** lets the model sum up the beginning. So do `/compact` in the message box and Ctrl+K,
  "Compact this chat now". The newest part, about 15,000 words, always stays as it is, so a short chat
  cannot be compacted. If the model is paid by use, Luma says so first.
- **Compact, but keep…** is the same, and you say what has to stay in it, such
  as all addresses and names. That is a wish and no promise, so ask for an address before you rely on it. The summary is kept in the project's Vault too.

After either, the next answer reads the chat anew. That uses more of your plan once, or costs more
once with an API key. To undo it, go back to a message before it. If you delete a chat for good, what
was cleared out of it goes too.

## After a restart

What you wrote in a chat and did not send is there again after you quit Luma, after a crash and
after a restart of the PC: the text, its quotes and pictures, and the messages in line. If Luma
ended without warning, the last seconds of typing can be missing.

If chats were at work, a strip above the message box says when they were cut off, why Luma ended,
and how far each one got. Nothing goes on by itself.

- **Go on** has the model look first at what is already in the folder, and then go on from there. A
  message that no model had answered is sent once more, with its pictures. If Luma does not find it
  in the history, it waits on hold in its chat. "Go on with all" does this for every chat there.
- **Not now** puts the strip away. The chats stay in the list, and a message without an answer is
  still there when you open its chat.
- **If a chat cannot go on,** its line says why. What a model refused is not sent again.
- **What went wrong** is there after a crash and leads to the file about it.
- **Text that looks like it has a key in it** is not written down. Luma says so before it closes,
  or at the next start if it ended without asking.
- If you had pressed Edit on an old message, its words are still in the box, but they go to the end
  of the chat. If the folder of a new chat is gone, its words are in the box of the open folder.

What you write in the Vault, in a note, on Needs you or to an agent of a swarm is not kept. Luma
asks before it closes over that.

The phone shows the same at the top of its chats. After a restart of the PC, Luma has to run again
before the phone reaches it, see "From your phone".

## Access modes

Each chat has one, picked below the message box. Every new chat starts with Ask. Full access has to
be picked anew for each chat. A chat that you have not sent yet keeps Read only as long as your text
stands in its box.

| Mode | What the model may do |
|---|---|
| Read only | Read and search files, search the web, ask you a question, keep a task list. It gets no tool that changes files or runs commands, and anything that would need a yes is refused |
| Ask | Read without asking. You are asked before it changes a file, runs a command or starts agents. Reading the Vault and the history needs no yes |
| Full access | Change files and run any command without asking |

A question also shows what the model says the command is for. That is only its claim: go by the
command below it, which is always there in full.

OMP does not ask before it reads a file or a web page, also outside the folder. Files with keys are
the exception, see below.

In every mode, a folder you open cannot start programs by itself. Luma leaves out
what is in its `.omp` folder: settings, extensions, skills, commands, rules, MCP
servers. The folder's OpenCode files, other MCP servers, language servers, `ssh.json`
and `.env` do not count either. The model does read the folder's `AGENTS.md`, and it can use the
agents in `.omp/agents`, also in place of Luma's agent of the same name. They run on a model that
you chose or on the chat's, whatever they ask for. If the folder has a program in `.omp/commands`,
no helpers start there, because it would run with the first one; Luma names the file. Texts in
`.omp/prompts` work as `/` commands, if you type one.

Your own OMP folder (`~/.omp/agent`) works as in OMP itself: skills, commands, rules,
`AGENTS.md`, `SYSTEM.md`, MCP servers. Two things differ. Your own extensions, hooks
and tools are left out, because they are programs. And your MCP servers start in
Luma's folder instead of the project, so that a project cannot slip in its own copy
of one. Write paths in a server's arguments in full, or give the server a `cwd` in
`~/.omp/agent/mcp.json`.

Some things are only asked about, or only work in Full access:

| | Read only | Ask | Full access |
|---|---|---|---|
| Functions of a program (`demo.exe:main`) with IDA, Ghidra or Binary Ninja | no | asks once for each file | yes |
| Files on another computer (`\\nas\share`) | no | asks once for each computer | yes |
| Language servers | no | asks each time, never after a change by itself | yes |
| Debugger | no | no | yes |
| `git://` addresses, SQL other than SELECT | no | no, but a command that does the same asks | yes |

Outside Full access, `pr://` and `issue://` addresses must name the repository, and a folder whose
`AGENTS.md` or `.git` leads to another computer does not open. In no mode does a folder open whose
`AGENTS.md` would put a file with keys into every chat. Luma names the file and the line; take that
name out and try again. The same holds if a file that goes into every chat is too large to check
(over 1 MB) or names too many others.

The helpers that a chat starts have nobody to ask, so outside Full access they can only look around.
They change no files, run no commands and write nothing to the Vault. Of your own MCP servers' tools
they get only those that only look.

### What runs unasked

In a chat that asks before changes, some things need no question:

- **MCP tools that only look.** On the MCPs page, click **Tools** next to a server and choose "Only
  looks" or "Asks first" for each tool. Those that only look also run in chats that only read, and
  for agents. For ida-pro-mcp the looking tools are already chosen, if it runs on this PC. All
  others ask until you say otherwise, and tools whose name says that they delete, run, send or pay
  always ask. If you change a server's address or command, or a secret of it that is not a key, its
  tools ask you again.
- **What you approved for good.** "Always approve in this folder" on a question lets exactly that
  command run there from then on. For an MCP tool the button is "Always approve this tool in this
  folder", and it covers whatever the model gives the tool. The button is missing where a command
  does more than one thing, copies, deletes, installs, pushes or reaches another computer. If a
  build file or a script named in the command changes, Luma asks again and tells you which. It does
  not check the rest of your code.

"Approve this tool in this chat" covers every use of that tool until the chat's OMP starts again. It
is not offered for tools that always ask, nor for those that change something in IDA.

If an earlier command may have changed what later ones do, such as `export`, Luma asks about
commands again in that chat.

If several chats ask the same thing, "Approve all" answers them together.

Settings, Permissions shows how many tools only look and lists what you approved for
good. "Remove" takes an approval back. If Luma cannot read its list (`permits.json`), it says so
and asks about everything again.

Showing a server's tools to the model costs tokens in each request: about 13,000 for 69 tools. The
Tools dialog says roughly how much. "All ask first" turns that off for a large server, from the next
chat on.

**Files with keys.** A model asks before it opens .env and key files, .ssh, browser profiles or the
keys of OMP and Luma, also with Full access. Agents and chats that only read cannot open them, nor
can an agent from "+ Run agent", where nobody can be asked. Searches leave out what stands in .env
and key files. This is a net, not a wall: a command can still reach these files.

## Plan first

Press the list sign at the message box, or Ctrl+Shift+P, and the model shows you a plan before it
changes anything. Until you press "Do it" it can do no more than in "Read only", whatever access you
picked. It may ask you up to three things. Then you see a few plain steps, the files they change,
and what it is not sure about. To a mere question you get an answer and no plan.

- **Change the plan:** put a step into other words, leave it out, or write a comment. "Think again"
  sends it back with your words. A step you left out stays out if the model brings it again in the
  same words.
- **"Do it"** sends the plan as you left it, and the chat goes on with the access you picked. Only
  this button is a yes, not a "yes" in a message. It also switches Plan first off, so switch it on
  again for the next piece of work.
- **Or just write.** The plan stays until a new one takes its place or you switch Plan first off,
  and Needs you lists it. You can pick another model before you say yes. If you edit a message that
  brought a plan, Plan first is on again.
- **If the model refuses** a plan that you sent back, that plan goes to no model any more. Say
  something else instead.
- **If something still runs** in the chat or its folder, such as a command, Luma asks before it
  switches Plan first on, because that can stop it. What goes on can still change files. A line
  above the message box shows it, and you can stop it there.
- **What you write about a plan** is kept when you close Luma, but not if it looks like it has a
  key in it.

"Work until…" waits for the work and does not check the plan. A job that was to go on in
that chat is switched off and says so, and the model writes down no findings. A chief cannot show a plan first. All of this
works from the phone too, but there you cannot switch it on while something still runs.

## Computer use

A model can see and use the apps on your PC. It is off until you press the pointer beside the
message box, for that chat only. A chat that only reads or plans does not have it, and neither do
agents, swarms and jobs. **What the model sees of an app goes to its maker**, as text and pictures.

- **It asks about each app**, once in each chat or for good. Settings, Computer use has the list, and a
  switch that turns the questions off. "Never" keeps an app from every model.
- **Some things it never gets:** password managers, sign-in windows of Windows, and Luma itself.
  Terminals only with Full access, because typing there is running commands. Until an app is used,
  the model sees its name and not what its windows are called.
- **You see it work.** A strip over the message box, in every chat, says which app it uses and what
  it does, with the last picture and Stop. On your desktop, one chat at a time has the computer.
- What an app shows can hold words that are meant for the model. It is told to ask you before it
  sends, buys, deletes or publishes something, but no such rule always holds. Watch what matters.

Where it works is your choice in Settings, Computer use:

- **My desktop.** It works in the background, in the windows you have open. Some apps do not take
  that, and the model says so. With "Borrow my mouse" it then takes the mouse and keyboard for a
  moment, once you have not used them for a few seconds. Esc stops that.
- **Invisible desktop.** Apps open on an invisible desktop that Luma makes within your sign-in, so there
  is nothing to set up: no password, no administrator, no download. Your windows, mouse and keyboard
  are left alone. Each chat has its own, its apps stay open between answers, and they close with the
  chat's process or with Luma. **What is not saved in them is lost then.**
  - It is **no wall**: its apps run as you, with your files. Its browser is a fresh one without your
    sign-ins, kept in `.luma\computer-browser`.
  - Store apps such as Calculator and Settings only run on your desktop. Paint does open there, but
    drawing in it does not work. Apps that run only once, such as Discord, may open on your desktop if
    you have them open already.
  - Some apps leave parts of the picture empty. The model then goes by the names of the controls.
  - You cannot take over there. For something that needs your sign-in, use one of the others.
- **Its own account.** The AI has a Windows account, `LumaAI`, that is signed in beside you: a second
  session with a screen, a mouse and a keyboard of its own. All kinds of apps work there, also store
  apps and drawing, and you go on with your work. It needs Windows Pro and one yes to Windows'
  question for administrator rights, for "Set up". Your own account has to be an administrator.
  - **Nobody types a password.** Luma makes one up and keeps it so that only your account can read it.
  - The session starts by itself when a model needs it, and ends a minute and a half after the last
    chat that used it has ended. **What is not saved in it is lost then.** Several chats can work there at
    once, each in its own windows. They share the mouse and take turns, action by action.
  - "Show", in Settings and in the strip, opens its screen in a window. Your mouse and keyboard work in
    there, so you can sign in to a site or help out. It stays signed in there for later.
  - It is an account without administrator rights, and it cannot open your files. What both of you need
    goes into the shared folder, `C:\ProgramData\LumaAI\Shared`.
  - It has the apps that are installed for everybody on the PC. One that you installed for yourself
    alone is not there. For the web there is Edge.
  - Set up changes Windows: the account, which the sign-in screen does not show, a task that starts
    Luma's part in its session, child sessions, and the Remote Desktop host if that was off. Luma
    opens nothing in the firewall. If Remote Desktop is open to your network already, the account can
    be reached there too, with its long made-up password.
  - "Remove" deletes the account with all its files and puts those settings back.

## Needs you

The page "Needs you" lists what runs in every folder: what waits for your answer, what is working,
what is done since you looked, and what failed. The number in the sidebar is how many wait for you.

Answer a question right there. The folder you have open stays; only "Open" goes to the chat. If you
have unsaved text in the Vault, Luma asks before it opens another folder. A swarm is one line, and
a click shows its agents. It also waits here when a plan is used up or a part was refused. What
ended stays in the list until you open it, here or on your phone, or mark it as seen. Each part
shows its newest 50, and "Show older" has the rest. A refused request is under "Failed" and is not
sent again.

Ctrl+J goes through what waits for you or has ended, one after the other, without this page. What
asks comes first, then what is done, then what failed. If nothing is left, it says so.

The clock on a line sets a chat or a swarm aside: for an hour, until the evening, until the morning,
or until you are at the PC. It leaves the lists and comes back by itself, with one notice. If it asks
something new or fails before that, it comes back at once. If you write in it, it is no longer set
aside. If Luma is closed at that time, it comes back when you start it. A right click on a chat in
the sidebar and Ctrl+K have "Set aside" too, and so has the phone.

What came back stays under "Not done yet" until you tick it off, also after you opened it. "Not done
with this" does the same for any chat right away.

J and K go through the list, Enter opens a line, Y and N answer its question, S sets it aside. A key
only answers what you can read without scrolling, and only after the question has been there for
about a second. A key that is held down answers once. For the rest use the buttons.

The box at the bottom starts a new chat in any folder, and you stay on the page. Full access counts
for that one chat; after it the box is back at "Ask". After ten minutes away, a line at the top says
what happened meanwhile.

## Ask several models

Click the model under the message box and pick "Ask several...", or use "Ask others the same..." in
the menu of an answer. Tick two to four models and send. Their answers come in side by side, or
behind tabs in a small window. In the middle of a chat each model gets a copy of it, and your chat
stays as it is. The models can only read. Models that cannot see pictures get the chat without its
pictures.

Pick the best answer, or go on with one: it becomes a normal chat. You can hide the names until you
have chosen, and have another model say where the answers disagree. The answers stay for 14 days
under "Earlier questions", which lists the last 200.

Luma counts what you choose for each kind of work and shows it on the Routing page. Once a model
has been in at least ten votes and won at least 60 % of them, Luma offers to use it for that route.
Nothing changes until you save it.

If a model refuses, its answer is marked and has no vote, and the question goes to nobody else. Each
model runs as a program of its own until it has answered, and takes as much memory as an agent of a
swarm. If you close Luma while they answer, it asks first, and what was written so far is kept.

## Second look

"Check with ..." under an answer has a model of another maker look at it. It gets the question, the
answer, the steps and the changed lines, at most 60,000 characters, and it only reads. It can also
read the files of the folder. If the answer was too long to send whole, the result says "checked a
part". The first time for each provider, Luma asks before anything is sent, and says if it may cost
money.

The result says what is wrong, what nothing shows and what holds. "Give it to the chat" puts the
first two in the message box; you send it. "Open the check" shows what the checker wrote and what it
was sent. The arrow lists other models, those on a plan first; one that is paid by use says "(API
key)". For older answers it is in the "..." menu.

"Check answers that changed files" in the menu of a chat does this by itself for that chat. It is
off at first. When you turn it on, you pick the model. If that model cannot do it, only a plan you
agreed to takes its place, never an account that may cost money. It runs one check at a time, stops
at 80 % of a plan's limit and at 30 checks a day.

A checker can be mistaken too. A refused answer is not checked, and a refused question goes to no
other maker. If you mark an answer as "Not a refusal", it can be checked. Checks are kept with the
messages and are forgotten with them. A check that was running when Luma closed does not go on.

## Work until it is really done

A model that says "done" is not always right. Click the target in the message box, or "Done when…"
on the page of a swarm, and write what must be true, one condition on each line, 12 at most.
"Suggest" lets the model write some for you to change.

When the answer is there, a model of another maker looks at the files and at what was run. For each
condition it says whether it is met, missing or not shown, and what shows that. It does not get to
see what the first model says about its own work. What is missing goes back once, or as often as you
choose, and is then checked again. The checker can be wrong too, so read what it says under each
condition.

It never goes on for ever. It ends when:

- everything is met, or nothing is missing any more
- the rounds or the tokens you allowed are used up. What a chief starts for a repair counts too, and
  all of it stops then
- the same thing is still missing after it was sent back
- a check takes longer than 15 minutes, or a repair longer than an hour
- a model refuses, also in a chat that a chief started for it
- more than 80 % of a plan is used, or 30 checks started by themselves that day
- you click Stop, or something new is written in the chat

You are told that a chat or a swarm is done only once this has ended, in Windows and on your phone,
and then also what was met. If you stop the first answer or it fails, your conditions wait for the
next one. While something is checked or repaired, a dot in the sidebar shows it on every page. It is
amber when you are asked something. After a restart nothing goes on until you click.

The checker can only read. If you want it to run the tests itself, choose "Ask to run", and you are
asked each time. Before a provider gets something to check for the first time, the dialog says what
is sent. Plans are used first. The dialog says when a check costs money or may cost money, and a
model that is paid by use is marked "(API key)".

On the phone you can see every condition, and stop what is at work.

## What an answer changed

When an answer changed files, a line under it says how many. A click on it lists them, and
a click on a file shows its lines: red was taken away, green was added. "Explain in plain
words" asks the model to do that in the chat.

**Undo** gives the files what they had before the answer. You see the list first and can
leave files out. A file that was changed again since is not ticked, and neither is one that
the answer moved in from elsewhere: deleting it could delete your only copy. "Undo that" takes
the undo back. Both also work after a restart, for 14 days, unless OMP crashed during the
answer. Undo waits until no chat, swarm or agent works in the folder. The model is told with your
next message which files went back.

The list holds everything that changed in the folder while the answer ran, also by commands,
by another chat or by you. When you put a message into a running answer, the changes of all
its parts are under the last one. An answer that used no tool is not looked at.

Not listed, and not undone:

- files that Git ignores (`.gitignore`), folders inside with a Git of their own, links, files over
  20 MB, and files that are only in the cloud
- what a command did elsewhere: installed programs, databases, the web, other folders
- folders that a command made; they stay, empty

There are no copies in Read only, in swarms (they have their own, see "What a swarm changed"), for
folders on another computer, for folders with more than 20,000 files or 300 MB, and while the disk
has less than 3 GB free. If a copy takes longer than 10 seconds, the message goes out without one. A
line under the answer says so. A folder that is too big is tried again after an hour. Without Git
there is no Undo, and the chat says so.

Git keeps the copies in `.luma\undo`, apart from any Git of the folder. They are deleted
after 14 days, or earlier, oldest first, when one folder adds more than 600 MB or all take more than
2 GB, not counting those of swarms that are in the list. The limit of 2 GB never takes the copies of
a folder that had a new one in the last day. In your folder Git only looks up names, so nothing
there can make it start a program.

### What was really run

Below the changed files a line says what ran, such as "Ran 4 commands, 1 failed. Nothing was run
after the last change." No model writes it. A click shows the commands, whether each one worked, and
its last lines. Commands that only look or tidy up, such as `dir`, `git status` or `git commit`, are
not counted. If a program in the middle of a longer command fails, the command counts as failed.

- **After the last change:** if a test or a build ran, the line names it: "After the last change
  `cargo test` ran and worked." Any other program can have changed files itself, so of that Luma
  only says that it was the last one, and how it ended.
- **Amber:** the answer says that it is tested, but nothing was run after the last change. The line
  quotes those words. Luma only reads clear English sentences for this, so a line that is not amber
  is no proof that all is well.
- **What Luma cannot know:** it does not guess. It says when it cannot tell whether a command went
  well. It gives only the numbers after work by helpers or tools of MCP servers, after you put files
  back or pressed "Try it", and when a command changed the code itself. "At least" means that Luma
  did not see the end of something: it was cut off, or it still runs.

**Try it** stands under the last answer that changed files. It runs one command that you set for
the folder, such as `cargo test` or `build.bat`. It runs as at the command prompt, with your
rights, and so does whatever a model wrote into the files that it uses. It only runs when you press
it. "Stop" ends it with all that it started. A program that goes on after the command itself ended
does so until you press "Try it" again or Luma ends. "Change command" sets another one. "Quote it"
puts the last lines of a command that failed into the message box, and you send them. No model and
no phone can set the command. From a phone you can press "Try it" only if you allowed full access
from there.

## Shelf

Pictures, tables and charts show up right under the answer that made them, and stay together on the
page Shelf, from all folders, chats, swarms and jobs. Models have a tool for this, `show`,
for a table, bars or a line; Luma draws it itself.

Files that an answer names are links, up to 50 in one answer. A click opens text, source code,
pictures, PDF, CSV and HTML files that lie in the chat's folder. Programs, scripts, unknown kinds
and files elsewhere on this PC are only shown in Explorer. Paths on other computers and paths that
lead through a link get none. Nothing opens by itself.

On the page you can filter, search, give a star, look at things large, go to the chat, save a copy,
save a table or a text to the Vault, or put a picture or a file into the message box. The arrow keys
go from one thing to the next. "Remove from shelf" never deletes your file.

What is on the shelf stays for 30 days, or until you forget its message. What has a star stays for
good. Pictures without a star may take 1 GB: once a day the oldest go. A picture over 20 MB is
listed by its name only. The phone shows pictures and tables under the answer too; tap one to see it in full. There, charts are tables, and files are only named.

## Helpers and long commands

When a chat starts helpers, a box under the answer lists them: the name of each, its model, how it
stands, and the last thing it said. While one works, all that it thinks, says and does shows there word
by word, and it folds up when it is done. Click the arrow to read it again, or to fold it up earlier.
If more than six work at once, they start folded. Thoughts show only if the model gives them. While a
helper writes a file, new words of all of them come every few seconds instead.
The box stays after the answer ends and after a restart, because OMP keeps
those words with the chat, and they go when you delete the chat. Above the message box one line says how
many are at work, and a click on it takes you to them.

**Tell it something** in an open one sends it your words. If it ends before you sent them, Luma shows
them to you once more. The small square stops only that one, and the answer goes on. If a helper was not
allowed to do something in this chat, its line says so.

A command that takes longer than five seconds shows its last lines there too. Time spent waiting for
your yes does not count. Click it to see the whole command and more of its output. After a minute
OMP moves it to the background, and from then on you can stop it alone. Before that, Stop ends it
together with the answer. Choosing another mode for the chat ends a command that is still at work,
and Luma tells you which one. So does going on with a model of an account that the chat did not
have yet, see "Plans and API keys".

A program that a chat left running in this folder, such as a dev server, stays there as "Still
running". Click it for its output. Luma asks before it stops one. When you quit Luma, it names the
programs that still run in the folders of your open chats. This needs OMP 19.8 or newer.

On your phone, tap a helper under the answer to read what it said, or to stop it. The phone also lists
long commands and can stop them. It does not list programs that were left running.

### The chat of an agent on the Swarm page

Click an agent in the 3D network, and its chat opens on the right half of the page. It looks like any
chat, with the task on top, the agent's thoughts, its steps and its words as they come. Drag the border
between the two to give one of them more room. "Open in Chat" shows it in the whole window, and "Close"
goes back to the chat you had before. A click on a chat, or on a swarm, opens that chat or the one that
leads the swarm. In a narrow window the chat takes the whole page.

- **While the agent works,** what you write goes to it, and it reads that before its next step. "Stop"
  ends only this agent. An agent that another program started can only be read.
- **After it has ended,** your first message makes a chat of its own of it. It knows all that the agent
  knew, stands in the list like any other, and the chat that started the agent stays as it was.
- **An agent of "+ Run agent"** keeps only its task, its steps and its answer, so it cannot go on.

## Memory

A new chat starts with what Luma knows: the project's Vault (current state, overview, last session,
and a list of up to 80 other notes with their titles) and which agent does which kind of task. It counts as part of your
first message, so it uses some tokens. A chat you open again gets it again only if it changed.

What fits a message from earlier ones of the same folder goes along with it, and the model can
search for more. What a model refused is left out, see "Refusals".

"Knew 3 things from before" under an answer shows what went along with your message, and what the
model looked up by itself. "Out of date…" asks for one sentence on what is true now: models get that
instead, and every chat that was told the old text hears it with its next message. "Never use this
again" keeps it from models altogether. Your own search still finds it. "Out of date" in the history
(Vault, tab History) lists all of these, and "Use it again" takes one back. A note of the Vault stays
as it is, so correct that too. Once it is changed, models get the note again and not your sentence.

Your notes are not part of it, see "Notes". Models are told to follow those, and to check what the
Vault says, because models write there too.

When OMP shortens a long chat, it asks only the account that the chat is already on. Luma saves the
summary to the Vault under `03-Sessions`, in every access mode, and the chat gets the memory again.
Some models, such as GPT, keep a shortened chat in a form of their own. Then there is no summary to
save.

After an answer that edited files or used agents and saved nothing, the model is reminded
once to save what a new chat would need. Files changed by a command do not count. In Ask
you are asked before it writes that.

The models of a swarm have their own part to do. They get your notes, but not this start,
the list of agents or the reminder. They can still look into the Vault.

## Vault

Every folder has a Vault, with documents about it: how things stand, what was decided, and what was
done. You and the models write there. A folder inside a Git repository uses the repository's Vault.
Two folders with the same name have a Vault each, and a folder that you move keeps its own.

Chats see known forms of keys and passwords there as `[secret removed]`. They can put none in and
take none out, and they cannot delete a document that holds one. You do that on the page Vault. A
password in the middle of a sentence is not recognized.

Several chats can write there at once. Each waits for the other, and one that wants to replace a
whole document is told to read it again if somebody changed it meanwhile. A model that writes a
document without any link hears which others may be about the same.

The page **Vault** has three tabs:

- **Documents:** "+ New doc" asks for a folder and a template. What you type in the field above the
  list filters the names, and Enter searches the texts. Deleting a document is for good.
- **Link Graph:** which documents name each other: as `[[name]]`, as `[text](name.md)`, or by the
  file's name in the text. If you rename or move a document, all three follow.
- **Other programs:** you can edit the same files in Obsidian or Notepad. If one saves a document while
  a model changes it, the model's change is made again on what was saved, so neither gets lost.
- **Messages:** the history, which is every message you sent in this folder, with its answer. In a
  Git repository, all its folders share one. If a folder above becomes a repository later, a folder
  that has a history keeps its own. How to delete a message stands under "Where your data is".

"Vault settings" has "Import notes": it copies the Markdown files of a folder, such as an Obsidian
vault, into the Vault. The originals stay as they are.

## Instructions

**Settings, Instructions** is what some call a system prompt: words that models get with every
message, so that you need not say them again, such as "Answer in German" or "Keep it short".

- **For every model** is one text for all. The small buttons under it put in common lines, and take
  them out again.
- **For some models** is extra text that you write once and give to as many models as you like:
  "Choose models" lists them by account, and "All" ticks a whole account. A model counts as the same
  one on all your accounts, and can have several texts. Where they differ from the text for every
  model, they count more. "Instructions…" in the list of models in a chat leads there too.
- A change counts from your next message, also in open chats and after you switch the model.
- Helpers and the agents of swarms get them too, unless you switch that off there. Luma's own small
  helpers, such as the one that checks a plugin, never do.
- On your phone they are under More, Instructions: read, write, switch and delete them there too.
- They cannot loosen what a model may do: Luma still asks you, and still keeps your keys closed.

Each message carries them, so a long text uses more of your plan. Do not put passwords in.

## Notes

A note is a rule that every new chat and its agents get while the note is on, for example how you
want code to look. The page **Notes** lists yours, and "+ New note" writes one.

A note counts for everything ("Global") or for one kind of task: coding, debugging, reversing,
frontend, architecture or writing. A chat gets about 24,000 characters of notes. If one does not
fit, the page says so.

## Recipes

A recipe is a message or a swarm that you use again and again, with blanks for what differs. Type
`/` in an empty message box and pick one, fill in the blanks, and send it or put it into the box
first. The same list has the skills you wrote and added, the commands of plugins you added, and two
commands of OMP: `/init`, and `/export` once the chat has something in it. The word at the end of
each line says which it is.

Recipes are on the page Skills, plugins, under Recipes. Write one there, or start from something you
already have: "Save your message as a recipe" in the menu of an answer, or "Save as a recipe" on a
swarm or on a message in the Vault. Mark some words and press "Make a blank" to turn them into a
blank. If you close a form by a click beside it, open it again and what you wrote is still there.
Cancel throws it away. So does closing Luma, which asks you first.

"As a job…" takes what you filled in to the form for a new job, so it runs at a set time, at night,
or when something changes.

Export gives you a text or a file for a friend, with keys, emails and paths blanked. Look it over
before you send it. What a friend sends you is shown in full before it is added. Luma tells you if
it wanted full access, which it does not get, or if it calls another model, a skill or a tool. It
never starts by itself.

Type `@` anywhere in a message to name a file of the open folder, a note, a finding or an earlier
answer. Its text goes along for the model to read, and nothing in it can start a command or call
another model by itself. If something you named is not there, the message is not sent, and "Edit the
message" gives you your words back. `@ida` is the place where you are in IDA, see "Show in IDA".

Files that are known to hold keys, such as `.env`, are not offered and are not sent. They are
recognised by their name and place, not by what is in them, so do not name a file that you wrote a
key into.

What you fill in on the phone goes into a new chat or a new swarm, where you can look at it before
you send it.

## Skills and plugins

A skill tells models how to do one kind of task: when to use it, and the steps. A plugin is a set
from one maker, with skills, commands, helpers and programs that belong together. The page **Skills,
plugins** has three tabs: **Find** has ready ones, **Yours** has what you added and what you wrote,
and **Recipes** has its own section above.

### Find one

**Skills** and **Plugins** each have a first page with things that Luma knows, sorted by what you
want to do. Click a row to read a thing before you add it.

- **Type what you want to do.** Luma looks through what it already has. Nothing you type leaves
  your PC.
- **Press Enter** to ask skills.sh, a public list. Only then do your words go there. Esc empties the
  field.
- **Paste an address** from GitHub or skills.sh, or just `owner/name`. If several things lie there,
  the list shows them all.
- **"More for writing…"** and the like, and **"All plugins on Anthropic's lists…"**, open the long
  lists. They hold things of many makers, and nobody at Luma has read those of the community's
  list. Look at the maker and the text first.
- What skills.sh finds from makers that Luma does not know is folded under "Makers Luma does not
  know". If fewer than three finds are from known makers, it stands below those instead. Makers on
  Luma's list of bad ones are left out.
- **"None fits? Write one…"** stands below what your words found, and opens the form for a skill of
  your own, see "Yours". While you look for plugins it reads "None fits? Write a skill…".

### What Luma checks

Beside the list you see what a thing does, what it comes with, what your PC needs for it, who made
it, and its license. Before you add it, you can read all of every text that it can give to a model,
and every program in it, and look at its pictures. If only the maker says which license it has, the
line says so. A name such as MIT stands there only if nothing but names, years and addresses stands
beside the text of that license. "Own terms" means anything else, and a click opens it.

Luma goes through the files with fixed rules. "Show where" takes you to the line.

- **Red** stops it, and Luma does not add such a thing: for example letters you cannot see, a
  finished program that nobody can read, a command that hides what it does, or a maker on Luma's
  list of bad ones.
- **Amber** is what you should know first: for example that it tells the model to install something,
  sends models to a web page, or wants to change what models are told in other chats, such as by
  writing into `CLAUDE.md`.

What was found stays on the page after you added it, and stands in the questions before "Add",
"Allow" and "Let models use it", together with what the model that read it had to say.

The list of bad makers is short: those that reports about malware name. It comes with the program
and only grows with a newer Luma. A maker who is not on it may still be bad.

The rules go by names, bytes and words. They miss what is said in other words, and they sometimes
point at something harmless. "Nothing suspicious found" is no proof that a thing is safe.

### A model reads it first

Before a thing is added, a model reads it and says what it really does. Pick the model beside
**Add**, or in Settings under "Permissions". You can also add without one. While you have picked none, a
small, fast model on one of your plans reads, or if there is none, the one that a new chat on that
plan starts with. A model that you pay by use never reads unless you pick it. If the model you
picked is gone, or may cost something now and did not before, Luma says so and takes no other in
its place.

- **What it can do:** only warn. What the rules stop stays stopped, and no model gets to read it. If
  the model finds something, Luma shows each point with its place in the files. A warning stays,
  also when you pick another model later. That a model found nothing is no proof either.
- **Where it reads:** in a hidden chat without tools, so a text that tries to give it orders cannot
  make it open your files or send anything. One thing is read at a time.
- **What it gets:** the files go to that model's provider, like everything you write in a chat. Of
  pictures it gets only the names, except SVG drawings, which are text and go along. What is too
  long for it is read in part, and then Luma says so and always asks. If the thing comes from a
  folder on your PC, files that are likely to hold keys stay here. Luma knows them by their names,
  so a key inside of another file goes along.
- **If it refuses,** Luma gives these files to no other model. You can have the same one try again,
  or add the thing without a reader.
- **Once is enough:** the same model does not read the same files twice by itself. If you pick
  another model, that one reads them too. For a thing you have added there is "Have it read again"
  in the "…" menu of its page.

### Add it

Models do what the text of a skill says. In every chat, also in Read only, they can read your files
and open web pages without asking you. With Full access they can do anything. So read the text
before you add it.

**Add** puts it into Luma. It asks once more and lists the reasons, unless the thing is one of
Luma's own picks or from a maker that Luma knows. It also asks if the rules or the model found
something, and for everything from a folder on this PC. Then **Try it** opens a chat with the
command already typed, and **Undo** takes the thing out again.

Luma keeps what you add exactly as you saw it, in one file that nothing can run. Chats never get
the maker's own folder. They get a copy that Luma writes, and only what you chose works in it:

- **Skills** start as "Only when I say so": they work when you type `/` and their name. If models
  may pick one by themselves, choose "When it fits" under Yours. That works for up to 40 things at a
  time, and a plugin counts as one.
- **Commands** of a plugin work when you type them. Models cannot start them.
- **Programs** stay packed until you allow them on the page of the thing. You can read each one
  first, and Luma names what your PC lacks for them, such as Python. Your yes holds for exactly
  these files, and "Pack again" on the same page takes it back. What they write into their own
  folder is gone when Luma starts again. In chats that ask, you still see
  each command before it runs. With Full access and in jobs, they run without asking. The model is
  told which files are packed, and if an answer missed one, a line under the answer leads you there.
- **Helpers** of a plugin are off until you switch them on. Outside Full access they can only look
  around, as all helpers. With Full access they do everything without asking you. They use the
  chat's own model, so the same plan or API key. If their maker names their tools, they get no
  others. Chats that only read do not get them.
- **Servers** of a plugin are off until you turn each one on, see below.
- **What would run by itself** never does: servers that are programs on this PC, programs at the
  start of a chat, tools, and rules for every chat stay unused.

**Servers.** Some plugins bring [MCP servers](#mcp-servers) along, such as one that reads your notes
at a service. Luma uses only those with a web address (`https`) on the open internet. On the page of
the plugin, under Servers, click **Turn on…**. From then on your new chats connect to it: models can
send there what is in a chat, and read what comes back.

- **Its tools ask you each time.** There is no "always" for them, and chats that only read do not
  get to use them. With Full access they run without asking.
- **If it wants a key,** a field for it comes up. Luma keeps the key as plain text on this PC and
  sends it only to the address of that server.
- **If it wants a sign-in,** click **Sign in…**. Your browser opens the page of the service, and you
  sign in there. Luma never sees your password. It signs up under its own name, "Luma". Some
  services let in only programs they know. Those do not work in Luma, and the page says so.
- **When a newer version of the plugin** changes the address of a server or what is sent there, that
  server goes off and its key is deleted, until you turn it on again.
- **Small helpers of Luma,** such as the one that gives a chat its title, never connect to them.
- **Removing the plugin** deletes the keys and signs you out.

At each start Luma looks at everything again. If the kept files were changed, or a newer Luma has
its maker on the list of bad ones, it switches the thing off and says so. Copies that were changed
are written anew. What to do when a thing was switched off:

- Open its page under Yours. It says why.
- If its files were changed, "Add it again" loads them anew, unless the thing is gone from GitHub.
- If its maker is on the list, remove it.
- If you had allowed its programs, they may have run. Let Windows Security check this PC.

### Yours

At the top stands what you added, below it the skills you wrote, those you share with other
programs, those that OMP brings along, and those that lie in the open folder. A word beside a name
says what there is to know: *When asked*, *Off*, *Newer version*, or *Switched off* if Luma stopped
it. Click one to read it and to say when it may be used. Of a very long text the page shows only a
part, and "Open folder" leads to all of it.

- **When it fits, only when I say so, off.** With the first, every new chat is told the name and
  when to use it, and the model reads the rest when it needs it. Below the list stands how many
  tokens that takes. With the second, only you can start it. With "Off" nobody can, and `/name` does
  not work either. For a plugin you choose it for each skill or for all.
- **Open chats** can keep a thing as it was until Luma starts again, also after Off, Undo and
  Remove. If you do not trust a thing any more, remove it, quit Luma and start it again.
- **If Luma cannot write a new copy** just then, chats go on with the one from before. If that
  would give them more than you allow now, they go without the thing until a new copy is there.
  Luma says so and tries again every few minutes. What you had just switched on goes back to what
  it was.
- **Type `/`** at the start of a message and pick one, then write what you want. The model gets the
  text of the skill in front of your message, and under the answer stands which skill it used. Sent
  while an answer is running, such a message waits for its end. A job can begin with something you
  added too, but not with a skill you wrote. It remembers whose skill that was: if the name leads to
  another maker's later, the job does not start and says why. Open it and save it again if you want
  that one.
- **"... fits this."** stands in a line over the message box when one of your skills suits what you
  write. "Use", or Alt+U, puts its name in front of your words and sends nothing. The cross takes
  the line away, and after three times that skill is not offered any more. This PC goes by the words
  alone and asks no model, so it can be wrong. Settings, "Agents", has a switch for it, "Offer a
  skill when one fits", and brings back what you closed.
- **Two with the same name:** yours comes first. The added one has its plugin or maker before its
  name in the list, such as `writing-kit-draft`, and `/writing-kit:draft` always works too.
- **+ New skill** opens an empty one. Write it yourself, or say in a sentence what it should do and
  let a model write it. The model works in the background, can only read, and is on a plan if you
  have one. Nothing is saved before you press Save. If the model says no, no other model is asked.
- **Make a skill of it…** in the menu of a chat has that chat's model write down what was worked out
  there.
- **Edit** changes a skill you wrote. If another program changed it meanwhile, Save tells you and
  writes nothing.
- **Add from this PC…** takes a folder with a skill or a plugin, or a single text. You see the same
  page and the same checks as for something from the web, and nothing is used before you press
  **Add**.
- **In this folder, not used** has the skills a project brings along. **Take over…** adds one in the
  same way. What a project's own OMP plugins bring, skills and rules, stays out of chats too.
- **Make it mine,** on the page of an added skill, makes a copy that you can change. Only the text
  comes along, and the terms of its maker if there are any. The form says what stays behind and what
  is odd about the text. The copy may be used just as the one it began as, and Luma asks whether to
  switch the other one off.
- **"New since 24 Dec, not from Luma"** stands at a skill that another program put where your chats
  find it. In the `/` list it reads "New, not from Luma". Its page shows the whole text letter for
  letter, also what is usually hidden. Read it through, for models do what it says, and press **I
  know it**. After that Luma goes by the place of the file and does not notice later changes.
  Skills that come with OMP's plugins or packages are not marked.
- **Programs beside such a skill,** or beside one that you wrote, are not packed. A model may run
  them. It asks first, unless the chat has Full access.
- **Remove** puts a skill you wrote into the Windows recycle bin. For something you added, the kept
  file goes there too. If Windows does not take it, Luma deletes it at the next start, together
  with the copies. Skills of other programs can only be switched off.

The skills you write are in OMP's folder, `.omp\agent\skills`, so OMP in a terminal uses them too.
What you add from others, and what you switch here, counts only in Luma.

If your OMP settings leave plugins out (`disabledProviders: claude-plugins`), models do not find
what you added by themselves. `/name` still works, and the page says why.

On the phone, "Skills, plugins" lists what you added and the skills that OMP finds on this PC. You
can read both there, and of what you added also what to know about it and what the model found. The
skills that OMP finds you can switch too. "Use in a new chat" puts the name of something you added into the
box, and nothing is sent before you press send. What you added can only be made stricter there: used
only when you say so, switched off, a plugin without its helpers, or its programs packed again. That
counts for chats and agents that start from then on. Adding, allowing, switching on again and newer
versions are done on the PC, so a lost phone cannot open anything up.

### Make a plugin

**Make a plugin…** on this page packs skills and recipes of yours into one folder, for a friend or for
GitHub. In a narrow window it stands in the "…" menu. Luma only writes the folder and sends it
nowhere.

1. Give it a name and say in one line what it is for. Your own name can stay empty.
2. Tick what goes in. A recipe becomes a command, and what somebody types behind the command fills in
   its blanks. Recipes for swarms cannot go in.
3. If you tick "Others may use and change it", the MIT license is put in with your name. Without it,
   others may read the plugin, but you have not said that they may do more.
4. Click **Make it…** and pick a place. Luma makes a new folder there and never writes over one.

Luma leaves out files that hold keys, going by their names. It warns you if a text looks as if it
has a key in it or names your own folder on this PC. It does not find everything, so look through the
folder before you give it away.

Who gets the folder adds it with "Add from this PC…". If what is in it lies on GitHub, others paste its
address under Find. It has the form that Claude Code reads too. To change it later, edit the files in
the folder, or make it again in another place. MCP servers and helpers do not come along.

### Newer versions

When you open Yours, Luma looks for newer versions of what you added, at most once a day. Nothing
is loaded or changed by that. It does not look for things from a folder on this PC, nor for those
that Luma switched off.

- **"Newer version…"** shows what changes: new addresses, new helpers, programs that are packed
  again, and the lines that went and came. If a model reads for you, it reads the new version first,
  and Luma asks you if it has doubts.
- A newer version is never taken by itself, and it never gets more rights than the one before. If
  something in it is odd that was not before, its skills go back to "Only when I say so".
- **"Keep mine"** keeps yours and does not offer that version again. "Look for a newer version" in
  the "…" menu of the thing's page still finds it. For something from a folder on this PC the menu
  has "Read its folder again".
- **"Put the old one back"** in the same menu undoes a newer version. Luma keeps one version to go
  back to.
- If the repository has a new owner, Luma says so. If you take a version from them, models no
  longer pick its skills by themselves, and its helpers are off until you turn them on again.
- If something is no longer on GitHub, or its address leads to somebody else's repository now, the
  page says so. Yours still works.

### What leaves your PC when you look for skills

Luma loads something only when you ask for it. One thing it does by itself: when you open Yours, at
most once a day, it asks GitHub for newer versions. GitHub then sees which repositories you have
things from. What you have added works without internet.

- **skills.sh**, a list run by Vercel, gets the words you search for. Words that look like a key are
  not sent at all.
- **GitHub** gets the name of the repository when you open something or one of the lists.

Luma sends no account, no key and nothing about you or your PC. It calls itself "Luma". As with
any website, both see your internet address.

Each file is compared with the sum in GitHub's own list before you see it. If one does not fit,
nothing is taken. Loading only shows you a thing: nothing of it runs, and nothing is added until you
say so.

GitHub lets a PC without an account look 60 times an hour. When that is used up, Luma says when it
goes on and asks nothing until then. The things on the first page still open.

Luma does not load skills with more than 200 files, plugins with more than 1,000, or anything over
20 MB. It cannot open private repositories or other sites than GitHub and skills.sh. It does not use
the proxy that is set in Windows.

## Swarm with a lead model

Press "+ New swarm" on the Swarm page and say what you want.

1. The lead model looks at the folder and splits the goal between agents. It
   changes nothing yet.
2. The agents work at the same time in the one folder, each on the model its
   route names. An agent that needs another's result waits for it.
3. If an agent's model fails or has reached its limit, the route's fallback
   takes over once. An agent that needed a failed one is skipped. Luma remembers which model is
   used up and until when, for swarms, "+ Run agent" and the helpers of chats: the next ones start
   with the fallback right away, and the page says so. "Try again" on a card tries the model all the same.
4. When all have stopped, the lead checks that the parts fit, fixes what does
   not, and tells you what you have and what was not checked.

You pick the most agents it may use (2 to 32), the lead's route, and the access mode, which holds
for every agent. Once the swarm has ended you can pick another one for a single agent in its chat,
and that agent keeps it. Questions show up on the swarm's board, one at a time. How many work at
once, and what memory they take, stands under "A swarm in hand". If another swarm is at work in the
folder already, a line under the form says so, since both would change the same files.

A click on an agent opens its chat. You can write there once the swarm has ended. If you then start
that agent again, it first gives you your answer. "Stop all" stops everything. "Swarm it harder"
starts another swarm that knows what the last one did: say what is next, or leave the goal empty to
go after what is missing or weak.

To give a swarm a skill, begin the goal with its name, such as `/minutes Write up the meeting`, or
pick up to three under "With a skill…". The lead and all agents have them until the swarm ends, also
after a restart, and "Swarm it harder" keeps them. A goal you write on the phone and a recipe for a
swarm can begin with a name too. Commands of plugins only work in a chat.

If you switch a skill off meanwhile, no agent that starts afterwards gets it, and the swarm's page
says so. If a skill cannot be made ready later on, the swarm waits and says why. "Go on" tries
again; to go on without the skill, switch it off first. A goal that a model or another program sends
never takes up a skill.

"+ Run agent" is Luma's own way: one agent on one route, no lead. "What it may do" in its form
starts with reading and changing files; running commands has to be picked. Nobody is asked while it
works, so whatever goes further is refused. The tools of its MCP servers do work without asking,
unless you pick "Only read". The most there is to pick is set in Settings, Permissions. Such a run is
stopped after 10 minutes unless you change "Time limit" under "Agents and swarms", and what it changed until then
stays. Undo, the history and the IDA list do not cover it. The form says which model runs, who takes
over if it fails, and who pays. One that is paid by use never takes over from a plan, and nobody
does if you switch off "Use the second model" in Settings or if the model refuses. It needs an open
folder, and it thinks as hard as its route says unless you pick something else.

### When a plan cannot be used

If a route goes to one of your plans first, and that plan cannot be used now, its next model may be
paid by an API key. A swarm does not do that silently: Luma asks "Start on an API key?" first, and
your goal stays in its box. With "Show me the plan first" on, it asks only if that is so for the
lead, since the plan itself shows which agents would cost extra. The small box and recipes cannot
ask, so they say why and leave the start to the Swarm page.

### See the plan first

With "Show me the plan first" on, a swarm stops after the lead has planned
and waits for you. It is on from 4 agents up until you choose otherwise, and Luma remembers your
choice. You see one card per agent, in the order they can start, how many answers each account would
give, and what is left of its plan where that is known. Click a card to change its title, task,
route or what it waits for, or to take it out. "Put it back" brings back the last one you took out.
"Add an agent" puts in one more, up to 32.

"Plan again, but..." sends your words and the plan as it stands to the lead. If it finds no better
one, or refuses, yours is still there. A lead that refused is not asked again by itself. While it
plans, "Keep the old plan" stops it and gives you your plan back, also after a pause, a used-up plan
or a restart.

Nothing runs before you press Start, and the plan is kept when you quit Luma. If a route has lost
its model, its card turns red and the swarm cannot start until you pick another route. "End it" ends
the swarm for good, and asks first.

From the phone you can look at a plan, start or end it, plan again, keep the old plan, and change an
agent's task and route. Swarms started from other programs, by a job or by a chief do not stop for this.

### When a swarm is interrupted

Quit Luma while a swarm works, and it pauses. What its agents had written stays in the folder.
After the next start Luma asks above the message box whether to go on. Finished parts stay
finished. Parts that were under way begin again and look first at what is already in the folder.
Nothing goes on by itself after a start. **Not now** puts the question away; the swarm stays on the
Swarm page and can go on any time. **End it** ends it for good, after a question.

- **Pause** lets what runs finish and starts nothing new.
- A part that failed, or that you stopped, has **Try again** and **Try again with…** on its card.
  The parts that were skipped because of it run too. A lead that you stopped while it joined the
  parts has Try again as well.
- When a plan is used up, the other parts go on, and what waited for it begins 2 minutes after it
  is back. If nothing else can run, the swarm waits and says until when, if that is known. **Go on
  by itself then** has it go on 2 minutes after the plan is back, if that is within 24 hours, Luma
  is open and the PC is awake, and at most twice. With "Keep the PC awake" on, Luma keeps the PC awake for
  that. Or use the route's other model now; the button says "API key" if that costs extra. Chats can
  wait for their plan too, but forget it when you quit Luma.
- If a model does not say when it is back, the swarm tries it again after 15, 30 and 60 minutes
  while other parts still work. "Go on by itself" stays on until the time is known.
- If the folder is gone or does not answer, for example on a network drive, the swarm waits and goes
  on once it is there again. No agent loses its model over that.
- When a part begins again, the lead's last summary stays in sight, marked as from before the last
  round, until there is a new one.
- When a model refuses a part, no other model gets it. Leave it out or write that part yourself,
  also if the refusal is only found after the swarm ended. If its words were no refusal, press
  "Not a refusal" under the answer, and the part counts as done. A lead that refuses to join the
  parts ends the swarm; what the agents did is still there.
- **Settings, Agents and swarms, Save some of my plan** leaves 10, 20 or 40 % of each plan for you. Where Luma cannot
  see how much is left, the swarm goes on and says so. **Use it anyway** gives a swarm your part of
  the plans it waits for, each only until that plan starts over.

The phone has the same buttons for a swarm. A swarm with full access goes on from a phone only if
you allowed that on the PC.

### What a swarm changed

When a swarm is done, stopped or paused, its page lists the files that changed, their lines, and
which agent changed them. Click a file to see its lines. Explain starts a new chat that reads the
changes and tells you in plain words. A goal that the lead refused is left out of it.

Below the files stands how many commands the agents ran, with "Try it", see "What was really run".

Undo puts files back. You pick which ones. A file that you or another chat changed since stays
unless you tick it. You can undo the undo too. "unclear" means that a command changed the file, or
you did while the swarm worked, so look at those before you put them back.

If you rename or move a folder and then choose "Pick the folder" in one of its chats, its swarms and
what can be undone come along.

Luma copies the folder when a swarm starts to work and again when it stops. What you change while
it is stopped, paused or closed stays yours. Your own Git is never touched. Copies are kept as long
as the swarm is in the list, at most 14 days. "Clear history" deletes them, and after that nothing
of those swarms can be undone. The page shows how much space the copies of the folder take, and
Settings shows the total.

Not copied: the same files as after an answer, see "What an answer changed", and files outside the
folder. If an agent wrote such a file with its own tools, the page usually names it. What a command
did there is not known. A folder that is too big for copies gets none, and neither does any folder
if Git is not installed or the disk is too full. Luma says so before you start a swarm on the PC.

If Luma cannot look at the folder when a swarm stops, it says so and tries again every minute.

On the phone: open the swarm, then Changed files. Undo all asks once more before it does anything.

### Work in a copy

With "Work in a copy" on, a swarm or an agent of "+ Run agent" works in a separate copy of your
folder. Yours stays as it is until you decide. The switch is on the form for a new swarm, also on
the phone, and in "Run agent". An agent that only reads needs none.

When it is done or stopped, its page lists the changed files. Click one to see its lines.

- **Apply** shows what would happen to each file, and you pick which ones go into your folder. If
  you changed the same file meanwhile, both go together where they can. Where they cannot, your
  file stays unless you tick it. Either all you picked are applied or none, and you can undo it.
  What you leave out waits in the copy.
- **Discard** deletes the copy with all that is left in it. That cannot be undone.
- **Show in Explorer** opens the copy, to try things there first.

The copy has the files as they are when the work begins, also those you did not commit. It does not
have what Git ignores, such as installed packages, build output and `.env`, nor folders with their
own Git, links, and files over 20 MB. The agents are told what is missing. What they make of that
kind is not applied; the page names such files. The copy has no Git of its own, so agents make no
commits there.

It is a copy and not a wall: with "Full access" an agent could still write elsewhere if it does not
do as it is told. In "Ask" you see each command first.

A waiting copy stays until you apply or discard it, also when you press "Clear history". If nothing
was changed, it goes an hour after the swarm ended. When the copy is gone and you give that swarm
more to do, it works in your folder itself, and the page says so. Luma needs Git for this, and the
folder may have at most 20,000 files and 300 MB. The copies are in `.luma-copies` in your user
folder.

An agent of "Run agent" that works in a copy is listed under Swarms. "auto" takes the coding route
there.

## A swarm in hand

While a swarm works you can still steer it.

- **Tell it...** on an agent's card, or above its chat after **Look**, sends it your words. **Tell
  all...** sends them to the whole swarm. A running agent reads them before its next step; a command
  that runs is not stopped and goes on beside it. A waiting agent reads them when it starts, and the
  lead when it joins the parts. The page shows whether they arrived or came too late. What came
  too late stands in the dialog the next time you open it, so that you can send it again.
- An agent that has ended can start again with what you write, and the lead then joins the parts
  once more. An agent whose model refused gets only a new task in your own words. The old one is not
  sent again, and what you told that agent goes to no other model.
- If the agent moves on while you write, the dialog stays open and says what would happen now.
- Esc keeps what you typed in the dialogs of a swarm and in "+ Run agent", and it is there when you
  open them again. "Cancel" throws it away. Luma asks before it closes with such a text.
- A card turns amber when an agent goes in circles, fails again and again, is quiet for 5 minutes or
  sits in the same command for 15. You choose **Nudge**, **Look** or **Stop**. A quiet agent cannot
  be nudged, because its model reads nothing until it answers. Luma does nothing by itself.
- When two agents that do not wait for each other change the same files, the swarm says so. **Tell
  both** lets them know about all of those files at once. If another agent changes such a file
  later, only that one is told. Changes made by commands are not seen.
- **Notes between agents** (Settings, Agents and swarms; off by default) lets the agents of new swarms leave
  short facts for each other. The lead gets them at the end, and you can read them on the swarm's
  page.
- **Agents at once** (Settings, Agents and swarms) says how many work at the same time, 24 at most. Each is an
  OMP of its own and takes about 400 MB of memory. An open chat takes as much or more. With **As
  many as fit** Luma keeps 4 GB free and runs at most 6 agents of one maker.

The phone shows the same signs, the latest 30 notes and the start of what was said. It can tell,
nudge and stop agents. For a swarm with full access, telling and nudging have to be allowed on the
PC first.

## Chief

One chat that runs others. Turn on the Chief sign in the box of a new chat, and say what
you want. It can split the work, start chats and swarms in your folders, and bring you their
results. They stand in a list beside the chat (above it in a small window), each with its own stop
button. If you stop the chief, "Stop them too" stops the rest.

What it starts never gets more access than the chief has. Unless the chief has full access, you are
asked before each start and see the whole task; one yes can cover up to 5 more in the same folder. A
folder that is new to it is always asked about, also with full access. Questions of the chats it
started come to you, and the chief cannot answer them. From a phone you can say yes to a start with
full access only if you allowed that on the PC.

At most 6 work at once, and 20 start before you have to write again. Once 80 % of a plan is used, it
starts nothing more on it, and its swarms wait and ask you. A chat that is at work by then still
finishes its answer. It never takes a model that is paid by use unless you chose that model for the
chief. A swarm uses your routes. If one of them is paid by use, you are asked first and told so.

If a model refuses, it ends there. The chief may not ask again, and until you write to it, you see
every new start and every message to its other chats first.

After a restart nothing goes on by itself. Results that came in meanwhile wait above the box until
you press "Hand over".

You are told once, when the chief has all results and has answered. Its chats tell you only when
they ask something or fail. With "Work until…" on a chief, the check waits for that answer too, also
when the chief starts chats for what was still missing.

## Long list

One job, done for every item of a list by many agents. Paste 300 functions or files, say what to do
with one, and a table fills itself in.

- **Items:** one in each line, a table (CSV, pasted or from a file), or a pattern for files such as
  `src/**/*.cpp`. A list has 5,000 items at most. Items that are there twice are done once.
- **The job:** write `{{item}}` where the item belongs, or the name of a column. Then say what comes
  back for each: a text, a number, yes or no, or one of a few words.
- **Three first:** three items are done, then you see what they took and what the rest will take.
  Nothing more runs until you press "Do the other ...". IDA answers one question after another, so
  for functions you can also try 4 agents and compare.
- **The table:** sort it, search it, click a row to see its note and to open its chat. Correct an
  answer by typing over it; it then has a dot, and what you wrote stays, also when the row is done
  again.
- **Rows without an answer:** when the list is through, "Do them again" tries those once more. The
  menu can do the same with another model.
- **Change the job:** this makes a new list and keeps the old one. Only when no more than the first
  three were done does the new list take its place. Lists with the same name get a number, such as
  "(2)".
- **Pause and stop:** "Pause" lets the agents finish what they have, "Stop" ends them. Every row is
  saved as it comes. If that fails, Luma tells you and tries again every 30 seconds while it is
  open. After you quit Luma, the list waits until you press "Go on".
- **It waits by itself** when the plan is used up, when 80 % of the plan is used (you can change
  that), and after five failed answers of agents in a row. When the time is known at which the plan
  is back, you can let it go on by itself then, as long as Luma stays open and the PC is awake.
  Limits of a few minutes are waited out without asking you; the page says until when.
- **Refused stays refused:** what a model refuses is not asked again and not given to another model.
  An agent works on several items at a time, so a refusal can stand for all it had left. Fewer items
  for one agent makes that smaller.
- **What agents may do:** "Look only" reads and changes nothing. With "Ask first" their questions
  come under Needs you, and you are told of them. They are told never to change anything in IDA.
- **Take it with you:** save the table as CSV or JSON, to the Vault or as findings, or ask about it
  in a new chat. If you searched or filtered the table, CSV and JSON hold only the rows shown; the
  menu says so. For findings you choose which column is the name, the claim and the address. Rows
  that are findings already are not saved twice, and what you corrected is recorded as yours. Names
  and comments can go into IDA, see "Put into IDA".
- **Needs you** shows a list while it works or waits for you, whichever folder it is in.
- On the phone you can start the rest, pause, stop, go on, and do rows without an answer again. It
  rings when a list is done or waits for you.

There are never more agents than fit into the free memory. Lists are stored in `history.db` on this
PC. Keys that Luma recognizes are taken out before anything is saved, and the agents' chats are not
used as past records for other chats.

## Jobs

Luma can work while you are away. A job is a message or a swarm's goal that starts at a
set time, on the night list, when files change, when a program ends or when a program is updated.
Make one on the page Jobs, or pick "Tonight…" in the menu of a chat.

Jobs run while Luma is open, also when it is hidden next to the clock. They do not wake the PC. A
job of the night list that waits for its plan keeps the PC awake until the night is over, if "Stay
awake" is on. If a set time was missed, you are told, or the job starts late if you want that. Up to
three jobs work at the same time, and the others wait. One that still waited when you quit Luma
counts as missed, except one for changed files or an updated program, see below.

A job also waits while its chat is at work or its folder does not answer: up to an hour if it
repeats, else up to 24 hours. If its plan is full, one that repeats is skipped, and one for a single
time, for changed files, for the end of a program or for an update waits as long as that. One on the
night list is tried again in the same night, if its plan is back by then. The others go on
meanwhile. The page says what a job waits for. You can stop it there and on the phone, and you are
told if it did not start. "Run now" does not wait for its chat or its folder: it says at once what
is in the way. If three others are at work, it waits an hour at most.

A job may only read unless you give it more. It stops after an hour or when its plan is used to
80 %, and you can change both. A model that is paid by use needs your yes in the job, and the yes
holds only for the models it names. If the job comes to another such model later, it is switched off
and says which one. No agent of a job's swarm gets such a model without that yes either. A job that
goes on in a chat of yours needs it also for the models of your routes that are paid by use, because
helpers of that chat can take them. Full access needs your yes too, again each time you change what the job does. A job that a model refused is
switched off and not sent again. One that failed, or was stopped at its time limit, on three
different days is switched off too, and says why.

The night list runs from 23:30 to 08:00, one job after another. A question waits on Needs you while
the list goes on. After three failures in a row the rest stays for the next night. At 08:00 one
notice says how it went, also what was not started or is still at work. On the phone it opens the
chat that waits for you, or else the page Jobs.

A job for changed files starts once the folder was quiet for 30 seconds. You can name the files,
such as `*.log`, `Report 2026.docx` or `logs\*.log`. Only drives in this PC can be watched, and
changes made while Luma is closed are not noticed. If the job may change files, it does not notice
what changes while it works either, for that may be its own doing. Such a job, or one for an updated
program, runs 6 times a day at most. For what changes after that it runs the next day, and you are
told. It does the same if a run could not begin, also if you quit Luma in between.

A job that goes on in a chief's chat does not count as your own word there: the chief gets no new
starts from it. The job is at work until the chief has the results of what it started for it, and
until a "Work until…" check is through. Its limits count for those chats too, and end them.

Runs shows what the jobs did. It keeps the latest 2,000 runs, also those of a job that you removed.
If you write in the chat of an old run, that chat is in your list again. A job for a single time
leaves the page a day after it went well. If a run of the night list or of a job for a single time
was cut off, the next one is told so and looks first at what is already there. From your phone you
can run, stop and switch jobs on or off.

## Routes

A route says which model does one kind of task, such as Coding or Research, and which one takes over
if it fails.

A new Luma in this window mixes GPT and Claude: each route gets the newest model that suits it, and
the other maker's as its fallback. With only one of the two signed in, that one gets all routes
until you sign in to the other. With neither, routes say "No model chosen" until you pick one. If
Luma already had routes, for example from an older version, they stay, except the short model names
of older versions (`sonnet`, `opus`, `flash`, ...): Luma clears those, and the route says "No model
chosen". "Mix GPT + Claude" on the Routing page replaces the models of all built-in routes; your own
stay.

What you typed for a route is still there when you close the form with Esc and open it again.
"Cancel" throws it away.

### Plans and API keys

**Settings, API keys** lists every key OMP could use, with a switch for each. A key that is off is
not used by anything Luma starts: chats, swarms, helpers, searches, pictures or small jobs, also
not when a plan's sign-in fails. You can also decide about a provider before you have a key for it.

- **How a key starts:** one that you typed in, or that is in OMP's `models.yml`, is on, unless you
  have a plan at the same maker beside it. Some plans come with a key of their own, such as GitHub
  Copilot or Z.AI; that one is on. A key that is only in Windows or in a `.env` file is off.
- **If you sign in to a plan later,** Luma turns the key of the same maker off and tells you. It
  stays off when you sign out. What you switched yourself stays.
- **Servers of your own:** Ollama, LM Studio, llama.cpp, vLLM and the like need no switch while they
  run on this PC or in your own network. A server under a name of your own has one, also if it is
  near.
- **If you turn a key off while an answer is being written,** only what the model is writing at that
  moment is finished. If the answer needs another step after that, for example after a command, it
  ends there with an error.
- **If Luma cannot make sure** that your OMP keeps to this, it does not start OMP, says so, and
  tries again by itself.
- **If something other than you changes the list,** such as a command that a chat ran, Luma puts it
  back and tells you. If the list gets damaged, all keys are off until you turn them on again.

This does not cover OMP in a terminal and other programs. A command that a chat runs can still read
a key from a file by itself. While a key is off, commands and MCP servers do not get it from Windows
either, except keys that other programs need too, such as those of Amazon, Cloudflare and Hugging
Face. Keys that you gave OMP's memory or voice in its own settings are not in the list. OMP also
still asks providers which models they have and what is left of your limits, and can send a key
along for that, also one that is off. No model answers then.

**The mark "(API key)"** stands at an account that is paid by use. It also stands at one that OMP
only found a key for on this PC, in Windows' environment or in a `.env` file, because Luma cannot
see what it costs. If you have both a sign-in and a key at the same maker, it stands there as long
as the key is on, because OMP may use the key when the sign-in fails, and one in `models.yml` even
before the plan.

**Which accounts a chat gets:** your plans, its own account, and those that your routes or OMP's own
settings name. Any other that is paid by use stays out of it, and of any other that has both a plan
and a key, only the plan goes along. If you pick a model of an account that the chat did not have
yet, Luma starts its OMP again. An account paid by use then stays with the chat until its OMP
starts anew, also if you go back to a plan. Jobs in a chat of their own, long lists, a chief's
chats, the members of a swarm and what comes in from other programs without "Models paid by use" get no account paid by use but
their own.

By itself Luma never puts a route on a key. "Mix GPT + Claude" does if you press it and have Claude
only by key, and says so before. If a maker has both a plan and a key of yours, the plan goes first:

- A route on the key moves to the plan if the plan has the same model. You are told when that
  happens. To use the key anyway, pick it in the route, if that key is on in Settings; the route
  then stays on it. A model that only the key has stays there too.
- A route whose other model is from an account that is not signed in cannot be moved,
  because Luma does not save such a route. You are told about that as well.
- A route on a plan does not go to the key by itself when you sign out of the plan. It
  runs on its fallback, and the Routing page says which account is missing.
- Chats use the plan too, also older ones that were on the key. To use the key in a chat, if it is
  on in Settings, pick the model under the maker's name in the list of models, or press "Try with
  ... (API key)" when the plan fails, for example because it is used up. That chat then stays on it.
  New chats start on the plan again.
- An import follows this as well. A route that has the same models in the file as here
  keeps its account.
- Small jobs that OMP does by itself, such as naming a chat, take the plan first, and so does its
  tool for pictures if you have switched that on. If you set `modelProviderOrder` or an `image` role
  in OMP, that counts instead. If you only have a key that can make pictures, name its model in that
  role. One case is left to OMP: such a job prefers an account you have used for the same model
  before.

This covers ChatGPT and OpenAI, Google AI Ultra or Antigravity and Gemini, Muse Code
and Meta, OpenCode Go and Zen, Kimi Code and Moonshot, and the plans of xAI, MiniMax,
Fireworks, Xiaomi and CoralBricks. Claude's plan and key are one account in OMP, and
OMP takes the plan first by itself. If your key is in the variable `OPENCODE_API_KEY` or
`XAI_API_KEY`, OMP lists the plan for it as well. Luma then only counts a plan you have
signed in to.

### Cyber access

OpenAI and Anthropic let approved people do security work with fewer interruptions, on some of their
models. Wherever you pick a model, Luma marks those your account has this on: "Daybreak Blue" for
ChatGPT, "CVP: Defense Access" for Claude. The model below the message box says "Daybreak" or "CVP".
Its list also finds them if you search for "daybreak" or "cvp".

- **ChatGPT:** Luma asks OMP once each time it starts, and when you press "Refresh catalog". OMP
  asks for Daybreak Blue by itself on these models. OpenAI may use what is said there to improve its
  models. To go without it, turn off `providers.openai-codex.daybreak` in OMP's settings.
- **Claude:** Claude tells only its own apps what you were approved for. So choose it once on the
  Providers page, on the card of Claude, next to "Cyber access". Luma then marks Mythos from 5.1,
  Opus from 4.6 and Sonnet from 5 on. This changes only what you see, not what Claude allows. It is
  for your plan; Claude paid by API key is another account, and gets no mark.

Luma never picks or changes a model because of this.

## MCP servers

An MCP server gives models more tools. The page **MCPs** lists yours. Chats get the servers that
are on. One that is open takes what you change here with its next message.

- **Add one:** "Catalog" has 40 known ones, with a search. "+ Custom MCP" takes any other, by its web
  address (HTTP) or as a program that is started (Stdio). "Scan local" takes over the servers that stand in OMP's
  `mcp.json`.
- **What is in the Catalog** was looked through for anything harmful, which is no promise that it is safe.
  Those that run on this PC stay at the version that was looked at, with all they need, until a newer
  Luma brings another one: then the Catalog says "Update". Those on the web can change at any time.
  Where a server reports how it is used, that is off. "Third party" means that it was not made by the
  company or program it works with.
- **"Needs uv"** is on servers written in Python. Install it with `winget install astral-sh.uv` and
  start Luma again.
- **A key for a server on the web** goes into `BEARER_TOKEN`.
- **Each row** has a switch, "Tools" (which of them only look, see "What runs unasked"), "Edit",
  "Probe" (whether it answers) and "Delete".
- **"Restart servers"** has each open chat stop its servers and start them again with its next message.
  Use it when one crashed, or when you opened IDA or x64dbg only after the chat began.
- **"Sync all"** also writes the servers that are on into OMP's `mcp.json`, for every other OMP on
  this PC. It leaves other servers there as they are and takes nothing out.
- **A server in OMP's own file,** `.omp\agent\mcp.json`, stays there also when you switch it off or
  delete it here. Your chats keep loading that copy until you take it out of the file.
- **Secrets** you type here are kept as plain text, see "Where your data is".

What you typed in the form is still there when you close it with Esc and open it again. "Cancel"
throws it away. Keys are not kept; type them again.

## Usage

What your chats and swarms used today, in 7 days, in 30 days or in all: answers, new, cached and
written tokens, and how many answers were refused. The bars show which model, account, folder, chat
or swarm took the most. Click a folder, a chat or a swarm to open it, or a model or an account to
see only that. The numbers come from the history on this PC. What you deleted is not in them, and
neither are chats you brought in from other programs.

The list of models says what is left of each plan and when it is back, as far as the provider tells
OMP. Luma asks OMP for them when it starts, every 5 minutes, and sooner after a chat or while the
Usage page is open; OMP may answer with numbers that are a few minutes old. One older than 15 minutes
has its age beside it, and a limit that started over since it was read is left out. Of several accounts of one provider, the one with the most left counts. When a limit is 85 %
used, Luma tells you once and says whose it is, if notices are set to All. Luma never switches
accounts by itself.

*Speed and errors* shows how fast each model answered in the last 24 hours and how often it failed,
as OMP counts it. That includes what OMP did outside Luma.

On the phone, Usage shows the same sums, without the addresses of your accounts.

## Refusals

Luma looks at every answer, also those of swarms, and keeps the ones in which a model turned
something down. The Refusals page shows them, with how often each model does it. Runs of
"+ Run agent" are not in it.

- **How it knows:** the model's service says so (certain), or the answer is worded like a refusal. A
  guess says "Maybe a refusal" and counts only once you say that it is one. Other pages say "may
  have refused" until then. An answer that only says what is missing or broken is none. An agent
  that only looked around before it refused counts as refused.
- **Cyber or everything:** the page starts with security work. "Everything" has the rest too. If the
  service says why it stopped an answer, that is the kind you see: Cyber, Cryptanalysis, Biology, AI
  development, Hidden reasoning or Other harm, as Anthropic tells them apart. Else Luma looks for the
  words of security work in the request.
- **Artex:** what a plan's model refuses in a test of Luma's own Artex is here too, once for each test
  and model. Luma keeps the name of the test and the answer, not the rest of what Artex asked. It does
  not count in how often a model refuses. With an API key, Luma does not see the answers.
- **Your verdict:** say under the answer or on the page whether it was wrongly or rightly refused,
  or no refusal at all, and why. "Not a refusal" also lets that part of a swarm, or those items of a
  long list, be done again when you ask for it. What a maker's service stopped stays stopped. On the
  Vault page, under "Messages", "Was refused" adds one that Luma did not notice.
- **It goes to no other model:** not when that one searches the history or asks for the message by
  its number, and not with an old chat. This stays so if you take it off this page with "Remove".
  Only "Not a refusal" frees it.
- **How often:** it counts the security requests that were answered too, so it says "6 of 81".
  Rate limits, lost connections and sign-ins do not count. Under 10 requests the number is gray.
- **Report:** copies a text for the model's maker, with the request ID if the service gave one.
- **Export data set…** writes a folder with `data.jsonl`, `rates.json` and a `README.md` that
  explains them, in the form Hugging Face reads. It has what the page shows. Known forms of keys,
  your account's folder and name, the computer's name, mail and network addresses are taken out.
  Read it through before you share it.

All of it stays in `history.db` on this PC. Luma sends nothing, and it does not reword or resend
what was refused.

## Disassembler

**Reversing** in the sidebar has four tabs: Code, Disassembler, Findings and IDA changes. It opens
the one you had last.

Disassembler lists the programs and databases in the open folder, and says which program takes them
apart: IDA, Ghidra or Binary Ninja. "+ Reverse with OMP" opens the form for an agent, filled in for
the file in the field, or without a task if the field is empty. "Launch agent" starts it, and it
works in the background on the Swarm page. What it may do is picked in that form. With "Only read"
it does not see the program's functions. With "Read and change files" it can take apart only the one
file you started it for, with "Everything" others too. A database is not copied for that: IDA or
Binary Ninja works on the file itself and saves into it, so close it there first.

You can also ask about a program in a chat. What a chat may do with it stands under "Access modes".
IDA needs its Python package: `pip install ida-domain` in PowerShell, with Python 3.11 or newer.

A whole drive, your own user folder or one around it, and a folder on another computer are only
searched when you click, unless the folder has its own Vault.

## Code

**Reversing > Code** is for reading a program yourself. Pick an IDA database or a program, and Luma
shows its functions, their pseudocode or assembly, and what uses them. Your own IDA does the work in
the background, without its window. It needs IDA Pro 9.0 or newer and the Python that IDA is set to
use, but no Python package. Without IDA's decompiler you get the assembly.

- **Finding:** type parts of a name, in any order, or an address such as `0x140001230` or an offset
  such as `+0x1230`. Enter opens the first match. Functions of 16 bytes or less are hidden until you
  click "Show them", for most only jump to another one.
- **Reading:** click a name to go there. The name of something that is no function shows its uses.
  Notes and variables at the top are folded; click to see them.
- **Uses:** all places that use a function, by the function they are in, with a filter. A click opens
  the first of them, the arrow shows each.
- **Keys**, once you have clicked into the code: X shows the uses of what the pointer is on, Esc goes
  back, Alt+Right forward, G goes to the search field, A changes between pseudocode and assembly, Q
  opens the questions. A right click offers names and addresses to copy.

**Ask** opens a column for questions about what is on screen. The model you pick at its foot gets the
code with your question, who uses it, what it uses and the types of its variables; go to another
function and ask on, and it gets that one too. It can also read other functions of this program, look
up uses and search names, at most 15 times for a question, but it has no other tool: no files, no
web, no servers, and it changes nothing. Names and addresses in its answers can be clicked. "Go on in Chats" makes it a chat like any
other, "Start over" and closing the program end it. What you ask about goes to the service of that
model, as in every chat, so think of that with a program that you may not pass on.

It only reads. Names, comments and types are changed in IDA, and "Open in IDA" opens the file there.
A database shows what was saved in it last, so save in IDA first, then close it here and read it
again. What IDA unpacks lies in a folder of Luma's own and goes when you close the program. That
takes about as much room on the disk as the database itself, and another time as much if it lies on
another drive. A program without a database is copied and taken apart once; the result is kept for
14 days after you last read it.

IDA can now and then open a database wrongly: calls then show the names of other functions. Luma
compares the calls of an x86 program with its bytes, and says so instead of showing it. Open the
file again then.

## Findings

What your chats find out about programs is kept in one book per folder: functions, globals,
structures, fields, constants, strings, behavior, and dead ends. Models are told to look there first
and to write down what they find, with what shows it. They do not ask you before they do, for it
changes nothing but the book.

- **Guess, checked, wrong.** What a model writes is a guess. You say whether it is right, or press
  **Have it checked**: a model of another maker looks into the program in the background and changes
  nothing. If it finds a mistake, the finding is marked as doubted, and you decide. If it refuses,
  no other model is asked.
- **Your word stands.** What you decided, put right or kept from an answer is never written over by
  a model. If you change the text or the address of a finding that a model checked, it is a guess
  again.
- **Places.** An address is kept as its distance from the image base, such as `demo.exe+0x1A2B30`,
  together with the build it was seen in. An address without its image base is kept too, but models
  are not given it. Findings about an older build are grey, and their addresses are never moved to a
  newer one. "Show in IDA" goes to the place, see there.
- **The checksum of the build** is what tells two builds apart for sure. If a model saves a finding
  without it, Luma adds that of the program which the chat works on in IDA, and tells the model. It
  needs the plugin at "IDA" under Settings, Other programs. If it could be more than one program, nothing is added.
- **Keep as a finding...** in the menu of an answer fills in the form for you. **+ New finding**
  opens an empty one. If you click beside the form by mistake, what you typed is still there when
  you open it again, until you close Luma, which asks first.
- **Files** saves what the list is set to show as JSON, CSV or Markdown, puts it into IDA, and
  imports JSON.
  Everything that is imported is a guess. What the file calls wrong is marked as doubted, with its
  reason, also if you have that finding already. What you checked yourself stays as it is. Read a
  file through before you share it.
- Findings about a program are shared by all folders that have some about the same program. Deleting
  a chat keeps its findings.
- On the phone you can search them and say what is right or wrong.

They are stored in `history.db` on this PC. Keys that Luma recognizes are taken out before anything
is saved. Nothing of it goes into your IDA database unless you do that yourself, see "Put into IDA".

## IDA changes

Only one agent at a time changes an IDA database. The others wait until its answer ends, up to a
minute, and a line in the waiting chat says who has the database. If it takes longer, the agent is
told to look around and try again. Looking is always free. This holds in every access mode, for
swarms and for helpers.

The page **IDA changes** lists what agents of the open folder set in IDA: names, comments, types,
bytes and scripts, each with its address, offset, database, agent and chat. What you had Luma put
there is on it too. Filter it, search it, copy an address, open the chat that did it, or save it as
a table (CSV). New changes show up after a few seconds.

- It works with `ida-pro-mcp`. Connect it on the page MCPs.
- What you change in IDA yourself, or with other programs, is not listed and not held back.
- What a script changed is known only with Luma's plugin in IDA. Without it the list shows the script.
- **Not known** means that IDA gave no answer, for example because you pressed Stop. The change may
  have been made, so look in IDA.
- Luma does not back up a database, and it cannot take back everything (see below). Before a chat
  goes over 50 changes in one database, the question reminds you once to make a backup. A single call with
  more than 50 changes always asks, with that reminder, even if you approved the tool for good.
  Smaller calls of such a tool, and all calls in Full access, come without a question, so make a
  backup before you start.
- If Luma cannot write into its own folder, changes in IDA go on, but agents no longer take turns
  and some changes are missing in the list. You are told once in each chat.

### Take back in IDA

With Luma's plugin in IDA (see "Put into IDA"), Luma also knows what stood there before. An open
change shows it above what was set. If you have the plugin from an older Luma, press Update
under Settings, Other programs, and start IDA again once.

**Take back…** is at the top of the page IDA changes, on an open change, and in the menu of a chat. At
the top it takes all that the page shows, so filter first: one chat, one agent, the last hour. A list
comes first, with what stands there now and what comes back. Nothing changes before you press the
button below it.

- **Declarations** are shown with `f` in place of the function's name, so that a new name does not
  look like another type.
- **Ticked** is what still stands there as the agent set it. Not ticked is what you or somebody else
  changed since, and what changed while a script ran beside something else. If you tick such a line,
  that newer work goes.
- **Names, comments, declarations of functions and patched bytes** can come back. The types of data,
  structures, enums, variables inside functions, comments in decompiled code, and functions that were
  made or removed cannot.
- Luma knows only what changed while the plugin was in that IDA. What it does not know is counted
  below the list.
- It writes only into the same database, with the same program and image base. Save in IDA afterwards.
- **"Undo that"** brings the agent's work back. All you took back is on the page as well, as your own
  change, and can be taken back from there later.
- The model is not told. Tell it, or it goes on with its names.

## Put into IDA

What a long list or your findings brought can go into the database that is open in IDA: names, and
what was found out as comments. "Put into IDA…" is in the menu of a list, under a finding, and under
Files on the page Findings. No model takes part.

Luma needs a small plugin in IDA for this. Install it in the dialog or under Settings, Other programs, then
start IDA again once. It sets only what you ticked, runs nothing else, and never saves.

- **You see each place first:** what it is called now, what it will be called, and why. What you
  tick goes in. Not ticked by themselves are guesses, places where you or another program gave a
  name, and comments that you put there with Luma. If a comment would be replaced, the line says
  so. One that neither Luma nor an agent wrote stays.
- **The right database:** before it writes, the plugin compares the database, the checksum of its
  program and the image base once more. A place that changed after you looked is left alone.
  Findings about another program or another build cannot be ticked. Those that do not say which
  build they are from are not ticked by themselves. A list does not say which program it is about.
  If too few of its addresses begin a function, or its agents worked in another database, Luma
  asks you first.
- **Saving is up to you.** Before more than 50 places change, Luma asks you to save in IDA, unless
  you just did. Save again afterwards, with Ctrl+W: until then the names are only in the open
  window.
- **"Undo that",** at the end of the dialog, puts back what was there. Later "Take back…" on the page
  IDA changes does the same.
- **Taking turns:** while Luma writes, agents wait with their changes in IDA. While an agent
  changes a database, you wait.
- **With the keyboard,** the arrows go from place to place, and Space ticks one.

## Show in IDA

Addresses and names of functions are links in answers that are done and in the texts of findings.
Findings, IDA changes and rows of long lists have a button "Show in IDA". A click brings your open
IDA window to that place. For this, install the plugin at "IDA" under Settings, Other programs, or press
"Update" there if you have it already, and start IDA again once.

- **Luma never starts IDA.** If the program is not open there, it says so. If IDA is busy, it says
  that and takes the request back, so that IDA does not jump later while you work.
- **Which window:** the one with the same program, told by its checksum. A chat can be about several
  programs, and each address then goes to the one it lies in. If Luma cannot tell, or only another
  build is open, it asks you and remembers the answer. When it goes by your answer it says "as you
  picked", and "Pick another" changes it.
- **Another build:** if a chat is about another build, but a name in it is known in the open one
  too, Luma shows it there and says so.
- **What is a link:** a name such as `sub_140001230`, or `demo.exe+0x1A2B30` if Luma knows that
  program from IDA or a finding. A long number is one if it lies in a program that you had open in
  IDA. A short number also needs a finding or a change at that address, or a word like "function"
  before it. Other names are links if a finding has them with their place, or if a chat set them in
  IDA.
- **IDA changes** know only the file of the database. If Luma saw another build at that place
  before, it asks. If it never saw the old one, it cannot know.

**`@ida`** in a message is the place where your cursor stands in IDA when you press Send, also if
the message has to wait. The model gets the address, the function, the line and the program, not the
code. A line above the box shows the place. With several IDA windows, the one you used last counts.
If none is open, the message is not sent and Luma says why. From the phone it is the cursor in IDA
on your PC; links are not on the phone yet.

## Artex

[Artex](https://github.com/BaaRai/ARTEX) is a free program whose AI agents look for weak spots in
websites and servers. **More > Artex** sets it up, runs it, and shows its tests and findings.

- **Set up Artex** takes a minute or two with a fast connection. It loads about 2.3 GB and takes
  about 9 GB of your disk. If Windows has no Linux part (WSL) yet, Luma offers to add it: Windows
  asks you for permission, and then the PC needs a restart.
- **Model:** pick one of the plans you are signed in to, such as Claude or ChatGPT, or use an API
  key from Anthropic, OpenAI, or another provider with an address that works like OpenAI's, such as
  OpenRouter. A test can take many calls: it uses up the limits of your plan, or costs money on a
  key. Set a limit at the provider of a key. On a plan, your sign-in stays in Luma's OMP. Artex only
  gets the answers, and never goes over to a key. An Artex elsewhere needs a key.
  Some models refuse security tests, even of your own things, and the test then says "Failed". Luma
  says so above the tests, and on the page [Refusals](#refusals) if the model runs on a plan.
- **After a refusal:** Artex would ask again by itself, and a provider can block your account for that.
  So at the first refusal of a plan's
  model, Luma cuts Artex off from that model and pauses tests that still run. The
  refused test itself mostly says "Failed". The cutoff lasts, also after a restart of
  Luma, until you pick a model or press "Allow it again". A refusal that Luma does not recognize, such
  as an empty answer, cuts nothing off. With an API key Luma does not see the answers, so there is no
  cutoff.
- **May be tested:** add the addresses that are yours, or that you have written permission to test.
  A test stays within the addresses you pick for it. `shop.example.com` does not allow `example.com`.
- **Artex asks me first** is on at the start: before a risky step you answer on this page or under
  "Needs you". Off, Artex says yes by itself. Either way it stays within your addresses.
- **Live** shows the test that you pick on the left. **3D Network** has its planner, workers, findings
  and your chat: click one to see its steps and its questions. **Feed** is the same as a list. Click a
  step for all that it did and what came back.
- **Tell Artex something** at the bottom of a test, such as what to leave alone. **Pause** halts the
  test, and **Go on** resumes it. Artex has no way to end a test early.
- **More**, next to Pause, adds a goal, gives the test an hour more or removes its time limit, which you
  can set for a new test. A test that does not run can be archived or deleted there. An archived one is
  packed small, and comes back from "Archived" under the list of tests.
- **Always allow**, when Artex asks you about a simple command, makes a rule for all that begins the same.
  It is only there when the question came from "A model decides the rest". A rule of yours that
  asks, or a new address, is always asked about again. **Approvals** has all that a test asked, and who answered.
- **Findings** has what the test found, the worst first, with its proof and report beside it. "Fix in a
  chat" puts it into a new message. "Test again" has Artex check whether it is still there, and marks
  it as fixed if not. "Dig deeper" sets one more worker on it. "Mark as" is your own verdict.
  "All findings" under the list of tests has those of every test.
- **Report** is what Artex writes from the findings. Save it as a file, or have all of it fixed in a
  chat. Pictures and links in it stay plain text, for a tested site could have put them there.
- **Map** draws what the test learned, tried and found, from left to right. Drag to move it, and click
  a box for all of it.
- **Files** has what the agents wrote down. Look at it as text, or save it.
- **Target** has the goals of the test, which you can change, the sign-ins that the agents may use, and what they found there, such as addresses
  and services. Use accounts made for testing, not your own.
- **Traffic** lists the requests that the agents sent, and the answers. "Used as proof" shows those
  that a finding rests on. Click one and then "Send again..." to send it once more, also changed, to the
  same server. "Save..." writes the list as a HAR file, in which passwords and cookies may stand.
- **Log** is what Artex notes about its own work, such as why a worker stopped.
- **Settings > Artex** has the rest. The button "Settings" on the page goes there:
  - *General:* the model, how many workers and tests run at once, the pace, and "May be tested".
  - *Agents:* their instructions, limits, MCPs and skills. You can add agents of your own.
  - *Rules:* what Artex always refuses, allows, or asks you about. The first rule that fits counts.
  - *Traffic:* changes that Artex makes on the way to requests or answers, such as a header that each
    request gets. They count for every test, and cannot send a request to another server. A new one is
    off until you switch it on. Artex's own scripts for this are not in Luma.
  - *Skills, MCPs, Tools:* what the agents can use. They are apart from those of your chats.
  - *Notices:* Artex can write to you by email, Slack and others. What a test finds then leaves your PC.
- **Stop Artex**, at the end of General, ends it, and so does closing Luma. Tests and findings are kept.
- **Remove...** deletes it with all its tests, findings and its key, and gives the disk space back.

Artex runs in a small Linux of its own that does not see your Windows drives, and its agents run in
closed-off containers within that. Luma starts no test if that protection is missing. If you
already run an Artex on a server, "I have one elsewhere" connects to it instead.

## From your phone

Most of Luma, from your phone's browser. It is off until you switch it on in Settings
under "Phone".

- **It works like an app:** draw a page to the right to go back, pull a sheet down to close it. Draw a
  chat of the list to the left, or rest a finger on it, for Pin, Set aside and Remove. What needs you
  stands at the top of the chats with its buttons. The round button at the bottom starts a chat, a
  swarm or a document, whichever page you are on. The arrow in a long chat leads to its end.
- **At the box:** the model and the access. Photos, "Plan first", fast mode and the effort are behind
  the plus; what is not as usual shows beside the access.
- **Chats:** start one in any folder Luma knows, write, add photos, stop an answer, say yes
  or no to what a model asks. Change the model, effort and access mode. See each step, in plain
  words and with its real command, and the changed files with their differences, undo them, quote or reply to words you highlight,
  ask on the side, try again with the same or another model, rename, pin, make room and remove.
  Chats that were cut off when Luma ended stand at the top. "2 more" above a chat says how many
  others ask you something, and a touch goes to the next one.
- **Swarms:** start one, watch its agents, read their chats and the result, stop one or all.
- **Vault and notes:** read, search, write, delete.
- **What you asked** in a chat is a list behind its three dots.
- **Search:** the sign at the top of the chats finds them by name and by what was said, also those
  that are too old for the list, which holds 200.
- **Under More:** Needs you, Notes, Usage, Routing, Providers, MCPs, Disassembler, Work until,
  Findings, IDA changes, Jobs, Long lists, Recipes, Shelf, "Skills, plugins" and Settings. Needs you
  is the same list as on the PC, with your answers and "Mark as seen". Settings has those for
  agents, notices and power, and Disassembler the files that are open. What else is different on the
  phone stands in the sections of these pages.

You need [Tailscale](https://tailscale.com/download) on this PC and on the phone, signed in with the
same account, and HTTPS certificates switched on in its admin console. Settings says what is
missing. Then press "Let a phone in", point the phone's camera at the square, and say yes on the PC
if both show the same number.

**On the home screen:** in Safari press Share, then "Add to Home Screen". It then opens without the
browser around it. The address stays
the same, also after a restart of Luma or the PC, unless you rename the PC in Tailscale or
another program takes the port meanwhile.

**After a restart of the PC** Luma has to run again before the phone reaches it. "Start Luma
with Windows", in the same part of Settings, does that once you have signed in to Windows.

- **Who can reach it:** only devices in your Tailscale network. Luma listens on this PC
  alone (127.0.0.1), and Tailscale brings the phone there. Luma never makes it public. If
  you make its address public with Tailscale's Funnel, visitors from outside are refused,
  and Luma makes the address private again.
- **Who gets in:** only phones you said yes to, until you remove them in Settings or they
  stay away for 30 days. Removing one cuts it off at once. The code works once, for 5
  minutes, and is gone after 5 wrong tries. Ten phones can be in. An eleventh takes the place of
  the one that was away the longest, and the question on the PC says which, and since when.
- **What a phone cannot do:** sign in, see or type keys, turn an API key on (it can turn one off),
  give Full access (unless you allow it with "Full access from a phone"), open other folders or
  files, add or edit MCPs (it can switch them on and off, and test them), give OMP's own commands
  such as `/init` (a skill with `/name` works), or let another phone in.
- **What it can do all the same:** answer what a model asks. In Ask that means approving each
  command, and the opening of a file with keys. In a chat that already has Full access, commands
  run unasked, and only files with keys are still asked about. So it can do nearly anything on
  this PC that you can. Treat a phone you let in like a key to this PC.
- **What is kept:** `window.json` and its copy hold each phone's name, when it was last here, and a
  fingerprint of its key, not the key. With notices on, it also holds the address and the keys
  that the phone's browser made for them. The phone keeps Luma's empty page, so that it
  opens at once and says so when the PC is away. It keeps no chats, only what you are still
  writing there. It is in the page until you close it. While the page is out of sight, it also
  leaves a copy on the phone. The next page you open there takes that over, within a day; a copy
  that is older is deleted when Luma is opened there again. Removing the phone deletes both, also
  the next time Luma is opened there.
- **Tailscale's settings:** Luma's address there, on port 443, or 8443 or 10000 if something
  else is on 443, exists only while Luma runs, and goes with it, also after a crash.
- **Other pages on the same address:** a browser gives a PC's cookies to all its ports. If you
  serve pages of somebody else from this PC through Tailscale, they see the phone's key.
- **Limits:** Luma has to run, with or without its window, and the PC has to be awake. While phone
  access is on, Windows does not put the PC to sleep by itself, also with "Keep the PC awake" off. It still
  sleeps when you tell it to, when you close the lid of a laptop, and on many laptops a few minutes
  after the usual time when on battery. The screen may go dark. When a message may have been lost on
  the way, sending it again within 10 minutes does not make it arrive twice.

### Notices on the phone

On the phone, under More, "Notify me": Off, only when a model asks you something or when what you
set aside is back, or also when a chat or a swarm is done or failed. They come while Luma runs on
the PC, also when its page is closed or the phone is locked. On an iPhone, put Luma on the home
screen first (Share, "Add to Home Screen") and open it from there: Apple allows notices only to such
pages.

- **Who carries them:** the maker of the phone's browser, so Apple for an iPhone, Google for
  Chrome, Mozilla for Firefox. The PC sends them there over the internet, not through Tailscale.
- **What they say:** the name of the chat or the goal of the swarm, and one line such as "It needs
  your answer." or "Checked: 1 met, 2 missing." The PC encrypts this, and only that phone can read
  it. The carrier sees your internet address, which phone it is for, when it was sent and how long
  it is, nothing else. A locked phone shows it on its screen unless you tell the phone not to.
- **When none comes:** while the chat is open in front of you, on the phone or on the PC, and if
  you answered in the meantime. A question that you leave there without an answer still comes,
  soon after you put the phone away or two minutes after you last touched the PC. A notice goes
  away from the phone once Luma is opened there and the matter is over; the phone does not let
  the PC take it back before. If the PC has no connection, Luma tries again for 12 hours, as long
  as the matter is open. When it is not sure whether a notice arrived, it sends it four times at
  most.
- **If they stop:** open Luma on the phone once. If that does not help, use "Send a test" there;
  it says what is wrong, and so does Settings on the PC.

## Ask from any program

Switch it on in Settings, under Shortcuts, at "Ask from anywhere". Then Ctrl+Alt+Space opens a small
box over whatever you are in, and Ctrl+Alt+S opens it with a picture of that window. Both keys can
be changed. While this is on, other programs do not get these two keys. Luma has to be running, but
its window may be closed to the sign next to the clock.

Type or talk, and press Enter. The answer appears in the box, or close it and read it in Luma
later.

- Tab goes on in your last chat, or back to a new one.
- Ctrl+Enter starts a swarm. It uses the models of your routes, not the one picked in the box, and the
  box says which one leads. A swarm takes no pictures.
- Ctrl+J takes everything over to the big window.
- Esc closes the box and keeps your text.

A new chat from the box can only read, unless you choose "Ask". Full access is given in the big
window only. If a model needs your answer, or a message could not go out, the box says so, and you
go on in Luma.

You see the picture before it is sent, and you can take it out. The title and program of the window
go along as a line that you can leave out too. Windows makes the picture: Luma does not click or
type in other programs. Some programs only give a black picture, and Luma does not try to
get around that.

Common password managers, and windows with words such as "Sign in", "Login" or "Password" in their
title, are not pictured. Luma goes by the name of the program and the title of the window, so it
cannot know every one. You can add your own to that list in the same place, and look at each picture
before you send it.

## Talking instead of typing

Press the microphone left of Send, or Ctrl+Shift+D, and talk. What was understood shows
above the message box. Press again and the words go into the box, where the cursor is, for
you to correct and send. Nothing is sent by itself. **Esc** or "Discard" throws the
recording away; if a list is open, Esc closes that first. With the keys held down, it listens until you let go of them. You can
type meanwhile. The words stay with the chat they began in, and when no chat is on
screen, or the window is closed, the microphone closes.

Your speech is turned into text on this computer, by a speech model that OMP runs. Luma
asks before the first one is fetched:

| Model | Size | Good for |
|---|---|---|
| Small (`whisper-base`) | about 60 MB | Short, clear sentences in almost any language |
| Better (`whisper-small`) | about 190 MB | Fewer mistakes, a little slower |
| Best (`fluid-speech-pro`) | about 800 MB | The fewest mistakes, 25 European languages |

The programs that run it come on top of that. All of it is in `.omp\agent\cache`
(`tiny-models` and `stt-runtime`), where OMP itself uses it too. Model and language are on
the Settings page, as is a button for Windows' microphone page. A model you do not use can be
deleted there; the programs stay.

- OMP fetches the model as part of its first recording. The microphone therefore opens
  for a moment when it is done and closes again, and what it heard is thrown away.
- OMP does not say how far a download is, so Luma shows how much has arrived. After
  "Cancel" a file starts over.
- Luma looks for the model's files where OMP 19.8 keeps them. A newer OMP may fetch a
  newer version of the programs, without a question, when you talk for the first time
  after the update.
- The first recording takes a few seconds to start. After two minutes without one, the
  model leaves the memory.

## Starting chats from other programs

Other programs on this PC can start chats in Luma. "Other programs" in Settings lists what they started,
and says which ways in are open. Nothing here opens a network port, and only programs of your own
Windows account get in.

- **Explorer:** adds "Ask Luma" to the right click menu in Explorer. In Windows 11 it is
  under "Show more options". A folder is opened in Luma, a file is put in the message box. Folders
  on other computers have to be opened in Luma itself.
- **IDA:** "Install" puts a small plugin into your IDA folder. The next time IDA starts, a right
  click in the code has "Ask Luma about this function". It puts the function's name, address and
  code in the message box, and you send it. The line below it, "... in the open chat", does that in
  the chat that is open in Luma. The plugin also tells Luma where your cursor stands, and goes to
  a place when you click it in Luma, see "Show in IDA". It changes nothing in your database.
- **Put names into IDA:** the plugin for "Put into IDA". It is one of its own, so the one above
  still only reads.
- **Other programs:** lets Claude Code and Codex start chats and swarms. It is off
  until you switch it on. The page then shows a line for each program, which you run once in a
  terminal. Luma does not change the settings of those programs.

What other programs start may read, or ask you before it changes something. They cannot give it full
access, answer its questions for you or change settings, and they can stop only what came in this
way. At most 6 chats and swarms from other programs work at once, and 60 may start in an hour.
Luma's own chats are kept from starting others this way. What is still at work when you quit Luma
is stopped.

They get models of your plans, or ones that run on this PC. Models that are paid by use need the
switch "Models paid by use". With "Search your messages" they can also look through what you and the
models said about a folder. Start Claude Code or Codex again after you switch that on.

If a model refuses, the request ends there. Luma does not reword it or give it to another model.

## Old chats from other programs

In Settings, under "Import and share", "Look for chats..." lists the chats that Claude Code, Codex and DeepSeek Harness have
on this PC. Tick the ones you want. Nothing is read before you look, and their files are never
changed. You can stop at any time; what is here stays, and the rest can follow later.

- Your messages, the answers, the model, the time and the titles of steps are copied. Pictures,
  hidden thinking and what came out of tools stay behind. Known forms of keys are removed.
- Ctrl+K finds what was said in them. So does the search on your phone, once Luma has a chat of its
  own. "Old chats" in Ctrl+K opens the list.
- "Go on here" opens a new chat in the same folder and gives the model the end of the old one with
  your first message. If that message cannot be saved, the end of the old chat goes along with the
  next one. This needs the folder to be there still.
- Bringing in a chat again only adds what is new. "Partly here" means that there is more of it.
- **DeepSeek Harness on another PC:** export the chat there, copy the ZIP into Downloads here and unpack
  it. Luma finds the folder `dsh-session-...` by its name. Its helpers' chats stay behind.
- **The folder of a chat is not on this PC:** open the chat and press "Choose its folder...". Then you can
  go on with it there, and models that may use old chats find it in that folder.
- Models do not get old chats by themselves, and Usage does not count them. "Models may use them"
  and "Look for refusals in them too" are off until you turn them on.
- "Delete all..." in Settings, under "Import and share", takes all of them out of Luma again. "Forget all" in the Vault does
  not touch them. Chats that Codex has archived are not listed.

## Share

"Share your setup" in Settings, under **Import and share**, gives you a text for a friend, with your routes, settings, notes
and MCP servers. Known forms of keys, emails and paths are blanked, and notes are cut at 4,000
characters. What you wrote yourself goes along, also a password in the middle of a sentence, so look
it over before you send it.

"Take in a setup" shows first what a text from a friend would change. New servers and new notes come in
switched off. If the file gives a setting a value that Luma does not know, switch off "Also change
settings" to import the rest.

Recipes and old chats are there too, see their sections.

## Shortcuts

| Keys | Does |
|---|---|
| Ctrl+1 to Ctrl+9, Ctrl+0 | Swarm, Vault, Providers, Routing, Disassembler, MCPs, Notes, Usage, Settings, "Import and share" in Settings |
| Ctrl+N | New chat |
| Ctrl+K | Find a page, an action, a chat, a document, or what was said in any chat |
| Ctrl+F | Find in this chat |
| Page Up, Page Down, Ctrl+Home, Ctrl+End | Move through the messages of the chat, while the message has one line at most |
| Ctrl+Tab | The last eight chats and swarms of all folders. Hold Ctrl, press Tab until the right one is marked, let go. One tap goes back to the last one |
| Ctrl+J | The next one that needs you |
| Ctrl+R | Refresh |
| Alt+Shift+W | Needs you |
| Alt+Shift+Q | Run an agent |
| Alt+Shift+S | Search the Vault |
| Alt+Shift+R | Shelf |
| Ctrl+Shift+D | Talk: press to start and stop, or hold while you talk |
| Ctrl+Shift+P | Plan first, on or off |
| Ctrl+Shift+R | Reply to the highlighted words |
| Enter, Shift+Enter | Send, new line |
| Ctrl+Enter | Send at the model's next step, while it answers. In a note or a document, save it. In "Run agent", start it |
| Esc | Close a dialog, or throw a recording away |
| Up, Down | In an empty message box: what you sent before |

All of these but the last four rows can be changed in Settings, under "Shortcuts". There you can
also give a key to pages and actions that have none, such as Jobs, Findings or "Write a skill". The
two keys of the small box are there too, see "Ask from any program".

The sidebar gets long. A click on "This project", "Every project" or "More" folds that group, and
Luma remembers it. A dot beside a folded name says that something in it is at work or waits for
you. "Documentation" at the bottom opens the short pages in your browser.

## Where your data is

| Place | What |
|---|---|
| `.luma\window.json` | Folders, the list of chats and their titles, changed shortcuts, routes you put on an API key, the phones you let in, the speech model and language |
| `.luma\window.last-good.json` | A copy of it, at most an hour older. If the file gets damaged, Luma takes this one and tells you. Phones then have to be let in again |
| `.luma\history.db` | Every message with its answer, **as plain text**, and the refusals, the findings, the long lists and the old chats you brought in. Some keys and tokens are recognized and left out; do not count on that |
| `.luma\history.damaged-*.db` | A damaged history as it was before Luma mended it. It can still have words that you deleted since then |
| `.luma\resume.json`, `resume-pictures.json` | What you wrote in chats and did not send, messages that have no answer yet, and which chats were at work, as plain text. A text leaves them once it is sent and answered, or once you delete its chat or forget the message |
| `.luma\config.last-good.json` | A copy of Luma's settings from the last start, in case the real file gets damaged |
| `.luma\config.before-reset.json` | The settings of before, if most of your notes, folders and MCP servers were suddenly gone at a start. Luma then tells you how to get them back |
| `.luma\config.before-0.2.1.json` | The same from before Luma cleared old short model names, if there were any |
| `.luma\undo` | Copies of your folders' files from before and after answers, **not encrypted**, for 14 days. See "What an answer changed" |
| `.luma-copies` | The copies of folders that agents work in, **not encrypted**, until you apply or discard the changes. See "Work in a copy" |
| `.luma\swarms` | The swarms: goals, tasks and answers, as plain text |
| `.luma\push.json` | The key this PC signs its notices for phones with. Without it, phones ask for notices again by themselves the next time Luma is opened on them |
| `.luma\permits.json` | What you approved for good, and which tools of MCP servers only look |
| `.luma\market\secrets.json` | The keys you typed for servers of plugins, **as plain text** |
| `.luma\apikeys.json` | Which API keys may be used. It holds no key, only names of providers and your choice |
| `.luma\cyber.json` | What you chose as Claude's cyber access, and which ChatGPT models have Daybreak Blue |
| `.luma\doors.json` | Which doors are open, and the last 100 that came in: titles, from which program, with which model, when, and how it ended |
| `.luma\jobs.json` | Your jobs: what they are told, when they run and what they may do, as plain text |
| `.luma\ahead.json` | Plans that wait for your yes, and what you wrote about them, as plain text |
| `.luma\computer.json` | Your settings for computer use, and the apps you chose Always or Never for |
| `.luma\computer` | The last picture of what a model sees, while it uses the computer |
| `.luma\computer-browser` | The browser that models use on the invisible desktop, with its history. Delete it whenever you like |
| `.luma\ai-account` | The password of the AI's Windows account, which only your account can read. Use "Remove" in Settings, Computer use instead of deleting it |
| `C:\ProgramData\LumaAI` | Luma's program for the AI's account, the shared folder, and how Windows was set before |
| `.luma\ran.json` | The command that "Try it" runs in each folder, as plain text, and how many commands each swarm ran |
| `.luma\recipes.json` | Your recipes, as plain text |
| `.luma\market.json` | Which skills and plugins you added, and what you chose for them |
| `.luma\market` | What you added, as you saw it (`kept`), the copies that chats read (`made`), and the long lists from GitHub (`lists`) |
| `.luma\market-read.json` | Which model reads a skill or a plugin first, and what models said about them |
| `.luma\skills-seen.json` | Which skills on this PC you know, so that Luma can mark a new one |
| `.luma\shelf` | Copies of the pictures on the shelf. Its tables and charts are in `history.db` |
| `.luma\swarmwatch.json` | How many agents may work at once, and whether they leave notes |
| `.luma\update.json` | Whether Luma looks for newer versions, and what came of the last update |
| `.luma\*.json`, the others | Goals and conditions, choices of single features, and what stands unsent in the small box, as plain text |
| `.luma\goto.json`, `ida-windows` | The programs you had open in IDA, which one you picked when Luma asked, and which ones a chat is about. In the folder, small files for each IDA that runs |
| `.luma\code` | What IDA needs while you read a program under Code: unpacked databases until you close them, and programs that were taken apart, for 14 days |
| `.luma\ida` | What agents changed in IDA: their whole scripts and IDA's replies, as plain text |
| `.luma\serve.mjs` | The small program that Claude Code and Codex start to reach Luma |
| `.luma\crash.log` | What went wrong when Luma ended by itself. It can hold pieces of your text. It stays on this PC |
| `.luma\*.log`, the others | What Luma's core, the chats, the history and other parts complained about |
| `.luma\*.broken.json` | A file that was damaged, set aside as it was |
| `.luma\core`, `.luma\omp` | The window's copy of Luma's core, and what it gives each chat |
| `.luma\voice`, `voice.yml` | Working files of the OMP that listens. Recordings are not kept there by Luma |
| `.ai-orchestrator` | Luma's own data: the settings (`config.json`), routes, notes, Vaults, MCP servers and their secrets, usage, and which models are used up (`spent.json`). In `runs` lies each run of "+ Run agent" with its prompt and answer, as plain text without known forms of keys and passwords: the last 80 of each folder, 400 in all. "Clear history" on the Swarm page deletes those of the open folder |
| `.omp` | OMP's: sign-ins, settings, your skills, and the conversations of chats, agents and jobs. In `agent\idbs`, `agent\ghidra-projects` and `agent\bndbs` lie a copy and a database of each program that was taken apart |

All of these are in `%USERPROFILE%`.

What you write, the files a model reads, and what Luma gives a new chat from the Vault and your
notes go to the provider of the model that answers. Keys that Luma recognizes are taken out of
notes and earlier messages before they go along; your notes themselves stay as they are. It does not
recognize a password that is a plain word.

A secret you enter for an MCP server is **kept as plain text** by Luma's core in
`.ai-orchestrator\secrets.json`, and copied into `.luma\omp\.omp\agent\.mcp.json` for the
chats. Keys for servers of plugins lie in `.luma\market\secrets.json` in the same way. Anyone
who can read your user folder can read them.

### How much room it takes, and how to delete it

Settings, "Storage", shows how much room the copies for Undo, the history, the conversations
and the programs that were taken apart take.

- **A message:** open it on the Vault page, under "Messages", and press "Forget". It goes from the
  history and from the refusals, and models no longer find it. What came with its answer goes from
  the Shelf too, except what has a star. The chat itself stays. New messages use the room in
  `history.db`. "Forget all" does this for the whole history of the project and makes the file
  smaller, or does that at a later start if the disk is too full or another program has the file
  open. What the Refusals page collected stays, and so does the list of IDA changes, without its
  scripts. If nothing can be deleted because the file is held, Luma says so.
- **A damaged history** that Luma set aside can still have words you deleted. Settings shows it as
  "Damaged history" with its size. Delete it when you miss nothing.
- **A chat:** right-click it in the list. "Remove from the list" only takes it out of the list.
  "Delete for good…" also deletes OMP's copy of it with all tool results, and the answers side by
  side that began as a copy of it. If a file is still in use, Luma tries again at its next start.
  Its messages stay in the history until you forget them there, and its pictures stay with OMP, as
  other chats can have the same ones. A chat that a job or a list needs is not deleted.
- **Hidden chats** in which Luma has something checked or written go once they are done, those of
  answers side by side after 14 days. Their words leave the history after 14 days too, unless a
  check, a job, a list or an answer side by side still leads to them. What they used still counts in
  Usage.
- **Programs that were taken apart** stay until you delete their folders. Copies for Undo go by
  themselves, see "What an answer changed". A copy that agents worked in goes when you apply or
  discard its changes.

## Update

**With the zip:** press "Relaunch to update" at the bottom left when it is there, or quit Luma, put
the new folder over the old one, and start it. Your chats and settings lie elsewhere. See
[Updating](#updating).

**If you build it yourself:** the button is not there. Quit Luma, get the new files into the same folder (`git pull`, if you
cloned it), and run `cargo build --release` in `standalone\window` again. If the folder moved, run
`shortcut.ps1` again. `target\release\build` can go again afterwards, as under "Install".

OMP updates itself separately. If it is newer than Luma knows, some parts can be held back until
there is a newer Luma:

- Models do not pick a skill you added by themselves. It still works when you type `/` and its name.
- A provider whose API key is off may be left out whole, with its plan. Settings, "API keys", says
  so.

## Uninstall

In Settings, under "Other programs", switch off "Explorer" and press "Remove" next to "IDA" and "Put names
into IDA", if you used them. If you added Luma to Claude Code or Codex, run
`claude mcp remove luma` or `codex mcp remove luma`.

If Luma starts with Windows, switch that off on the Settings page first, under "Phone". Quit Luma
(right-click its sign next to the clock), then delete:

- the Luma folder
- `%USERPROFILE%\.luma`, with your history in it
- `%USERPROFILE%\.luma-copies`, with changes that you did not apply yet
- the Start menu entry, if you made one with `shortcut.ps1`:
  `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Luma.lnk`
- `HKEY_CURRENT_USER\Software\Classes\AppUserModelId\Luma.Standalone` in the registry, which gives
  the notices their name
- Node.js, Git or OMP, if you installed them only for Luma
- `%USERPROFILE%\.cargo` and `%USERPROFILE%\.rustup`, if you installed Rust only for Luma
- `%USERPROFILE%\.ai-orchestrator`
- `%USERPROFILE%\.omp`, unless you use OMP without Luma

What is in the last two stands under "Where your data is". If you pressed "Sync all" on the MCPs
page, your servers are in OMP's `mcp.json` too.

## When something stops

- **Luma's core** is the program behind the window. It knows your routes, your plans and their
  limits. If it stops, Luma starts it again after 5 seconds, 30 seconds and 2 minutes, and says
  when. After that, press "Start again" at the top, or pick "Restart Luma's core" in the list that
  Ctrl+K opens. If the core runs but does not answer for 90 seconds, the line at the top says so,
  with the same button.
- **Meanwhile** the limits of your plans are not known. So no job starts, and a chief starts nothing
  new. A long list starts no agents if it may use only a part of a plan. What already runs goes on.
- **Luma itself:** if it ends by itself, it tells you at the next start. If nobody was at the PC
  then, it tells you again the next time. "Show the file" leads to what went wrong. How your chats
  go on stands under "After a restart".
- **Messages that are not saved:** if another program holds the history or the disk is full, your
  messages still go out. A bar at the top says that they are not saved, and why. Luma goes on by
  itself once the cause is gone; if it was so from the start on, press "Start again". A message you
  sent meanwhile does not get into the history later, so no other model finds it.
- **A damaged history** is mended by itself. That can take a minute, and your next message waits for
  it. Luma writes what can still be read into a new file, `history.db.new`, and uses it only once
  it is whole, so you can close Luma at any time. A notice says what was saved. If nothing can be
  read, Luma begins a new history. There is no daily copy.
- **A file that is in use:** if another program holds your settings or your list of chats, Luma
  says so and leaves the file as it is. Until Luma can read your notes and MCP servers again, it
  starts no new chat, for that chat would not have them.
- **A file that is damaged:** Luma's message names it. The settings are
  `.ai-orchestrator\config.json`. Copy `.luma\config.last-good.json` into that folder, name
  it `config.json`, and press "Start again". Both folders are in `%USERPROFILE%`. For the list of
  chats Luma takes its good copy by itself. Other damaged files are set aside as `*.broken.json`.

## For people who build Luma

### How it fits together

The window starts Luma's core, `core/mcp-app/dist/hub-rpc.mjs`, from a copy in `.luma\core`
and talks to it in JSON lines. Run from the plugin's folder, the core would write the plugin's
rules, skill and MCP entry into OMP's folder; from the copy it does not. Each open chat runs its own
`omp --mode rpc-ui`.

The files in `src/`:

| File | What it does |
|---|---|
| `main.rs` | The window, the sidebar, the header, and talking to Luma's core |
| `hub.rs` | Finds Node, OMP and Luma's core, starts it, and reads its state |
| `link.rs` | A child process that speaks JSON lines |
| `features.rs`, `keep.rs` | The parts that are built on their own, such as Jobs or Shelf, and the file each of them remembers things in |
| `crash.rs` | What went wrong when Luma ended by itself, and saying so |
| `tray.rs`, `tray/` | The sign next to the clock |
| `omp.rs` | Starts OMP for a chat and reads what it says |
| `chat.rs` | The conversations: what is sent and heard |
| `chat/answer.rs`, `chat/composer.rs` | A message on screen, and the message box |
| `list.rs` | The list of chats: names, and which stay on top |
| `chat/next.rs` | Messages written while the model still answers |
| `chat/pictures.rs` | Pictures in messages |
| `chat/quote.rs` | Quoting highlighted words and replying to them |
| `chat/trail.rs`, `phone/page/trail.js` | Finding words in the chat on screen, the list of your messages, Up arrow |
| `chat/fill.rs` | How full a chat is, clearing out and compacting |
| `chat/fork.rs` | A new chat that begins with a part of another one |
| `lights.rs` | The light of a chat: working, finished, failed or waiting |
| `chat/mind.rs` | Effort, the model's task list, and how full a chat is |
| `chat/list.rs` | Pause, Resume, Stop and Delete for the task list |
| `chat/fast.rs` | Fast mode |
| `chat/again.rs` | Trying again, and going back to a message |
| `chat/ran.rs`, `chat/ran/` | What an answer really ran, what it claims about that, and "Try it" |
| `chat/resume.rs` | What was cut off or not sent when Luma ended |
| `chat/side.rs` | A question on the side |
| `chat/start.rs` | Chats that a part of Luma starts, not the person |
| `chat/from_box.rs` | What the small box over other programs does with chats |
| `sessions.rs` | OMP's own copies of conversations: deleting them |
| `chat/told.rs` | What a phone sees of the chats |
| `chat/from_phone.rs` | What a phone may do with a chat |
| `*/told.rs` | The same for each of the other pages: what a phone sees and may do there |
| `phone.rs` | The phone's part of Settings, and letting a phone in |
| `phone/gate.rs` | Codes and keys: who may come in |
| `phone/door.rs` | The small web server the phones talk to |
| `phone/tail.rs` | The way there through Tailscale |
| `phone/qr.rs` | Draws the square for the camera |
| `phone/far.rs` | Which part of Luma answers what a phone asks for |
| `phone/bell.rs` | Notices on the phone: what is worth one, who gets it, and when it is over |
| `phone/push.mjs` | Encrypts and sends them. Test it with `node --test src/phone/push.test.mjs` |
| `phone/page/` | The page on the phone, in one piece when it is served, and `sw.js`, which shows its notices and keeps the empty page. `move.js` has the fingers and how screens move. Test it with `node --test src/phone/page.test.mjs`, look at it with `node src/phone/demo.mjs`: a stand-in PC with made-up chats |
| `chat/changes.rs` | What an answer changed: the line under it, the files, and Undo |
| `undo.rs` | Copies of a folder: taking, comparing, putting back, tidying |
| `voice.rs` | Talking: the OMP that listens, its model, and the strip above the box |
| `notice.rs` | Windows notices, answering from them, and staying awake |
| `hop.rs` | Ctrl+Tab, and the next one that needs you |
| `work.rs`, `work/` | The page "Needs you": the list, its keys, what was set aside until later, and the box that starts a chat |
| `question.rs` | A tool waiting for a yes, or the model's question |
| `form.rs` | A question the model asks as a small form |
| `picker.rs` | The list a model is picked from |
| `saved.rs` | What the window remembers between runs |
| `history.rs`, `history.mjs` | Keeps messages and finds the ones that match a new one |
| `mend.mjs` | Mends a damaged history, and takes what was deleted out of the file. Test it with `node --test src/mend.test.mjs` |
| `folders.mjs`, `move.mjs` | Which project a folder belongs to, and its history under the folder's new place |
| `secrets.mjs` | The forms of keys that are taken out |
| `spent.rs`, `spent.mjs` | Which models are used up and until when, so that nobody runs into the same limit again |
| `vaultkit.mjs` | For the Vault's tools: one writer at a time, links by a file's name, and hints for related documents |
| `refusals.rs`, `refusals.mjs` | The Refusals page: finds what models turned down, counts it, writes the data set. Test it with `node --test src/refusals.test.mjs` |
| `refused.mjs` | Part of every OMP that Luma starts: gives OMP the words of Muse Code's refusals, which it would lose. Test it with `node --test src/refused.test.mjs` |
| `beside.rs` | The chat next to a page |
| `chat/agent.rs` | The chat of an agent that a chat or a route started |
| `swarm.rs`, `net.rs` | The Swarm page, and its network in space |
| `squad.rs`, `board.rs` | Swarms with a lead: the rules, and their board |
| `board/draft.rs` | What was typed in a dialog of a swarm, kept when it is closed with Esc |
| `board/wait.rs` | A swarm that waits or was interrupted, and what becomes of a part that failed |
| `board/plan.rs`, `squad/plan.rs` | A plan that waits for the person, and what they change of it |
| `swarmwatch/`, `squad/said.rs` | A swarm in hand: what the person tells agents, signs of trouble, files that two change, and notes |
| `chief/`, `chief.mjs` | A chat that starts others: what it may do, its tools, and its list |
| `jobs/` | Jobs: when they run and may run, what they watch, their page and form |
| `recipes/` | Recipes: the texts, their form, passing them on, and what `/` and `@` name in a message |
| `shelf/` | Shelf: what answers made, how charts are drawn, and which files a click may open |
| `many/` | Long lists: one job for many items, the table and its agents |
| `changed/` | What a swarm changed in its folder, by whom, and the way back |
| `apart.rs`, `chat/changes/bring.rs` | The separate copy a swarm works in, and what of it goes into the folder |
| `vault.rs`, `graph.rs` | The Vault page, and its link graph |
| `providers.rs` | Accounts, sign-in and models |
| `routing.rs` | Which model each kind of task goes to |
| `disasm.rs` | Disassembler, a tab of the page Reversing |
| `code/` | Code, another tab of it: `ida.py` runs in IDA without its window, `seat.rs` gives it a file of its own, `names.rs` searches the functions, `ask.rs` is the column for questions |
| `artex/` | The Artex page: `own.rs` sets up and holds Luma's own Artex in a small Linux, `setup.sh` runs in there, `site.rs` talks to it, `live.rs` follows the test on screen, `found.rs` has its findings and report, `words.rs` draws their text, `trail.rs` has the map, traffic and log, `files.rs` what the agents wrote, `past.rs` what was asked before, `after.rs` the goals and the archive, `rewrite.rs` what is changed on its way, `target.rs` the sign-ins and what was found, `tune.rs` Settings > Artex with the forms of `paper.rs`, and `run.rs` the forms of a test. For plans, `plans.mjs` answers in an OMP what `door.py` is asked in that Linux |
| `mcps.rs`, `mcps/tools.rs` | The MCP servers page, and which tools of a server only look |
| `apikeys/` | Which API keys may be used: the list in Settings, and `wall.mjs`, which runs inside OMP and holds to it |
| `cyber.rs` | Which models have cyber access, and the mark that says so |
| `notes.rs` | Notes given to chats and agents |
| `update.rs` | Newer versions: asking GitHub, loading and checking the zip, and the exchange after Luma has ended. Only for a Luma that lies beside `START.txt` and `core` |
| `usage.rs` | What was used, and plan limits |
| `usage/fresh.rs` | Asks OMP for the plan limits of now |
| `usage.mjs`, `usage/took.rs` | Who took how much, from the history |
| `usage/left.rs` | What is left of a plan, beside the model |
| `usage/speed.rs` | How fast models answer and how often they fail |
| `settings.rs`, `settings/`, `keys.rs` | Settings: `home.rs` is the page that leads to its parts, with the search, `told.rs` what a phone gets; and the shortcuts |
| `knew/` | What an answer knew from before, and what of it the person struck. Test it with `node --test src/knew/knew.test.mjs` |
| `findings/` | The book of what chats found out about programs, and its page |
| `doors.rs`, `doors/`, `doors.mjs` | Starting chats from Explorer, IDA and other programs |
| `helpers/` | Helpers under their answer (`crew.rs`), and long commands above the message box |
| `skills.rs`, `skills/` | The page Skills, plugins with its tab Yours, the form for a skill, and `/name` in a message |
| `market/` | Skills and plugins from others: finding them, the fixed rules, the model that reads first, the copies that chats get, newer versions, and the line that offers a skill. `fetch.mjs` loads from skills.sh and GitHub |
| `market/own.rs`, `market/own/` | Making a plugin of your own skills and recipes |
| `market/servers.rs`, `market/servers/` | The servers that plugins bring along: which are let in, their keys, and signing in. `server.mjs` asks an address once and signs Luma up, and `fake-mcp.mjs` is a made-up service for tests |
| `quick/` | The small box over other programs: its keys, its place, and the picture of a window |
| `versus/` | One question for several models, their answers side by side, and which one was liked |
| `idalog/` | What agents changed in IDA, and its page. `guard.mjs` lets one at a time change a database |
| `hand/` | Put into IDA: the dialog, the plugin that writes into it, and what agents set and Luma takes back. Test it with `node --test src/hand/hand.test.mjs` |
| `goto/` | Show in IDA: what in a text is a place, which IDA window it belongs to, and `@ida` |
| `permits.rs`, `permits/`, `permits.mjs` | What runs unasked, and files with keys |
| `check/`, `check.mjs` | Second look: another maker's model checks an answer |
| `ahead/` | Plan first: the plan, what the person changes of it, and what the model is told. Test it with `node --test src/ahead/plan.test.mjs` |
| `computer/` | Computer use: the tool with its rules (`computer.mjs`), the settings and the strip, the invisible desktop (`hidden.rs`), and the account of the AI (`seat.rs`, with `seat-make.ps1` and `seat-remove.ps1`). Test it with `node --test src/computer/computer.test.mjs`, and with real apps by `src/computer/trial.mjs` |
| `done/` | "Work until…": the conditions, the check of another model, and what goes back |
| `share.rs` | Exporting and importing configuration, and about |
| `bringin/`, `outside.mjs`, `brought.mjs` | Old chats of Claude Code, Codex and DeepSeek Harness: finding, reading and keeping them |
| `palette.rs` | The command palette |
| `chat/find.rs` | Going to a message that was found by its words |
| `menu.rs`, `dialog.rs`, `look.rs` | Right-click menus, dialogs, colors and shared pieces |
| `wisp.rs`, `wisp/shape.rs` | Wisp, Luma's face: its shapes and movement, the new chat with one ray per account, and beside answers |
| `desk.rs` | Always on top, and one window at a time |
| `omp-bridge.mjs` | Keeps Luma's core from writing routes into OMP's own folder, and adds a function it lost |
| `worker.json`, `worker.mjs` | What Luma changes in the script behind "+ Run agent": it gets the protections of a chat, and no other model after a refusal. Test it with `node --test src/worker.test.mjs` |
| `repairs.json` | What the window corrects in its copy of Luma's core. Test it with `node --test src/omp-bridge.test.mjs` |
| `folders.rs` | Whether a folder is still there, without waiting for a computer that does not answer |
| `afar.rs` | Finds what in a folder would lead OMP to another computer as soon as a chat starts |
| `guard.mjs` | Keeps chats and their agents to what the access mode allows |
| `memory.mjs` | Gives chats the routes and the Vault's notes, in the words of the plugin's own add-on (`core/omp-extension`) |
| `ask.yml`, `safe.yml`, `rules.md` | OMP settings and rules given to the chats |

### Settings for testing

| Variable | Effect |
|---|---|
| `LUMA_WINDOW_HOME` | A folder in place of `.luma` |
| `AI_ORCHESTRATOR_HOME` | A folder in place of `.ai-orchestrator` |
| `LUMA_ROOT` | The folder that holds Luma's `core` |
| `OMP_BIN` | The OMP program to use |
| `AI_ORCHESTRATOR_NODE` | The Node program to use. It is tried before those on the PATH |

`cargo build --release --features driver` makes a window that test scripts can
click and type in, through the `GPUI_KIT_DRIVER` variable. There `LUMA_TEST_IDA` names a
file that is written to in place of moving IDA's window. `cargo test` runs the unit tests.
`python src/doors/ida_luma_test.py` and `python src/hand/ida_hand_test.py` try the two plugins for
IDA with a made-up IDA.

### The documentation site

The short pages for everybody are in `docs`. Their texts are in `docs/pages`, and `node docs/make.mjs` makes the
site from them, with nothing but Node. Open `docs/index.html` to look at it. `src/docs.test.mjs` checks that every link
leads somewhere, and that buttons are called there as in the window.

### Making a release

First try two parts with the real OMP: `src/apikeys/trial.mjs` looks whether keys that are off stay
unused, and `src/market/trial.mjs` lets OMP read copies of skills and plugins. Both use made-up keys
and a made-up model, and nothing leaves the PC. How to run them is written at their top.

Raise the version in `Cargo.toml`, build once so that `Cargo.lock` has it too, and commit. Then,
with Node 24 and in a folder where nobody else works
(`git worktree add --detach <folder> <commit>`), run
`node standalone/release/make.mjs --words "names,of,your,other,projects"`. It builds, looks for
private things and for those names, gathers the licenses, starts the result in a home of its own,
and leaves a zip in `standalone/window/target/pack`. At the end it prints the line for the tag.

"Relaunch to update" takes the release that GitHub shows as the latest. So the tag has to be
`window-v` with the version, the file `Luma-` with the version and `.zip`, and the release neither a
draft nor a pre-release. A test window (`--features driver`) asks the address in
`LUMA_TEST_UPDATES` in place of GitHub.
