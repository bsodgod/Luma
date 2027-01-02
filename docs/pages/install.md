---
title: Install Luma
about: Put Luma on your PC and get the programs it needs. Plan about ten minutes; most of it is waiting.
words: download setup start.txt node git omp smartscreen windows protected unblock requirements
more: what-you-need, install
---
## Before you begin

You need:

- Windows 10 or 11, 64-bit
- the internet, and about 1.5 GB of free space
- a plan with an AI company, such as Claude or ChatGPT, or an API key. You can also get one later.

## Get Luma

1. Load the newest zip from the [download page](https://github.com/bsodgod/Luma/releases/latest).
2. Open the zip. Right-click the folder `Luma` in it and pick **Copy**.
3. Open drive C, right-click an empty place and pick **Paste**. Now it is `C:\Luma`. If Windows refuses, use your Documents folder.
4. Open that folder and double-click `Luma.exe`.

Luma's window opens. If a line on top says that Node.js is missing, that is right for now: the next part mends it. End Luma again: press [[Ctrl+K]], type `quit`, press [[Enter]].

> If a blue box says "Windows protected your PC": Windows does not know Luma, because it is not signed. That does not mean something was found. If you got the zip from the page above, press **More info**, then **Run anyway**.

## Get what Luma needs

Press the Windows key, type `powershell` and press [[Enter]]. Copy one line at a time into that window and press [[Enter]]. Wait until it is done before the next one. If Windows asks whether an installer may change your PC, press **Yes**.

1. Node.js runs Luma's core:

   ```
   winget install -e --id OpenJS.NodeJS.24 --source winget
   ```
2. Git lets Luma show and undo what a model changed:

   ```
   winget install -e --id Git.Git --source winget
   ```
3. OMP is the program that talks to the models. It is 390 MB, and nothing moves for some minutes:

   ```
   $ProgressPreference='SilentlyContinue'; & ([scriptblock]::Create((irm https://omp.sh/install.ps1))) -Binary -Ref v19.8.11
   ```

When you see a green line with "[OK] Installed omp", close the window. You can skip what it says about a shell.

## Start Luma

Double-click `Luma.exe` again. The line about Node.js is gone. To find Luma later, right-click its sign in the taskbar and pick **Pin to taskbar**.

Something else on your screen? See [When something does not work](problems#luma-does-not-start).

Next: [sign in](sign-in).
